//! The rest of the editing commands: clipboard, smashing lettering, splitting
//! and mitering wires, attributes, net classes, design rules, layers,
//! replacing and swapping, length tuning and fanout.

use crate::board::{self, Kind};
use crate::edit::{self, Project, View};
use crate::geom::*;
use crate::model::wire as wire_between;
use crate::model::*;
use crate::nets;
use crate::xml::{num, Node};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn sheet_mut(sch: &mut Node, i: usize) -> Result<&mut Node, String> {
    sch.child_mut("sheets").and_then(|s| s.children.get_mut(i)).ok_or_else(|| "No such sheet".into())
}

/// Runs several changes as one undoable step; a failure undoes all of them.
pub fn as_one<T>(p: &mut Project, f: impl FnOnce(&mut Project) -> Result<T, String>) -> Result<T, String> {
    let before = (p.sch.clone(), p.brd.clone());
    let (depth, count) = (p.undo.len(), p.changes);
    let out = f(p);
    if p.changes == count {
        return out;
    }
    // The undo list is capped, so count back from its end.
    let keep = depth.min(p.undo.len().saturating_sub((p.changes - count) as usize));
    p.undo.truncate(keep);
    match out {
        Ok(v) => {
            p.undo.push(before);
            Ok(v)
        }
        Err(e) => {
            (p.sch, p.brd) = before;
            Err(e)
        }
    }
}

// ---------- drawing objects ----------

/// An arc from the first point to the second that passes through the third.
pub fn arc_node(pts: &[Pt], width: f64, layer: u16) -> Result<Node, String> {
    let [a, b, c] = pts else { return Err("An arc needs a start, an end and a point on it".into()) };
    let (a, b, c) = (*a, *b, *c);
    let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if d.abs() < 1e-9 {
        return Ok(wire(a, b, width, layer));
    }
    let sq = |p: Pt| p.0 * p.0 + p.1 * p.1;
    let o = (
        (sq(a) * (b.1 - c.1) + sq(b) * (c.1 - a.1) + sq(c) * (a.1 - b.1)) / d,
        (sq(a) * (c.0 - b.0) + sq(b) * (a.0 - c.0) + sq(c) * (b.0 - a.0)) / d,
    );
    let ang = |p: Pt| (p.1 - o.1).atan2(p.0 - o.0).to_degrees();
    let ab = (ang(b) - ang(a)).rem_euclid(360.0);
    let ac = (ang(c) - ang(a)).rem_euclid(360.0);
    let curve = if ac < ab { ab } else { ab - 360.0 };
    let mut w = wire(a, b, width, layer);
    w.setf("curve", (curve.clamp(-359.9, 359.9) * 1000.0).round() / 1000.0);
    Ok(w)
}

pub fn dimension_node(pts: &[Pt], layer: u16) -> Result<Node, String> {
    let [a, b, c] = pts else { return Err("Click two points, then where the measurement goes".into()) };
    Ok(Node::new("dimension")
        .withf("x1", a.0)
        .withf("y1", a.1)
        .withf("x2", b.0)
        .withf("y2", b.1)
        .withf("x3", c.0)
        .withf("y3", c.1)
        .with("textsize", "1.27")
        .with("layer", layer))
}

pub fn frame_node(pts: &[Pt]) -> Result<Node, String> {
    let [a, b] = pts else { return Err("Click two opposite corners".into()) };
    let (w, h) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
    if w < 25.0 || h < 25.0 {
        return Err("Make the frame at least 25 mm each way".into());
    }
    Ok(Node::new("frame")
        .withf("x1", a.0.min(b.0))
        .withf("y1", a.1.min(b.1))
        .withf("x2", a.0.max(b.0))
        .withf("y2", a.1.max(b.1))
        .with("columns", ((w / 50.0).round() as i64).clamp(2, 12))
        .with("rows", ((h / 50.0).round() as i64).clamp(2, 12))
        .with("layer", 94))
}

// ---------- clipboard ----------

/// What was copied, kept by the app so it can be pasted into another design.
#[derive(Default, Clone)]
pub struct Clip {
    pub board: bool,
    pub origin: Pt,
    pub(crate) plain: Vec<Node>,
    /// Schematic parts with their instances, and the libraries they need.
    pub(crate) parts: Vec<(Node, Vec<Node>)>,
    pub(crate) libs: Vec<Node>,
    /// (container, name, class, items)
    pub(crate) wires: Vec<(&'static str, String, String, Vec<Node>)>,
    pub(crate) elements: Vec<Node>,
}

impl Clip {
    /// The clipboard as a file's contents, for design blocks.
    pub fn to_node(&self) -> Node {
        let group = |tag: &str, nodes: &[Node]| {
            let mut g = Node::new(tag);
            g.children = nodes.to_vec();
            g
        };
        let mut out = Node::new("block").with("board", if self.board { "yes" } else { "no" }).withf("x", self.origin.0).withf("y", self.origin.1);
        out.children.push(group("plain", &self.plain));
        out.children.push(group("libraries", &self.libs));
        out.children.push(group("elements", &self.elements));
        for (part, instances) in &self.parts {
            let mut g = group("placed", instances);
            g.children.insert(0, part.clone());
            out.children.push(g);
        }
        for (container, name, class, items) in &self.wires {
            out.children.push(group("joined", items).with("in", container).with("name", name).with("class", class));
        }
        out
    }

    pub fn from_node(n: &Node) -> Clip {
        let mut c = Clip { board: n.s("board") == "yes", origin: (n.f("x"), n.f("y")), ..Default::default() };
        for g in &n.children {
            match g.tag.as_str() {
                "plain" => c.plain = g.children.clone(),
                "libraries" => c.libs = g.children.clone(),
                "elements" => c.elements = g.children.clone(),
                "placed" if !g.children.is_empty() => c.parts.push((g.children[0].clone(), g.children[1..].to_vec())),
                "joined" => {
                    let container = match g.s("in") {
                        "nets" => "nets",
                        "busses" => "busses",
                        _ => "signals",
                    };
                    c.wires.push((container, g.s("name").into(), g.s("class").into(), g.children.clone()));
                }
                _ => {}
            }
        }
        c
    }

    pub fn is_empty(&self) -> bool {
        self.plain.is_empty() && self.parts.is_empty() && self.wires.is_empty() && self.elements.is_empty()
    }
}

pub fn copy(p: &Project, view: View, sheet: usize, ids: &[u64], origin: Pt) -> Result<Clip, String> {
    let body = p.doc(view)?.body();
    let set: HashSet<u64> = ids.iter().copied().collect();
    let pick = |list: &[Node]| list.iter().filter(|c| set.contains(&c.id)).cloned().collect::<Vec<_>>();
    let mut clip = Clip { board: view == View::Brd, origin, ..Default::default() };
    if view == View::Sch {
        let sh = body.list("sheets").get(sheet).ok_or("No such sheet")?;
        clip.plain = pick(sh.list("plain"));
        clip.libs = body.list("libraries").to_vec();
        for i in pick(sh.list("instances")) {
            let Some(part) = body.named("parts", i.s("part")) else { continue };
            match clip.parts.iter_mut().find(|x| x.0.s("name") == part.s("name")) {
                Some(x) => x.1.push(i),
                None => clip.parts.push((part.clone(), vec![i])),
            }
        }
        for container in ["nets", "busses"] {
            for n in sh.list(container) {
                for seg in &n.children {
                    let items = pick(&seg.children);
                    if items.iter().any(|c| c.tag == "wire") {
                        clip.wires.push((container, n.s("name").into(), n.s("class").into(), items));
                    }
                }
            }
        }
    } else {
        clip.plain = pick(body.list("plain"));
        clip.libs = body.list("libraries").to_vec();
        clip.elements = pick(body.list("elements"));
        for s in body.list("signals") {
            let items = pick(&s.children);
            if !items.is_empty() {
                clip.wires.push(("signals", s.s("name").into(), s.s("class").into(), items));
            }
        }
    }
    if clip.is_empty() {
        return Err("Select something to copy first".into());
    }
    Ok(clip)
}

/// Puts the clipboard down so that its origin lands on `at`.
pub fn paste(p: &mut Project, view: View, sheet: usize, clip: &Clip, at: Pt) -> Result<Vec<u64>, String> {
    if clip.is_empty() {
        return Err("Nothing has been copied yet".into());
    }
    if clip.board != (view == View::Brd) {
        return Err("Paste schematic pieces on a schematic and board pieces on a board".into());
    }
    let xf = edit::Xf::Move(at.0 - clip.origin.0, at.1 - clip.origin.1);
    p.change(|p| {
        let has_sch = p.sch.is_some();
        let body = p.doc_mut(view)?.body_mut();
        let mut made = vec![];
        let fresh = |mut n: Node, made: &mut Vec<u64>| {
            n.renew_ids();
            edit::transform(&mut n, &xf, view == View::Brd);
            made.push(n.id);
            n
        };
        if view == View::Sch {
            put_schematic(body, sheet, clip, &xf, &HashSet::new(), &mut made)?;
        } else {
            let plain: Vec<Node> = clip.plain.iter().map(|n| fresh(n.clone(), &mut made)).collect();
            body.ensure("plain").children.extend(plain);
            if has_sch && !clip.elements.is_empty() {
                return Err("Paste parts on the schematic; the board follows".into());
            }
            for e in &clip.elements {
                if let Some(l) = clip.libs.iter().find(|l| l.s("name") == e.s("library")) {
                    nets::import_package(body, l, e.s("library"), e.s("library_urn"), e.s("package"));
                }
                let mut e = fresh(e.clone(), &mut made);
                let old = e.s("name").to_string();
                if body.named("elements", &old).is_some() {
                    let prefix = old.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
                    let name = next_name(&prefix, body.list("elements").iter().map(|x| x.s("name")));
                    e.set("name", name);
                }
                body.ensure("elements").children.push(e);
            }
            for (_, name, _, items) in &clip.wires {
                let Some(s) = body.child_mut("signals").and_then(|s| s.children.iter_mut().find(|s| s.s("name") == name)) else {
                    continue;
                };
                for n in items.iter().filter(|n| n.tag != "contactref") {
                    s.children.push(fresh(n.clone(), &mut made));
                }
            }
        }
        if made.is_empty() {
            return Err("Those traces belong to signals this board doesn't have".into());
        }
        Ok(made)
    })
}

/// Puts schematic pieces on a sheet. `taken` are names the parts must avoid
/// besides those in use. Gives back the old and new name of every part.
pub(crate) fn put_schematic(
    body: &mut Node,
    sheet: usize,
    clip: &Clip,
    xf: &edit::Xf,
    taken: &HashSet<String>,
    made: &mut Vec<u64>,
) -> Result<HashMap<String, String>, String> {
    let fresh = |mut n: Node, made: &mut Vec<u64>| {
        n.renew_ids();
        edit::transform(&mut n, xf, false);
        made.push(n.id);
        n
    };
    let plain: Vec<Node> = clip.plain.iter().map(|n| fresh(n.clone(), made)).collect();
    sheet_mut(body, sheet)?.ensure("plain").children.extend(plain);
    let mut names = HashMap::new();
    for (part, instances) in &clip.parts {
        let libname = part.s("library");
        let lib = clip
            .libs
            .iter()
            .find(|l| l.s("name") == libname && l.s("urn") == part.s("library_urn"))
            .ok_or("A copied part has lost its library")?;
        let mut part = part.clone();
        part.renew_ids();
        // Managed libraries keep their identity; others may need a new name.
        if part.s("library_urn").is_empty() {
            let name = edit::import_device(body, lib, libname, part.s("deviceset"))?;
            part.set("library", name);
        } else {
            merge_library(body, lib);
        }
        let old = part.s("name").to_string();
        let prefix = old.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
        let used = |n: &str| body.named("parts", n).is_some() || taken.contains(n);
        let name = if used(&old) {
            next_name(&prefix, body.list("parts").iter().map(|x| x.s("name")).chain(taken.iter().map(String::as_str)))
        } else {
            old.clone()
        };
        part.set("name", &name);
        body.ensure("parts").children.push(part);
        for i in instances {
            let mut i = fresh(i.clone(), made);
            i.set("part", &name);
            sheet_mut(body, sheet)?.ensure("instances").children.push(i);
        }
        names.insert(old, name);
    }
    // Numbered nets get new numbers, the same one for every piece of a net;
    // named ones keep their names and so join a net of that name.
    let mut highest = body
        .list("sheets")
        .iter()
        .flat_map(|s| s.list("nets"))
        .filter_map(|n| n.s("name").strip_prefix("N$").and_then(|v| v.parse::<usize>().ok()))
        .max()
        .unwrap_or(0);
    let mut numbered: HashMap<&str, String> = HashMap::new();
    for (container, name, class, items) in &clip.wires {
        let items: Vec<Node> = items.iter().map(|n| fresh(n.clone(), made)).collect();
        let mut seg = Node::new("segment");
        seg.children = items;
        let tag = if *container == "nets" { "net" } else { "bus" };
        let name = if name.starts_with("N$") {
            numbered
                .entry(name.as_str())
                .or_insert_with(|| {
                    highest += 1;
                    format!("N${highest}")
                })
                .clone()
        } else {
            name.clone()
        };
        let mut n = Node::new(tag).with("name", name);
        if tag == "net" {
            n.set("class", if class.is_empty() { "0" } else { class.as_str() });
        }
        n.children.push(seg);
        sheet_mut(body, sheet)?.ensure(container).children.push(n);
    }
    nets::rebuild(body, sheet);
    Ok(names)
}

/// Adds a managed library to a design, or whatever it lacks of one the design
/// already has: a design keeps only the devices it uses.
fn merge_library(body: &mut Node, from: &Node) {
    let libs = body.ensure("libraries");
    let Some(have) = libs.children.iter_mut().find(|l| l.s("urn") == from.s("urn")) else {
        libs.children.push(from.clone());
        return;
    };
    for list in &from.children {
        if list.tag == "description" {
            continue;
        }
        let into = have.ensure(&list.tag);
        for item in &list.children {
            match into.children.iter_mut().find(|c| c.s("name") == item.s("name") && c.s("urn") == item.s("urn")) {
                None => into.children.push(item.clone()),
                Some(old) if item.tag == "deviceset" => {
                    for d in item.list("devices") {
                        if old.named("devices", d.s("name")).is_none() {
                            old.ensure("devices").children.push(d.clone());
                        }
                    }
                }
                Some(_) => {}
            }
        }
    }
}

// ---------- smash ----------

/// Detaches a part's name and value lettering so each can be moved, or puts
/// them back.
pub fn smash(p: &mut Project, view: View, _sheet: usize, ids: &[u64]) -> Result<(), String> {
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        let mut done = 0;
        for &id in ids {
            let Some(n) = body.find(id).cloned() else { continue };
            let texts: Vec<Node> = match n.tag.as_str() {
                "instance" => {
                    let part = body.named("parts", n.s("part")).ok_or("Missing part")?;
                    let info = PartInfo::of(body, part).ok_or("Missing library entry")?;
                    info.symbol(n.s("gate")).map(|s| s.children.clone()).unwrap_or_default()
                }
                "element" => board::package(body, &n).map(|k| k.children.clone()).unwrap_or_default(),
                _ => continue,
            };
            let place = place_of(&n);
            let mut made = vec![];
            for t in texts.iter().filter(|t| t.tag == "text") {
                let Some(var) = t.text.strip_prefix('>').map(str::to_uppercase) else { continue };
                if var != "NAME" && var != "VALUE" {
                    continue;
                }
                let at = place.then(t.f("x"), t.f("y"), Rot::parse(t.s("rot")));
                let mut a = Node::new("attribute")
                    .with("name", var)
                    .withf("x", at.at.0)
                    .withf("y", at.at.1)
                    .withf("size", t.fd("size", 1.778))
                    .with("layer", if view == View::Brd && place.rot.mirror { board::flip_layer(t.i("layer") as u16) } else { t.i("layer") as u16 })
                    .with("rot", at.rot.text());
                for k in ["ratio", "align", "font"] {
                    if let Some(v) = t.get(k) {
                        a.set(k, v);
                    }
                }
                made.push(a);
            }
            if let Some(slot) = body.find_mut(id) {
                if slot.s("smashed") == "yes" {
                    slot.attrs.retain(|a| a.0 != "smashed");
                    // Keep the person's own attributes; only the lettering goes back.
                    slot.children.retain(|c| !(c.tag == "attribute" && matches!(c.s("name"), "NAME" | "VALUE")));
                } else {
                    slot.set("smashed", "yes");
                    slot.children.extend(made);
                }
                done += 1;
            }
        }
        if done == 0 {
            return Err("Pick a part to smash".into());
        }
        Ok(())
    })
}

// ---------- wires ----------

/// Bends a wire by giving it a new corner at `to`.
pub fn split(p: &mut Project, view: View, sheet: usize, id: u64, to: Pt) -> Result<(), String> {
    let cut = |body: &mut Node| -> Result<(), String> {
        let parent = body.parent_of(id).map(|x| x.id).ok_or("Pick a wire to split")?;
        let list = &mut body.find_mut(parent).ok_or("Pick a wire to split")?.children;
        let i = list.iter().position(|c| c.id == id).ok_or("Pick a wire to split")?;
        if list[i].tag != "wire" || list[i].i("layer") == 19 {
            return Err("Pick a wire to split".into());
        }
        let mut second = list[i].clone();
        second.renew_ids();
        second.setf("x1", to.0);
        second.setf("y1", to.1);
        list[i].setf("x2", to.0);
        list[i].setf("y2", to.1);
        list[i].attrs.retain(|a| a.0 != "curve");
        second.attrs.retain(|a| a.0 != "curve");
        list.insert(i + 1, second);
        Ok(())
    };
    if view == View::Lib {
        return crate::libedit::change(p, |p| cut(crate::libedit::canvas(p)?));
    }
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        cut(body)?;
        if view == View::Sch {
            nets::rebuild(body, sheet);
        }
        Ok(())
    })
}

fn all_wires(n: &Node, out: &mut Vec<(u64, u64)>) {
    for c in &n.children {
        if c.tag == "wire" && c.i("layer") != 19 {
            out.push((n.id, c.id));
        } else if !matches!(c.tag.as_str(), "libraries" | "parts") {
            all_wires(c, out);
        }
    }
}

/// Cuts off the corner where two wires meet, straight or rounded.
pub fn miter(p: &mut Project, view: View, sheet: usize, at: Pt, size: f64, round: bool) -> Result<(), String> {
    let near = 0.7;
    let cut = |body: &mut Node, scope: u64| -> Result<(), String> {
        let mut wires = vec![];
        all_wires(body.find(scope).ok_or("Nothing here")?, &mut wires);
        // The closest joint of exactly two wires of the same group and layer.
        let mut best: Option<(f64, u64, u64, u64, Pt)> = None;
        for (i, (parent, id)) in wires.iter().enumerate() {
            let Some(w) = body.find(*id) else { continue };
            for end in [ends(w).0, ends(w).1] {
                let d = dist(end, at);
                if d > near || best.as_ref().is_some_and(|b| b.0 <= d) {
                    continue;
                }
                let mate = wires.iter().enumerate().find(|(j, (other, oid))| {
                    *j != i && other == parent && body.find(*oid).is_some_and(|o| {
                        o.i("layer") == w.i("layer") && (same(ends(o).0, end) || same(ends(o).1, end))
                    })
                });
                if let Some((_, (_, other))) = mate {
                    best = Some((d, *parent, *id, *other, end));
                }
            }
        }
        let (_, parent, a, b, corner) = best.ok_or("Click where two wires meet at a corner")?;
        let far = |w: &Node| if same(ends(w).0, corner) { ends(w).1 } else { ends(w).0 };
        let (wa, wb) = (body.find(a).unwrap().clone(), body.find(b).unwrap().clone());
        let (fa, fb) = (far(&wa), far(&wb));
        let cut = size.min(dist(corner, fa) * 0.9).min(dist(corner, fb) * 0.9);
        let toward = |f: Pt| {
            let l = dist(corner, f).max(1e-9);
            (corner.0 + (f.0 - corner.0) / l * cut, corner.1 + (f.1 - corner.1) / l * cut)
        };
        let (pa, pb) = (toward(fa), toward(fb));
        for (id, to) in [(a, pa), (b, pb)] {
            let w = body.find_mut(id).unwrap();
            let k = if same(ends(w).0, corner) { ("x1", "y1") } else { ("x2", "y2") };
            w.setf(k.0, to.0);
            w.setf(k.1, to.1);
        }
        let mut join = wire(pa, pb, wa.f("width"), wa.i("layer") as u16);
        if round {
            let (u, v) = (sub(corner, pa), sub(pb, corner));
            let turn = (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).to_degrees();
            join.setf("curve", (turn * 1000.0).round() / 1000.0);
        }
        body.find_mut(parent).unwrap().children.push(join);
        Ok(())
    };
    if view == View::Lib {
        return crate::libedit::change(p, |p| {
            let c = crate::libedit::canvas(p)?;
            let id = c.id;
            cut(c, id)
        });
    }
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        let scope = match view {
            View::Sch => sheet_mut(body, sheet)?.id,
            _ => body.id,
        };
        cut(body, scope)?;
        if view == View::Sch {
            nets::rebuild(body, sheet);
        }
        Ok(())
    })
}

/// Lines objects up by their reference points.
pub fn align(p: &mut Project, view: View, sheet: usize, ids: &[u64], how: &str) -> Result<(), String> {
    let body = if view == View::Lib { crate::libedit::canvas(p)?.clone() } else { p.doc(view)?.body().clone() };
    let owned = |id: u64| body.parent_of(id).is_some_and(|p| ids.contains(&p.id));
    let mut at: Vec<(u64, Pt)> = ids
        .iter()
        .filter_map(|id| body.find(*id))
        .filter(|n| !(n.tag == "attribute" && owned(n.id)))
        .filter_map(|n| {
            if n.get("x").is_some() {
                Some((n.id, (n.f("x"), n.f("y"))))
            } else if n.get("x1").is_some() {
                Some((n.id, ((n.f("x1") + n.f("x2")) / 2.0, (n.f("y1") + n.f("y2")) / 2.0)))
            } else {
                None
            }
        })
        .collect();
    if at.len() < 2 {
        return Err("Select at least two objects".into());
    }
    let xs: Vec<f64> = at.iter().map(|a| a.1 .0).collect();
    let ys: Vec<f64> = at.iter().map(|a| a.1 .1).collect();
    let min = |v: &[f64]| v.iter().copied().fold(f64::MAX, f64::min);
    let max = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max);
    let n = at.len() as f64 - 1.0;
    let spread: HashMap<u64, f64> = {
        let across = how == "distribute-x";
        at.sort_by(|a, b| if across { a.1 .0.total_cmp(&b.1 .0) } else { a.1 .1.total_cmp(&b.1 .1) });
        let (lo, hi) = if across { (min(&xs), max(&xs)) } else { (min(&ys), max(&ys)) };
        at.iter().enumerate().map(|(i, a)| (a.0, lo + (hi - lo) * i as f64 / n)).collect()
    };
    let moves: Vec<(u64, f64, f64)> = at
        .iter()
        .map(|(id, q)| {
            let (x, y) = match how {
                "left" => (min(&xs), q.1),
                "right" => (max(&xs), q.1),
                "top" => (q.0, max(&ys)),
                "bottom" => (q.0, min(&ys)),
                "center-x" => ((min(&xs) + max(&xs)) / 2.0, q.1),
                "center-y" => (q.0, (min(&ys) + max(&ys)) / 2.0),
                "distribute-x" => (spread[id], q.1),
                "distribute-y" => (q.0, spread[id]),
                _ => *q,
            };
            (*id, x - q.0, y - q.1)
        })
        .collect();
    as_one(p, |p| {
        for (id, dx, dy) in moves {
            if dx.abs() > 1e-6 || dy.abs() > 1e-6 {
                edit::apply(p, view, sheet, &[id], "move", dx, dy)?;
            }
        }
        Ok(())
    })
}

/// The pieces that make one trace with `id`: those on its layer joined to it
/// without passing an end (a pad or a via).
fn trace_of(wires: &[(u64, u16, Pt, Pt)], id: u64, end: impl Fn(Pt) -> bool) -> HashSet<u64> {
    let layer = wires.iter().find(|w| w.0 == id).map(|w| w.1);
    let mut run = HashSet::from([id]);
    let mut next = vec![id];
    while let Some(current) = next.pop() {
        let Some(&(_, _, a, b)) = wires.iter().find(|w| w.0 == current) else { continue };
        for q in [a, b] {
            if end(q) {
                continue;
            }
            for &(other, l, c, d) in wires {
                if Some(l) == layer && (same(c, q) || same(d, q)) && run.insert(other) {
                    next.push(other);
                }
            }
        }
    }
    run
}

/// Rips up from the trace or via picked: one straight piece (`piece`), the
/// trace between pads and vias (`trace`), or all copper joined to it
/// (`connected`). Copper areas are not touched. A via left with no trace goes
/// too, unless a copper area uses it.
pub fn ripup_from(p: &mut Project, id: u64, mode: &str) -> Result<usize, String> {
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let rules = Rules::of(Some(body));
        let copper = board::copper(body, &rules);
        let routed = |c: &Node| c.tag == "via" || (c.tag == "wire" && (1..=16).contains(&c.i("layer")));
        let at = body.list("signals").iter().position(|g| g.children.iter().any(|c| c.id == id && routed(c))).ok_or("Click a trace or via")?;
        let signal = &body.list("signals")[at];
        let name = signal.s("name");
        let pads: Vec<_> = copper.iter().filter(|c| matches!(c.kind, Kind::Pad | Kind::Smd) && c.signal.as_deref() == Some(name)).collect();
        let wires: Vec<(u64, u16, Pt, Pt)> = signal
            .children
            .iter()
            .filter(|c| c.tag == "wire" && routed(c))
            .map(|c| {
                let (a, b) = ends(c);
                (c.id, c.i("layer") as u16, a, b)
            })
            .collect();
        let vias: Vec<(u64, Pt)> = signal.children.iter().filter(|c| c.tag == "via").map(|v| (v.id, (v.f("x"), v.f("y")))).collect();
        let is_via = vias.iter().any(|v| v.0 == id);

        let mut gone: HashSet<u64> = match mode {
            "connected" => {
                // Whatever touches on a shared layer, or meets at a pad.
                let items: Vec<(u64, Shape, u32)> = copper.iter().filter(|c| c.signal.as_deref() == Some(name) && matches!(c.kind, Kind::Wire | Kind::Via)).map(|c| (c.obj, c.shape.clone(), c.layers)).collect();
                let on: Vec<Vec<usize>> = pads
                    .iter()
                    .map(|pad| (0..items.len()).filter(|&i| items[i].2 & pad.layers != 0 && pad.shape.gap(&items[i].1) <= 1e-6).collect())
                    .collect();
                let mut found = HashSet::from([id]);
                let mut next = vec![id];
                while let Some(current) = next.pop() {
                    let mine: Vec<usize> = (0..items.len()).filter(|&i| items[i].0 == current).collect();
                    let by_pad = on.iter().filter(|g| g.iter().any(|i| mine.contains(i))).flatten().copied();
                    let by_touch = (0..items.len()).filter(|&j| mine.iter().any(|&i| items[i].2 & items[j].2 != 0 && items[i].1.gap(&items[j].1) <= 1e-6));
                    for j in by_pad.chain(by_touch).collect::<Vec<_>>() {
                        if found.insert(items[j].0) {
                            next.push(items[j].0);
                        }
                    }
                }
                found
            }
            "trace" if !is_via => trace_of(&wires, id, |q| {
                let layer = wires.iter().find(|w| w.0 == id).map_or(1, |w| w.1);
                vias.iter().any(|v| same(v.1, q)) || pads.iter().any(|c| c.layers & board::layer_bit(layer) != 0 && c.shape.point_dist(q) < 1e-3)
            }),
            _ => HashSet::from([id]),
        };

        let orphans: Vec<u64> = vias
            .iter()
            .filter(|(v, q)| {
                let touched = |w: &&(u64, u16, Pt, Pt)| same(w.2, *q) || same(w.3, *q);
                !gone.contains(v)
                    && wires.iter().filter(touched).any(|w| gone.contains(&w.0))
                    && wires.iter().filter(touched).all(|w| gone.contains(&w.0))
                    && !signal.children.iter().any(|c| c.tag == "polygon" && inside(&board::outline(c, &Place::default()), *q))
            })
            .map(|v| v.0)
            .collect();
        gone.extend(orphans);

        let signal = &mut body.ensure("signals").children[at];
        let before = signal.children.len();
        signal.children.retain(|c| !(routed(c) && gone.contains(&c.id)));
        Ok(before - signal.children.len())
    })
}

/// What a change of layer did: pieces of trace moved, vias added and removed.
#[derive(Default, serde::Serialize)]
pub struct Moved {
    pub pieces: usize,
    pub added: usize,
    pub removed: usize,
    /// Vias that had to sit on a surface pad, for want of room beside it.
    pub on_pad: usize,
}

/// Puts a trace on another copper layer and keeps it connected: vias appear
/// where it now has to reach copper on another layer, and go where they no
/// longer join anything. `whole` takes all of it between pads and vias;
/// otherwise only the piece named. `to` 0 means the other side of the board.
pub fn relayer(p: &mut Project, id: u64, to: u16, whole: bool, drill: f64) -> Result<Moved, String> {
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let rules = Rules::of(Some(body));
        let copper = board::copper(body, &rules);
        let layers = board::copper_layers(body);
        let at = body
            .list("signals")
            .iter()
            .position(|g| g.children.iter().any(|c| c.id == id && c.tag == "wire" && (1..=16).contains(&c.i("layer"))))
            .ok_or("Click a trace")?;
        let signal = &body.list("signals")[at];
        let name = signal.s("name").to_string();
        let from = signal.children.iter().find(|c| c.id == id).map_or(1, |c| c.i("layer")) as u16;
        let to = match to {
            0 if from == 1 => layers.last().copied().unwrap_or(16),
            0 => 1,
            l => l,
        };
        if !layers.contains(&to) {
            return Err("The board has no such copper layer".to_string());
        }
        if to == from {
            return Err("The trace is on that layer already".to_string());
        }
        let pads: Vec<_> = copper.iter().filter(|c| matches!(c.kind, Kind::Pad | Kind::Smd) && c.signal.as_deref() == Some(&name)).collect();
        let vias: Vec<Pt> = signal.children.iter().filter(|c| c.tag == "via").map(|v| (v.f("x"), v.f("y"))).collect();
        let wires: Vec<(u64, u16, Pt, Pt)> = signal
            .children
            .iter()
            .filter(|c| c.tag == "wire" && (1..=16).contains(&c.i("layer")))
            .map(|c| {
                let (a, b) = ends(c);
                (c.id, c.i("layer") as u16, a, b)
            })
            .collect();
        let on_pad = |q: Pt, layer: u16| pads.iter().any(|c| c.layers & board::layer_bit(layer) != 0 && c.shape.point_dist(q) < 1e-3);

        let run = if whole { trace_of(&wires, id, |q| vias.iter().any(|v| same(*v, q)) || on_pad(q, from)) } else { HashSet::from([id]) };

        let mut done = Moved { pieces: run.len(), ..Moved::default() };
        let mut joints: Vec<Pt> = vec![];
        for &(_, _, a, b) in wires.iter().filter(|w| run.contains(&w.0)) {
            for q in [a, b] {
                if !joints.iter().any(|j| same(*j, q)) {
                    joints.push(q);
                }
            }
        }
        let mut new_vias = vec![];
        let mut gone = vec![];
        // Surface pads where a short piece stays on the old layer, so that the
        // via can stand beside the pad and not on it.
        let via_size = rules.via_diameter(&Node::new("via").withf("drill", drill));
        let beside = via_size / 2.0 + rules.len("mdSmdVia");
        let mut stubs: Vec<Pt> = vec![];
        for q in joints {
            // Through pads join every layer by themselves.
            if pads.iter().any(|c| c.kind == Kind::Pad && c.shape.point_dist(q) < 1e-3) {
                continue;
            }
            let meeting: Vec<u16> = wires
                .iter()
                .filter(|w| same(w.2, q) || same(w.3, q))
                .map(|w| if run.contains(&w.0) { to } else { w.1 })
                .collect();
            let smd: Vec<u16> = pads
                .iter()
                .filter(|c| c.kind == Kind::Smd && c.shape.point_dist(q) < 1e-3)
                .map(|c| c.layers.trailing_zeros() as u16 + 1)
                .collect();
            let apart = meeting.iter().chain(&smd).any(|l| *l != to);
            let via = vias.iter().position(|v| same(*v, q));
            match via {
                None if apart => {
                    let pad_only = !smd.is_empty() && meeting.len() == 1 && smd.iter().all(|l| *l == from);
                    if pad_only {
                        stubs.push(q);
                    } else {
                        new_vias.push(q);
                    }
                }
                // A via between two runs that are now on one layer has no work
                // left, unless a copper area on another layer relies on it.
                Some(_) if !apart && (meeting.len() > 1 || !smd.is_empty()) => {
                    let feeds_area = signal.children.iter().any(|c| {
                        c.tag == "polygon" && c.i("layer") as u16 != to && inside(&board::outline(c, &Place::default()), q)
                    });
                    if !feeds_area {
                        gone.push(q);
                    }
                }
                _ => {}
            }
        }

        let pad_shapes: Vec<Shape> = pads.iter().map(|c| c.shape.clone()).collect();
        let signal = &mut body.ensure("signals").children[at];
        for c in signal.children.iter_mut().filter(|c| run.contains(&c.id)) {
            c.set("layer", to as i64);
        }
        let mut kept = vec![];
        for q in stubs {
            let here: Vec<&Shape> = pad_shapes.iter().filter(|s| s.point_dist(q) < 1e-3).collect();
            let wire = signal.children.iter_mut().find(|c| {
                let (a, b) = ends(c);
                run.contains(&c.id) && c.f("curve") == 0.0 && (same(a, q) || same(b, q))
            });
            // The first place along the trace where a via is clear of the pad.
            let spot = wire.and_then(|w| {
                let (a, b) = ends(w);
                let (end, other) = if same(a, q) { ("1", b) } else { ("2", a) };
                let length = dist(q, other);
                let step = 0.05;
                (1..)
                    .map(|n| n as f64 * step)
                    .take_while(|d| *d < length - 0.01)
                    .map(|d| (q.0 + (other.0 - q.0) * d / length, q.1 + (other.1 - q.1) * d / length))
                    .find(|r| here.iter().all(|s| s.point_dist(*r) >= beside))
                    .map(|r| (w, end, r))
            });
            match spot {
                Some((w, end, r)) => {
                    w.setf(&format!("x{end}"), r.0);
                    w.setf(&format!("y{end}"), r.1);
                    kept.push(wire_between(q, r, w.f("width"), from));
                    new_vias.push(r);
                }
                None => {
                    done.on_pad += 1;
                    new_vias.push(q);
                }
            }
        }
        signal.children.extend(kept);
        done.added = new_vias.len();
        done.removed = gone.len();
        signal.children.retain(|c| c.tag != "via" || !gone.iter().any(|q| same(*q, (c.f("x"), c.f("y")))));
        for q in new_vias {
            signal.children.push(Node::new("via").withf("x", q.0).withf("y", q.1).with("extent", "1-16").withf("drill", drill));
        }
        Ok(done)
    })
}

/// Changes one setting on many objects, skipping those that don't have it.
pub fn change_many(p: &mut Project, view: View, sheet: usize, ids: &[u64], key: &str, value: &str, drill: f64) -> Result<usize, String> {
    let body = if view == View::Lib { crate::libedit::canvas(p)?.clone() } else { p.doc(view)?.body().clone() };
    let in_net = |id: u64| {
        let nets = body.list("sheets").iter().flat_map(|s| s.list("nets"));
        body.list("signals").iter().any(|s| s.children.iter().any(|c| c.id == id))
            || nets.flat_map(|n| &n.children).any(|seg| seg.children.iter().any(|c| c.id == id))
    };
    let fits = |n: &Node| match key {
        "width" => matches!(n.tag.as_str(), "wire" | "circle" | "polygon" | "dimension"),
        "layer" => matches!(n.tag.as_str(), "wire" | "circle" | "rectangle" | "polygon" | "text" | "dimension" | "smd"),
        "size" => matches!(n.tag.as_str(), "text" | "label" | "attribute"),
        "ratio" | "align" | "font" => matches!(n.tag.as_str(), "text" | "label" | "attribute"),
        "drill" => matches!(n.tag.as_str(), "via" | "hole" | "pad"),
        "diameter" => matches!(n.tag.as_str(), "via" | "pad"),
        // Vias come in fewer shapes than pads.
        "shape" => n.tag == "pad" || (n.tag == "via" && matches!(value, "round" | "square" | "octagon")),
        "class" => n.tag == "wire" && in_net(n.id),
        "device" | "technology" => n.tag == "instance",
        "isolate" | "rank" | "thermals" | "spacing" | "pour" | "orphans" => n.tag == "polygon",
        "style" | "curve" | "cap" => n.tag == "wire",
        "value" => matches!(n.tag.as_str(), "instance" | "element"),
        "length" | "direction" | "function" | "visible" | "swaplevel" => n.tag == "pin",
        "roundness" | "dx" | "dy" => n.tag == "smd",
        _ => false,
    };
    let targets: Vec<u64> = ids.iter().copied().filter(|id| body.find(*id).is_some_and(fits)).collect();
    if targets.is_empty() {
        return Err(format!("Nothing selected has a {key} to change"));
    }
    let count = targets.len();
    as_one(p, |p| {
        for id in targets {
            // A trace changes layer with its vias, not just its number.
            let trace = key == "layer"
                && view == View::Brd
                && p.doc(view)?.body().list("signals").iter().flat_map(|s| &s.children).any(|c| c.id == id && c.tag == "wire" && (1..=16).contains(&c.i("layer")));
            if trace {
                let layer = value.parse::<u16>().ok().filter(|l| (1..=16).contains(l)).ok_or("A trace can only go to a copper layer")?;
                if p.doc(view)?.body().find(id).is_some_and(|w| w.i("layer") != layer as i64) {
                    relayer(p, id, layer, false, drill)?;
                }
                continue;
            }
            edit::set_property(p, view, sheet, id, key, value)?;
        }
        Ok(count)
    })
}

// ---------- attributes ----------

/// The attributes a person has given a part.
pub fn attributes(body: &Node, n: &Node) -> Vec<Value> {
    let owner = if n.tag == "instance" { body.named("parts", n.s("part")) } else { Some(n) };
    owner
        .map(|o| {
            o.children
                .iter()
                .filter(|c| c.tag == "attribute" && !matches!(c.s("name"), "NAME" | "VALUE"))
                .map(|c| json!({"name": c.s("name"), "value": c.s("value")}))
                .collect()
        })
        .unwrap_or_default()
}

/// Sets an attribute on a part, or removes it when `value` is None.
pub fn set_attribute(p: &mut Project, view: View, id: u64, name: &str, value: Option<&str>) -> Result<(), String> {
    let name = name.trim().to_uppercase().replace(' ', "_");
    if name.is_empty() || name == "NAME" || name == "VALUE" {
        return Err("Choose another name for the attribute".into());
    }
    let part = {
        let n = p.doc(view)?.body().find(id).ok_or("That object is gone")?;
        match n.tag.as_str() {
            "instance" => n.s("part").to_string(),
            "element" => n.s("name").to_string(),
            _ => return Err("Attributes belong to parts".into()),
        }
    };
    let put = |owner: &mut Node, on_board: bool| {
        owner.children.retain(|c| !(c.tag == "attribute" && c.s("name") == name && value.is_none()));
        let Some(value) = value else { return };
        if let Some(a) = owner.children.iter_mut().find(|c| c.tag == "attribute" && c.s("name") == name) {
            a.set("value", value);
            return;
        }
        let mut a = Node::new("attribute").with("name", &name).with("value", value);
        if on_board {
            a.set("x", num(owner.f("x")));
            a.set("y", num(owner.f("y")));
            a.set("size", "1.778");
            a.set("layer", 27);
            a.set("display", "off");
        }
        owner.children.push(a);
    };
    p.change(|p| {
        if let Some(s) = &mut p.sch {
            if let Some(x) = s.body_mut().child_mut("parts").and_then(|x| x.children.iter_mut().find(|x| x.s("name") == part)) {
                put(x, false);
            }
        }
        if let Some(b) = &mut p.brd {
            if let Some(x) = b.body_mut().child_mut("elements").and_then(|x| x.children.iter_mut().find(|x| x.s("name") == part)) {
                put(x, true);
            }
        }
        Ok(())
    })
}

// ---------- net classes ----------

pub fn classes(p: &Project) -> Vec<Value> {
    let Some(doc) = p.sch.as_ref().or(p.brd.as_ref()) else { return vec![] };
    doc.body()
        .list("classes")
        .iter()
        .map(|c| {
            let clearance = c.children.iter().filter(|x| x.tag == "clearance").map(|x| x.f("value")).fold(0.0, f64::max);
            json!({"number": c.i("number"), "name": c.s("name"), "width": c.f("width"), "drill": c.f("drill"), "clearance": clearance})
        })
        .collect()
}

pub fn set_classes(p: &mut Project, list: &[Value]) -> Result<(), String> {
    let mut nodes = vec![];
    let mut seen = HashSet::new();
    for c in list {
        let number = c["number"].as_i64().unwrap_or(0);
        let name = c["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            continue;
        }
        if !(0..16).contains(&number) || !seen.insert(number) {
            return Err("Class numbers run from 0 to 15, each used once".into());
        }
        let v = |k: &str| c[k].as_f64().unwrap_or(0.0).max(0.0);
        let mut n = Node::new("class").with("number", number).with("name", name).withf("width", v("width")).withf("drill", v("drill"));
        if v("clearance") > 0.0 {
            n.children.push(Node::new("clearance").with("class", number).withf("value", v("clearance")));
        }
        nodes.push(n);
    }
    if !seen.contains(&0) {
        return Err("Keep class 0, the default".into());
    }
    p.change(|p| {
        for d in [&mut p.sch, &mut p.brd].into_iter().flatten() {
            let body = d.body_mut();
            body.ensure("classes").children = nodes.clone();
        }
        Ok(())
    })
}

// ---------- design rules ----------

/// (key, what it means, group)
pub const RULE_FIELDS: &[(&str, &str, &str)] = &[
    ("mdWireWire", "Wire to wire", "Clearance"),
    ("mdWirePad", "Wire to pad", "Clearance"),
    ("mdWireVia", "Wire to via", "Clearance"),
    ("mdPadPad", "Pad to pad", "Clearance"),
    ("mdPadVia", "Pad to via", "Clearance"),
    ("mdViaVia", "Via to via", "Clearance"),
    ("mdSmdPad", "Surface pad to pad", "Clearance"),
    ("mdSmdVia", "Surface pad to via", "Clearance"),
    ("mdSmdSmd", "Surface pad to surface pad", "Clearance"),
    ("mdCopperDimension", "Copper to board edge", "Distance"),
    ("mdDrill", "Hole to hole", "Distance"),
    ("msWidth", "Smallest track width", "Sizes"),
    ("msDrill", "Smallest drill", "Sizes"),
    ("rvPadTop", "Pad ring (share of drill)", "Restring"),
    ("rlMinPadTop", "Pad ring, smallest", "Restring"),
    ("rlMaxPadTop", "Pad ring, largest", "Restring"),
    ("rvViaOuter", "Via ring (share of drill)", "Restring"),
    ("rlMinViaOuter", "Via ring, smallest", "Restring"),
    ("rlMaxViaOuter", "Via ring, largest", "Restring"),
    ("mlMinStopFrame", "Solder mask opening, smallest", "Masks"),
    ("mlMaxStopFrame", "Solder mask opening, largest", "Masks"),
    ("slThermalIsolate", "Thermal gap", "Supply"),
];

pub fn rules(brd: Option<&Node>) -> Vec<Value> {
    let stored: HashMap<&str, &str> = brd
        .and_then(|b| b.child("designrules"))
        .map(|d| d.children.iter().filter(|c| c.tag == "param").map(|c| (c.s("name"), c.s("value"))).collect())
        .unwrap_or_default();
    RULE_FIELDS
        .iter()
        .map(|(key, label, group)| {
            let fallback = DEFAULT_RULES.iter().find(|d| d.0 == *key).map(|d| d.1).unwrap_or("");
            json!({"key": key, "label": label, "group": group, "value": stored.get(key).copied().unwrap_or(fallback)})
        })
        .collect()
}

pub fn set_rules(p: &mut Project, values: &[(String, String)]) -> Result<(), String> {
    for (k, v) in values {
        // Only the settings shown to a person are checked; a rules file holds
        // lists and names too.
        let ok = !RULE_FIELDS.iter().any(|f| f.0 == k) || if k.starts_with("rv") { v.trim().parse::<f64>().is_ok() } else { length(v).is_some() };
        if !ok {
            return Err(format!("\"{v}\" is not a size. Write it like 6mil or 0.15mm."));
        }
    }
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let rules = body.ensure("designrules");
        if rules.get("name").is_none() {
            rules.set("name", "default");
        }
        for (k, v) in values {
            match rules.children.iter_mut().find(|c| c.tag == "param" && c.s("name") == k) {
                Some(c) => c.set("value", v.trim()),
                None => rules.children.push(Node::new("param").with("name", k).with("value", v.trim())),
            }
        }
        Ok(())
    })
}

/// The roundness given to every SMD pad, and whether it is in force.
pub fn corners(brd: &Node) -> Value {
    let rules = crate::model::Rules::of(Some(brd));
    let share = rules.num("srRoundness").clamp(0.0, 1.0);
    json!({"percent": (share * 100.0).round(), "exact": rules.text("srExactRoundness") == "yes"})
}

/// Writes the rule into a board. With no percentage, pads go back to the
/// corners their parts drew.
pub fn put_corners(brd: &mut Node, percent: Option<f64>) {
    let share = percent.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0;
    // The limits are written so that the original, which does not know the
    // "exact" line, rounds by the same share.
    let largest = if share > 0.0 { "1000mil" } else { "0mil" };
    let values = [
        ("srRoundness", share.to_string()),
        ("srMinRoundness", "0mil".to_string()),
        ("srMaxRoundness", largest.to_string()),
        ("srExactRoundness", if percent.is_some() { "yes" } else { "no" }.to_string()),
    ];
    let rules = brd.ensure("designrules");
    if rules.get("name").is_none() {
        rules.set("name", "default");
    }
    for (k, v) in values {
        match rules.children.iter_mut().find(|c| c.tag == "param" && c.s("name") == k) {
            Some(c) => c.set("value", &v),
            None => rules.children.push(Node::new("param").with("name", k).with("value", &v)),
        }
    }
}

pub fn set_corners(p: &mut Project, percent: Option<f64>) -> Result<(), String> {
    p.change(|p| {
        put_corners(p.doc_mut(View::Brd)?.body_mut(), percent);
        Ok(())
    })
}

/// A .dru rules file: one "name = value" per line.
pub fn read_dru(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric()))
        .collect()
}

pub fn write_dru(brd: &Node) -> String {
    brd.child("designrules")
        .map(|d| {
            d.children
                .iter()
                .filter(|c| c.tag == "param")
                .map(|c| format!("{} = {}\n", c.s("name"), c.s("value")))
                .collect()
        })
        .unwrap_or_default()
}

// ---------- layers ----------

/// Adds a layer to every open file, or renames and recolours an existing one.
pub fn set_layer(p: &mut Project, number: i64, name: &str, color: i64) -> Result<(), String> {
    if !(1..=255).contains(&number) {
        return Err("Layer numbers run from 1 to 255".into());
    }
    let name = name.trim().replace(' ', "_");
    if name.is_empty() {
        return Err("Give the layer a name".into());
    }
    for d in [&mut p.sch, &mut p.brd, &mut p.lib].into_iter().flatten() {
        let layers = d.drawing_mut().ensure("layers");
        match layers.children.iter_mut().find(|l| l.i("number") == number) {
            Some(l) => {
                l.set("name", &name);
                l.set("color", color);
            }
            None => {
                let at = layers.children.iter().position(|l| l.i("number") > number).unwrap_or(layers.children.len());
                layers.children.insert(
                    at,
                    Node::new("layer")
                        .with("number", number)
                        .with("name", &name)
                        .with("color", color)
                        .with("fill", 1)
                        .with("visible", "yes")
                        .with("active", "yes"),
                );
            }
        }
    }
    p.dirty = true;
    Ok(())
}

// ---------- parts ----------

/// Moves net and bus wire ends along when pins move.
fn move_ends(sch: &mut Node, sheet: usize, moves: &[(Pt, Pt)]) -> Result<(), String> {
    let map: HashMap<(i64, i64), Pt> = moves.iter().map(|m| (key(m.0), m.1)).collect();
    let sh = sheet_mut(sch, sheet)?;
    for container in ["nets", "busses"] {
        let Some(list) = sh.child_mut(container) else { continue };
        for w in list.children.iter_mut().flat_map(|n| &mut n.children).flat_map(|s| &mut s.children) {
            let pairs: &[(&str, &str)] = match w.tag.as_str() {
                "wire" => &[("x1", "y1"), ("x2", "y2")],
                "junction" => &[("x", "y")],
                _ => &[],
            };
            for (kx, ky) in pairs {
                if let Some(to) = map.get(&key((w.f(kx), w.f(ky)))) {
                    w.setf(kx, to.0);
                    w.setf(ky, to.1);
                }
            }
        }
    }
    Ok(())
}

fn pin_positions(sch: &Node) -> HashMap<(usize, String, String, String), Pt> {
    let mut out = HashMap::new();
    for (i, sh) in sch.list("sheets").iter().enumerate() {
        for p in sheet_pins(sch, sh) {
            out.insert((i, p.part.clone(), p.gate.clone(), p.pin.s("name").to_string()), p.at);
        }
    }
    out
}

fn follow_pins(sch: &mut Node, before: &HashMap<(usize, String, String, String), Pt>) -> Result<(), String> {
    let after = pin_positions(sch);
    for i in 0..sch.list("sheets").len() {
        let moves: Vec<(Pt, Pt)> = before
            .iter()
            .filter(|(k, _)| k.0 == i)
            .filter_map(|(k, a)| after.get(k).filter(|b| !same(*a, **b)).map(|b| (*a, *b)))
            .collect();
        if !moves.is_empty() {
            move_ends(sch, i, &moves)?;
        }
        nets::rebuild(sch, i);
    }
    Ok(())
}

/// Swaps a part for another device, keeping connections between pins of the
/// same name.
pub fn replace(p: &mut Project, id: u64, lib: &Node, lib_name: &str, deviceset: &str, device: &str) -> Result<(), String> {
    let (name, spot) = {
        let body = p.doc(View::Sch)?.body();
        let n = body.find(id).filter(|n| n.tag == "instance").ok_or("Pick a part on the schematic")?;
        let name = n.s("part").to_string();
        let spot = p.brd.as_ref().and_then(|b| b.body().named("elements", &name)).map(|e| {
            (e.f("x"), e.f("y"), e.get("rot").map(str::to_string))
        });
        (name, spot)
    };
    as_one(p, |p| {
        p.change(|p| {
            let body = p.doc_mut(View::Sch)?.body_mut();
            let before = pin_positions(body);
            let libname = edit::import_device(body, lib, lib_name, deviceset)?;
            let ds = lib.named("devicesets", deviceset).ok_or("Missing part")?;
            let gates: Vec<String> = ds.list("gates").iter().map(|g| g.s("name").to_string()).collect();
            let old: Vec<String> = body
                .list("sheets")
                .iter()
                .flat_map(|s| s.list("instances"))
                .filter(|i| i.s("part") == name)
                .map(|i| i.s("gate").to_string())
                .collect();
            let gate_map: HashMap<String, String> = old
                .iter()
                .enumerate()
                .filter_map(|(k, g)| {
                    let to = if gates.contains(g) { Some(g.clone()) } else { gates.get(k).cloned() };
                    to.map(|t| (g.clone(), t))
                })
                .collect();
            if let Some(x) = body.child_mut("parts").and_then(|x| x.children.iter_mut().find(|x| x.s("name") == name)) {
                x.set("library", &libname);
                x.set("deviceset", deviceset);
                x.set("device", device);
                x.attrs.retain(|a| !matches!(a.0.as_str(), "technology" | "library_urn" | "package3d_urn"));
                if ds.s("uservalue") != "yes" {
                    x.attrs.retain(|a| a.0 != "value");
                }
            }
            if let Some(sheets) = body.child_mut("sheets") {
                for sh in &mut sheets.children {
                    let list = &mut sh.ensure("instances").children;
                    list.retain(|i| i.s("part") != name || gate_map.contains_key(i.s("gate")));
                    for i in list.iter_mut().filter(|i| i.s("part") == name) {
                        let to = gate_map[i.s("gate")].clone();
                        i.set("gate", to);
                    }
                }
            }
            // Pins are matched by name through the gate renaming.
            let renamed: HashMap<_, _> = before
                .into_iter()
                .map(|(mut k, at)| {
                    if k.1 == name {
                        if let Some(g) = gate_map.get(&k.2) {
                            k.2 = g.clone();
                        }
                    }
                    (k, at)
                })
                .collect();
            follow_pins(body, &renamed)
        })?;
        // The footprint stays where the old one was.
        if let Some((x, y, rot)) = &spot {
            p.change(|p| {
                let body = p.doc_mut(View::Brd)?.body_mut();
                if let Some(e) = body.child_mut("elements").and_then(|e| e.children.iter_mut().find(|e| e.s("name") == name)) {
                    e.setf("x", *x);
                    e.setf("y", *y);
                    if let Some(r) = rot {
                        e.set("rot", r);
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    })
}

/// Brings the copies of library entries inside the design up to date.
pub fn update(p: &mut Project, fresh: &HashMap<String, Node>) -> Result<usize, String> {
    p.change(|p| {
        let mut count = 0;
        let mut refresh = |body: &mut Node| {
            let Some(libs) = body.child_mut("libraries") else { return };
            for l in &mut libs.children {
                let Some(new) = fresh.get(l.s("name")) else { continue };
                for container in ["packages", "symbols", "devicesets"] {
                    let Some(c) = l.child_mut(container) else { continue };
                    for item in &mut c.children {
                        if let Some(n) = new.named(container, item.s("name")) {
                            if !crate::edit::same_tree(item, n) {
                                let mut n = n.clone();
                                n.renew_ids();
                                *item = n;
                                count += 1;
                            }
                        }
                    }
                }
            }
        };
        if let Some(s) = &mut p.sch {
            let before = pin_positions(s.body());
            refresh(s.body_mut());
            follow_pins(s.body_mut(), &before)?;
        }
        if let Some(b) = &mut p.brd {
            refresh(b.body_mut());
        }
        Ok(count)
    })
}

/// Places another gate of a part that is already on the schematic.
pub fn invoke(p: &mut Project, sheet: usize, part: &str, gate: &str, at: Pt) -> Result<u64, String> {
    p.change(|p| {
        let body = p.doc_mut(View::Sch)?.body_mut();
        let used = body.list("sheets").iter().flat_map(|s| s.list("instances")).any(|i| i.s("part") == part && i.s("gate") == gate);
        if used {
            return Err(format!("Gate {gate} of {part} is already placed"));
        }
        let i = Node::new("instance").with("part", part).with("gate", gate).withf("x", at.0).withf("y", at.1);
        let id = i.id;
        sheet_mut(body, sheet)?.ensure("instances").children.push(i);
        nets::rebuild(body, sheet);
        Ok(id)
    })
}

/// Gates of a part not yet on any sheet.
pub fn free_gates(body: &Node, part: &str) -> Vec<String> {
    let Some(x) = body.named("parts", part) else { return vec![] };
    let Some(info) = PartInfo::of(body, x) else { return vec![] };
    let used: HashSet<&str> = body
        .list("sheets")
        .iter()
        .flat_map(|s| s.list("instances"))
        .filter(|i| i.s("part") == part)
        .map(|i| i.s("gate"))
        .collect();
    info.deviceset.list("gates").iter().map(|g| g.s("name").to_string()).filter(|g| !used.contains(g.as_str())).collect()
}

/// Exchanges two interchangeable pins of a part.
pub fn pinswap(p: &mut Project, sheet: usize, a: Pt, b: Pt) -> Result<(), String> {
    p.change(|p| {
        let body = p.doc_mut(View::Sch)?.body_mut();
        {
            let sh = body.list("sheets").get(sheet).ok_or("No such sheet")?;
            let pins = sheet_pins(body, sh);
            let find = |q: Pt| pins.iter().find(|x| dist(x.at, q) < 1.0).ok_or("Click two pins");
            let (x, y) = (find(a)?, find(b)?);
            if x.part != y.part {
                return Err("Both pins must belong to the same part".into());
            }
            let level = x.pin.i("swaplevel");
            if level == 0 || level != y.pin.i("swaplevel") {
                return Err("The library doesn't mark these two pins as swappable".into());
            }
            let (pa, pb) = (x.at, y.at);
            move_ends(body, sheet, &[(pa, pb), (pb, pa)])?;
        }
        nets::rebuild(body, sheet);
        Ok(())
    })
}

/// Exchanges two interchangeable gates.
pub fn gateswap(p: &mut Project, sheet: usize, a: u64, b: u64) -> Result<(), String> {
    p.change(|p| {
        let body = p.doc_mut(View::Sch)?.body_mut();
        let get = |id: u64| -> Result<(String, String, String, i64), String> {
            let i = body.find(id).filter(|n| n.tag == "instance").ok_or("Click two gates")?;
            let part = body.named("parts", i.s("part")).ok_or("Missing part")?;
            let info = PartInfo::of(body, part).ok_or("Missing library entry")?;
            let g = info.gate(i.s("gate")).ok_or("Missing gate")?;
            Ok((i.s("part").into(), i.s("gate").into(), g.s("symbol").into(), g.i("swaplevel")))
        };
        let (x, y) = (get(a)?, get(b)?);
        if x.2 != y.2 || x.3 == 0 || x.3 != y.3 {
            return Err("The library doesn't mark these two gates as swappable".into());
        }
        for (id, to) in [(a, &y), (b, &x)] {
            let i = body.find_mut(id).ok_or("Missing gate")?;
            i.set("part", &to.0);
            i.set("gate", &to.1);
        }
        nets::rebuild(body, sheet);
        Ok(())
    })
}

// ---------- finding things ----------

/// Everything that belongs to a part, net or signal name in one view.
pub fn named_ids(body: &Node, board: bool, sheet: usize, name: &str) -> Vec<u64> {
    let same_name = |a: &str| a.eq_ignore_ascii_case(name);
    let mut out = vec![];
    if board {
        out.extend(body.list("elements").iter().filter(|e| same_name(e.s("name"))).map(|e| e.id));
        for s in body.list("signals").iter().filter(|s| same_name(s.s("name"))) {
            out.extend(s.children.iter().filter(|c| c.tag != "contactref").map(|c| c.id));
        }
    } else if let Some(sh) = body.list("sheets").get(sheet) {
        out.extend(sh.list("instances").iter().filter(|i| same_name(i.s("part"))).map(|i| i.id));
        for n in sh.list("nets").iter().chain(sh.list("busses")).filter(|n| same_name(n.s("name"))) {
            out.extend(n.children.iter().flat_map(|s| &s.children).map(|c| c.id));
        }
    }
    out
}

/// The name of the part or net an object belongs to.
pub fn name_of(body: &Node, board: bool, sheet: usize, id: u64) -> Option<String> {
    let n = body.find(id)?;
    match n.tag.as_str() {
        "element" => return Some(n.s("name").into()),
        "instance" => return Some(n.s("part").into()),
        _ => {}
    }
    if board {
        body.list("signals").iter().find(|s| s.children.iter().any(|c| c.id == id)).map(|s| s.s("name").into())
    } else {
        let sh = body.list("sheets").get(sheet)?;
        sh.list("nets")
            .iter()
            .chain(sh.list("busses"))
            .find(|x| x.children.iter().any(|seg| seg.children.iter().any(|c| c.id == id)))
            .map(|x| x.s("name").into())
    }
}

/// Lists of parts and nets for the browser panel.
pub fn browse(body: &Node, board: bool) -> Value {
    let mut parts = vec![];
    let mut nets: Vec<Value> = vec![];
    if board {
        for e in body.list("elements") {
            parts.push(json!({"name": e.s("name"), "value": e.s("value"), "detail": e.s("package"), "sheet": 0, "x": e.f("x"), "y": e.f("y")}));
        }
        let at: HashMap<&str, Pt> = body.list("elements").iter().map(|e| (e.s("name"), (e.f("x"), e.f("y")))).collect();
        for s in body.list("signals") {
            let contacts: Vec<&Node> = s.children.iter().filter(|c| c.tag == "contactref").collect();
            let q = contacts.first().and_then(|c| at.get(c.s("element"))).copied().unwrap_or_default();
            let open = s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 19).count();
            let note = if open > 0 { format!(", {open} to route") } else { String::new() };
            nets.push(json!({"name": s.s("name"), "detail": format!("{} pads{note}", contacts.len()), "sheet": 0, "x": q.0, "y": q.1}));
        }
    } else {
        let mut seen = HashSet::new();
        for (k, sh) in body.list("sheets").iter().enumerate() {
            for i in sh.list("instances") {
                if !seen.insert(i.s("part").to_string()) {
                    continue;
                }
                let Some(x) = body.named("parts", i.s("part")) else { continue };
                let value = PartInfo::of(body, x).map(|p| p.value()).unwrap_or_default();
                parts.push(json!({"name": i.s("part"), "value": value, "detail": x.s("deviceset"), "sheet": k, "x": i.f("x"), "y": i.f("y")}));
            }
        }
        let mut names = HashSet::new();
        for (k, sh) in body.list("sheets").iter().enumerate() {
            for n in sh.list("nets") {
                if !names.insert(n.s("name").to_string()) {
                    continue;
                }
                let pins = body
                    .list("sheets")
                    .iter()
                    .flat_map(|s| s.list("nets"))
                    .filter(|x| x.s("name") == n.s("name"))
                    .flat_map(|x| &x.children)
                    .flat_map(|s| &s.children)
                    .filter(|c| c.tag == "pinref" || c.tag == "portref")
                    .count();
                let q = n.children.iter().flat_map(|s| &s.children).find(|c| c.tag == "wire").map(|w| ends(w).0).unwrap_or_default();
                let plural = if pins == 1 { "" } else { "s" };
                nets.push(json!({"name": n.s("name"), "detail": format!("{pins} pin{plural}"), "sheet": k, "x": q.0, "y": q.1}));
            }
        }
    }
    let by_name = |a: &Value, b: &Value| natural(a["name"].as_str().unwrap_or("")).cmp(&natural(b["name"].as_str().unwrap_or("")));
    parts.sort_by(by_name);
    nets.sort_by(by_name);
    json!({"parts": parts, "nets": nets})
}

/// R2 before R10.
pub fn natural(s: &str) -> (String, u64, String) {
    let stem = s.trim_end_matches(|c: char| c.is_ascii_digit());
    (stem.to_string(), s[stem.len()..].parse().unwrap_or(0), s.to_string())
}

// ---------- board helpers ----------

/// Joins wires that run straight on into each other.
pub fn optimize(p: &mut Project, view: View, sheet: usize) -> Result<usize, String> {
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        let mut fixed: HashSet<(i64, i64)> = HashSet::new();
        if view == View::Brd {
            let rules = Rules::of(Some(body));
            for c in board::copper(body, &rules) {
                if matches!(c.kind, Kind::Pad | Kind::Smd | Kind::Via) {
                    fixed.extend(c.anchors.iter().map(|a| key(*a)));
                }
            }
        } else if let Some(sh) = body.list("sheets").get(sheet) {
            fixed.extend(sheet_pins(body, sh).iter().map(|p| key(p.at)));
        }
        let mut merged = 0;
        let mut tidy = |list: &mut Vec<Node>| {
            let junctions: HashSet<(i64, i64)> = list.iter().filter(|c| c.tag == "junction").map(|c| key((c.f("x"), c.f("y")))).collect();
            loop {
                let mut found = None;
                'outer: for (i, a) in list.iter().enumerate() {
                    if a.tag != "wire" || a.i("layer") == 19 || a.f("curve") != 0.0 {
                        continue;
                    }
                    let (a1, a2) = ends(a);
                    for (joint, start) in [(a2, a1), (a1, a2)] {
                        if fixed.contains(&key(joint)) || junctions.contains(&key(joint)) {
                            continue;
                        }
                        let here: Vec<usize> = list
                            .iter()
                            .enumerate()
                            .filter(|(j, w)| *j != i && w.tag == "wire" && w.i("layer") != 19 && (same(ends(w).0, joint) || same(ends(w).1, joint)))
                            .map(|x| x.0)
                            .collect();
                        let [j] = here.as_slice() else { continue };
                        let b = &list[*j];
                        if b.i("layer") != a.i("layer") || b.f("width") != a.f("width") || b.f("curve") != 0.0 {
                            continue;
                        }
                        let end = if same(ends(b).0, joint) { ends(b).1 } else { ends(b).0 };
                        let (u, v) = (sub(joint, start), sub(end, joint));
                        if (u.0 * v.1 - u.1 * v.0).abs() < 1e-6 && u.0 * v.0 + u.1 * v.1 > 0.0 {
                            found = Some((i, *j, start, end));
                            break 'outer;
                        }
                    }
                }
                let Some((i, j, start, end)) = found else { break };
                list[i].setf("x1", start.0);
                list[i].setf("y1", start.1);
                list[i].setf("x2", end.0);
                list[i].setf("y2", end.1);
                list.remove(j);
                merged += 1;
            }
        };
        if view == View::Brd {
            if let Some(ss) = body.child_mut("signals") {
                ss.children.iter_mut().for_each(|s| tidy(&mut s.children));
            }
        } else {
            let sh = sheet_mut(body, sheet)?;
            if let Some(ns) = sh.child_mut("nets") {
                ns.children.iter_mut().flat_map(|n| &mut n.children).for_each(|s| tidy(&mut s.children));
            }
        }
        Ok(merged)
    })
}

/// Gives each connected surface pad of one part a short stub and a via.
pub fn fanout(p: &mut Project, id: u64, width: f64, drill: f64) -> Result<usize, String> {
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let rules = Rules::of(Some(body));
        let element = body.find(id).filter(|n| n.tag == "element").ok_or("Pick a part on the board")?;
        let center = (element.f("x"), element.f("y"));
        let mut copper = board::copper(body, &rules);
        let pads: Vec<(Pt, f64, String, u16)> = copper
            .iter()
            .filter(|c| c.owner == id && c.kind == Kind::Smd)
            .filter_map(|c| {
                let b = c.shape.bbox();
                let size = (b.2 - b.0).max(b.3 - b.1);
                Some((c.anchors[0], size, c.signal.clone()?, c.layers.trailing_zeros() as u16 + 1))
            })
            .collect();
        let gap = rules.len("mdSmdVia");
        let mut made = 0;
        for (at, size, signal, layer) in pads {
            let d = sub(at, center);
            let out = if d.0.abs() > d.1.abs() { (d.0.signum(), 0.0) } else { (0.0, d.1.signum()) };
            let via = Node::new("via").with("extent", "1-16").withf("drill", drill);
            let radius = rules.via_diameter(&via) / 2.0;
            let reach = size / 2.0 + radius + gap + 0.1;
            // Outward first, then further out, then inward.
            let spot = [reach, reach + 2.0 * radius + gap, -reach].iter().map(|r| (at.0 + out.0 * r, at.1 + out.1 * r)).find(|q| {
                let dot = Shape::disc(*q, radius);
                copper.iter().filter(|c| c.signal.as_deref() != Some(signal.as_str()) || c.kind == Kind::Via).all(|c| c.shape.gap(&dot) >= gap)
            });
            let Some(q) = spot else { continue };
            let done = copper.iter().any(|c| c.kind == Kind::Wire && c.signal.as_deref() == Some(signal.as_str()) && c.anchors.iter().any(|a| same(*a, at)));
            if done {
                continue;
            }
            if let Some(s) = body.child_mut("signals").and_then(|s| s.children.iter_mut().find(|s| s.s("name") == signal)) {
                s.children.push(wire(at, q, width, layer));
                s.children.push(via.withf("x", q.0).withf("y", q.1));
                made += 1;
            }
            copper = board::copper(body, &rules);
        }
        if made == 0 {
            return Err("Nothing to fan out: its surface pads are unconnected, already routed, or have no room for a via".into());
        }
        Ok(made)
    })
}

/// Routed copper length of a signal.
pub fn signal_length(signal: &Node) -> f64 {
    signal
        .children
        .iter()
        .filter(|c| c.tag == "wire" && c.i("layer") <= 16)
        .map(|w| {
            let (a, b) = ends(w);
            arc_points(a, b, w.f("curve")).windows(2).map(|s| dist(s[0], s[1])).sum::<f64>()
        })
        .sum()
}

/// Lengthens a signal to a target by folding one straight piece into a
/// zig-zag.
pub fn meander(p: &mut Project, id: u64, target: f64) -> Result<(), String> {
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let s = body
            .child_mut("signals")
            .and_then(|s| s.children.iter_mut().find(|s| s.children.iter().any(|c| c.id == id)))
            .ok_or("Pick a routed piece of a signal")?;
        let now = signal_length(s);
        let extra = target - now;
        if extra <= 0.01 {
            return Err(format!("The signal is already {now:.2} mm long"));
        }
        let i = s.children.iter().position(|c| c.id == id).ok_or("Pick a routed piece")?;
        let w = s.children[i].clone();
        if w.tag != "wire" || w.i("layer") > 16 || w.f("curve") != 0.0 {
            return Err("Pick a straight routed piece".into());
        }
        let (a, b) = ends(&w);
        let len = dist(a, b);
        let width = w.f("width");
        let pitch = (width * 5.0).max(1.0);
        let room = (len / pitch).floor() as usize;
        if room == 0 {
            return Err("That piece is too short to fold".into());
        }
        let humps = ((extra / 5.0).ceil() as usize).clamp(1, room);
        let amp = extra / (2.0 * humps as f64);
        let u = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let v = (-u.1, u.0);
        let start = (len - humps as f64 * pitch) / 2.0;
        let at = |along: f64, up: f64| (a.0 + u.0 * along + v.0 * up, a.1 + u.1 * along + v.1 * up);
        let mut pts = vec![a];
        for k in 0..humps {
            let x = start + k as f64 * pitch;
            pts.extend([at(x + pitch * 0.25, 0.0), at(x + pitch * 0.25, amp), at(x + pitch * 0.75, amp), at(x + pitch * 0.75, 0.0)]);
        }
        pts.push(b);
        let pieces: Vec<Node> = pts.windows(2).filter(|q| !same(q[0], q[1])).map(|q| wire(q[0], q[1], width, w.i("layer") as u16)).collect();
        s.children.splice(i..=i, pieces);
        Ok(())
    })
}

/// Connects pads by hand on a board that has no schematic.
pub fn signal(p: &mut Project, pts: &[Pt], name: &str) -> Result<String, String> {
    if p.sch.is_some() {
        return Err("This board has a schematic. Draw the net there.".into());
    }
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let mut hits = vec![];
        for &q in pts {
            let mut found = None;
            for e in body.list("elements") {
                let Some(k) = board::package(body, e) else { continue };
                let place = place_of(e);
                for c in k.children.iter().filter(|c| matches!(c.tag.as_str(), "pad" | "smd")) {
                    let d = dist(place.pt((c.f("x"), c.f("y"))), q);
                    if d < 1.0 && found.as_ref().is_none_or(|f: &(f64, String, String)| d < f.0) {
                        found = Some((d, e.s("name").to_string(), c.s("name").to_string()));
                    }
                }
            }
            let f = found.ok_or("Click on pads")?;
            hits.push((f.1, f.2));
        }
        if hits.len() < 2 {
            return Err("Click at least two pads".into());
        }
        let on = |s: &Node| s.children.iter().any(|c| c.tag == "contactref" && hits.iter().any(|h| h.0 == c.s("element") && h.1 == c.s("pad")));
        let signals = body.ensure("signals");
        let name = if !name.is_empty() {
            name.to_string()
        } else if let Some(s) = signals.children.iter().find(|s| on(s)) {
            s.s("name").to_string()
        } else {
            next_name("S$", signals.children.iter().map(|s| s.s("name")))
        };
        // Signals that already hold one of the pads are merged into this one.
        for s in &mut signals.children {
            if on(s) {
                s.set("name", &name);
            }
        }
        if !signals.children.iter().any(|s| s.s("name") == name) {
            signals.children.push(Node::new("signal").with("name", &name));
        }
        nets::merge_named(&mut signals.children);
        let s = signals.children.iter_mut().find(|s| s.s("name") == name).ok_or("No signal")?;
        for h in hits {
            if !s.children.iter().any(|c| c.tag == "contactref" && c.s("element") == h.0 && c.s("pad") == h.1) {
                s.children.insert(0, Node::new("contactref").with("element", h.0).with("pad", h.1));
            }
        }
        Ok(name)
    })
}
