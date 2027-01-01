//! The editing operations. Each takes the project and changes its documents.

use crate::board::{self, flip_layer};
use crate::drag::Mode;
use crate::{libedit, tools};
use crate::geom::*;
use crate::model::*;
use crate::nets;
use crate::xml::{num, Node};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Sch,
    Brd,
    Lib,
}

#[derive(Default)]
pub struct Project {
    pub sch: Option<Doc>,
    pub brd: Option<Doc>,
    pub undo: Vec<(Option<Doc>, Option<Doc>)>,
    pub redo: Vec<(Option<Doc>, Option<Doc>)>,
    pub dirty: bool,
    /// Changes made so far, so several can be folded into one undo step.
    pub changes: u64,
    /// The library open in the library editor, and what is being drawn in it.
    pub lib: Option<Doc>,
    pub target: (String, String),
    pub lib_undo: Vec<Option<Doc>>,
    pub lib_redo: Vec<Option<Doc>>,
    pub lib_dirty: bool,
    /// The copper the board's polygons showed when last calculated.
    pub filled: std::collections::HashMap<u64, crate::pour::Filled>,
}

impl Project {
    pub fn doc(&self, v: View) -> Result<&Doc, String> {
        match v {
            View::Sch => self.sch.as_ref().ok_or_else(|| "No schematic is open".into()),
            View::Brd => self.brd.as_ref().ok_or_else(|| "No board is open".into()),
            View::Lib => self.lib.as_ref().ok_or_else(|| "No library is open".into()),
        }
    }
    pub fn doc_mut(&mut self, v: View) -> Result<&mut Doc, String> {
        match v {
            View::Sch => self.sch.as_mut().ok_or_else(|| "No schematic is open".into()),
            View::Brd => self.brd.as_mut().ok_or_else(|| "No board is open".into()),
            View::Lib => self.lib.as_mut().ok_or_else(|| "No library is open".into()),
        }
    }

    /// Runs one change as an undoable step, keeping the board in step with the
    /// schematic. A change that fails leaves everything as it was.
    pub fn change<T>(&mut self, f: impl FnOnce(&mut Project) -> Result<T, String>) -> Result<T, String> {
        self.changed(true, f)
    }

    /// Like `change`, for one that writes both files itself, so nothing is to be
    /// carried from the schematic to the board.
    pub fn change_both<T>(&mut self, f: impl FnOnce(&mut Project) -> Result<T, String>) -> Result<T, String> {
        self.changed(false, f)
    }

    fn changed<T>(&mut self, carry: bool, f: impl FnOnce(&mut Project) -> Result<T, String>) -> Result<T, String> {
        let snap = (self.sch.clone(), self.brd.clone());
        let before = snap.0.as_ref().filter(|_| carry).map(|d| netlist(d.body()));
        match f(self) {
            Ok(v) => {
                if let (Some(sch), Some(brd), Some(before)) = (&self.sch, &mut self.brd, &before) {
                    let after = netlist(sch.body());
                    if after.parts != before.parts || after.pads != before.pads {
                        nets::annotate(brd.body_mut(), sch.body(), before, &after);
                    }
                }
                if let Some(brd) = &mut self.brd {
                    // As in the original, polygons are not poured again here.
                    let pours = crate::pour::current(brd.body(), &self.filled);
                    crate::rats::ratsnest_using(brd.body_mut(), &pours);
                }
                self.undo.push(snap);
                if self.undo.len() > 100 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.dirty = true;
                self.changes += 1;
                Ok(v)
            }
            Err(e) => {
                (self.sch, self.brd) = snap;
                Err(e)
            }
        }
    }

    pub fn step(&mut self, view: View, forward: bool) -> bool {
        if view == View::Lib {
            let (from, to) = if forward { (&mut self.lib_redo, &mut self.lib_undo) } else { (&mut self.lib_undo, &mut self.lib_redo) };
            let Some(lib) = from.pop() else { return false };
            to.push(std::mem::replace(&mut self.lib, lib));
            self.lib_dirty = true;
            return true;
        }
        let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let Some((sch, brd)) = from.pop() else { return false };
        to.push((std::mem::replace(&mut self.sch, sch), std::mem::replace(&mut self.brd, brd)));
        self.dirty = true;
        true
    }
}

fn sheet_mut(sch: &mut Node, i: usize) -> Result<&mut Node, String> {
    sch.child_mut("sheets").and_then(|s| s.children.get_mut(i)).ok_or_else(|| "No such sheet".into())
}

fn is_placed(tag: &str) -> bool {
    matches!(
        tag,
        "instance" | "element" | "text" | "label" | "attribute" | "junction" | "via" | "hole" | "circle" | "moduleinst" | "pin" | "pad" | "smd"
    )
}

/// The geometric change behind move, rotate and mirror.
#[derive(Clone, Copy)]
pub enum Xf {
    Move(f64, f64),
    Rotate(Pt),
    Mirror(Pt),
}

impl Xf {
    fn pt(&self, p: Pt) -> Pt {
        match *self {
            Xf::Move(dx, dy) => (p.0 + dx, p.1 + dy),
            Xf::Rotate(c) => add(c, rotate(sub(p, c), 90.0)),
            Xf::Mirror(c) => (2.0 * c.0 - p.0, p.1),
        }
    }
    fn rot(&self, s: &str) -> String {
        let mut r = Rot::parse(s);
        match self {
            Xf::Move(..) => {}
            Xf::Rotate(_) => r.angle += if r.mirror { -90.0 } else { 90.0 },
            Xf::Mirror(_) => r.mirror = !r.mirror,
        }
        r.text()
    }
}

fn set_pt(n: &mut Node, kx: &str, ky: &str, xf: &Xf) {
    if n.get(kx).is_some() {
        let p = xf.pt((n.f(kx), n.f(ky)));
        n.setf(kx, p.0);
        n.setf(ky, p.1);
    }
}

/// Transforms a whole object, including anything it owns.
pub fn transform(n: &mut Node, xf: &Xf, on_board: bool) {
    let tag = n.tag.clone();
    if is_placed(&tag) {
        set_pt(n, "x", "y", xf);
        if matches!(tag.as_str(), "instance" | "element" | "text" | "label" | "attribute" | "pin" | "pad" | "smd") && !matches!(xf, Xf::Move(..)) {
            let r = xf.rot(n.s("rot"));
            n.set("rot", r);
        }
    }
    match tag.as_str() {
        "wire" | "dimension" | "frame" => {
            set_pt(n, "x1", "y1", xf);
            set_pt(n, "x2", "y2", xf);
            set_pt(n, "x3", "y3", xf);
        }
        "rectangle" => {
            if matches!(xf, Xf::Rotate(_)) && n.get("rot").is_some() {
                n.attrs.retain(|a| a.0 != "rot");
            }
            set_pt(n, "x1", "y1", xf);
            set_pt(n, "x2", "y2", xf);
            let (x1, y1, x2, y2) = (n.f("x1"), n.f("y1"), n.f("x2"), n.f("y2"));
            n.setf("x1", x1.min(x2));
            n.setf("x2", x1.max(x2));
            n.setf("y1", y1.min(y2));
            n.setf("y2", y1.max(y2));
        }
        "polygon" => {
            for v in &mut n.children {
                set_pt(v, "x", "y", xf);
                if matches!(xf, Xf::Mirror(_)) && v.get("curve").is_some() {
                    let c = -v.f("curve");
                    v.setf("curve", c);
                }
            }
        }
        _ => {}
    }
    if n.tag == "frame" {
        let (x1, y1, x2, y2) = (n.f("x1"), n.f("y1"), n.f("x2"), n.f("y2"));
        n.setf("x1", x1.min(x2));
        n.setf("x2", x1.max(x2));
        n.setf("y1", y1.min(y2));
        n.setf("y2", y1.max(y2));
    }
    if matches!(xf, Xf::Mirror(_)) {
        if n.get("curve").is_some() && tag == "wire" {
            let c = -n.f("curve");
            n.setf("curve", c);
        }
        if on_board && n.get("layer").is_some() {
            let l = flip_layer(n.i("layer") as u16);
            n.set("layer", l);
        }
    }
    for c in n.children.iter_mut().filter(|c| c.tag == "attribute") {
        transform(c, xf, on_board);
    }
}

/// The containers that hold directly editable objects.
fn walk(n: &mut Node, f: &mut dyn FnMut(&mut Node)) {
    f(n);
    for c in &mut n.children {
        walk(c, f);
    }
}

fn center_of(body: &Node, ids: &[u64]) -> Pt {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut take = |x: f64, y: f64| b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
    for n in ids.iter().filter_map(|i| body.find(*i)) {
        for (kx, ky) in [("x", "y"), ("x1", "y1"), ("x2", "y2")] {
            if n.get(kx).is_some() {
                take(n.f(kx), n.f(ky));
            }
        }
        for v in n.children.iter().filter(|c| c.tag == "vertex") {
            take(v.f("x"), v.f("y"));
        }
    }
    if ids.len() == 1 {
        if let Some(n) = body.find(ids[0]) {
            if n.get("x").is_some() {
                return (n.f("x"), n.f("y"));
            }
        }
    }
    if b.0 > b.2 {
        return (0.0, 0.0);
    }
    let g = 1.27;
    (((b.0 + b.2) / 2.0 / g).round() * g, ((b.1 + b.3) / 2.0 / g).round() * g)
}

/// Changes each chosen object once. A part takes its name and value lettering
/// with it, so lettering chosen along with its part is not changed again.
fn transform_chosen(n: &mut Node, set: &HashSet<u64>, xf: &Xf, on_board: bool) {
    if set.contains(&n.id) {
        transform(n, xf, on_board);
        return;
    }
    for c in &mut n.children {
        transform_chosen(c, set, xf, on_board);
    }
}

/// Moves, rotates or mirrors objects. Wires attached to their pins, pads or
/// ends follow: moves keep the wires' angles, turns stretch them.
pub fn apply(p: &mut Project, view: View, sheet: usize, ids: &[u64], kind: &str, dx: f64, dy: f64) -> Result<(), String> {
    if view == View::Lib {
        return libedit::apply(p, ids, kind, dx, dy);
    }
    let follow = if kind == "move" { Mode::Keep } else { Mode::Free };
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        shift(body, view, sheet, ids, kind, (dx, dy), follow)?;
        if view == View::Sch {
            nets::rebuild(body, sheet);
        }
        Ok(())
    })
}

/// The change behind `apply`, made to a drawing as it stands.
pub fn shift(body: &mut Node, view: View, sheet: usize, ids: &[u64], kind: &str, by: Pt, mode: Mode) -> Result<(), String> {
    if let Some(n) = ids.iter().filter_map(|i| body.find(*i)).find(|n| n.s("locked") == "yes") {
        return Err(format!("{} is locked. Unlock it first.", n.s("name")));
    }
    let xf = match kind {
        "move" => Xf::Move(by.0, by.1),
        "rotate" => Xf::Rotate(center_of(body, ids)),
        "mirror" => Xf::Mirror(center_of(body, ids)),
        _ => return Err("Unknown change".into()),
    };
    let set: HashSet<u64> = ids.iter().copied().collect();
    // Connection points that are about to move.
    let mut anchors: HashSet<(i64, i64)> = HashSet::new();
    if view == View::Sch {
        if let Some(sh) = body.list("sheets").get(sheet) {
            for pin in sheet_pins(body, sh) {
                if set.contains(&pin.instance) {
                    anchors.insert(key(pin.at));
                }
            }
            anchors.extend(sheet_ports(body, sh).iter().filter(|q| set.contains(&q.0)).map(|q| key(q.3)));
        }
    } else {
        let rules = Rules::of(Some(body));
        for c in board::copper(body, &rules) {
            if set.contains(&c.owner) || (c.kind == board::Kind::Via && set.contains(&c.obj)) {
                anchors.extend(c.anchors.iter().map(|a| key(*a)));
            }
        }
    }
    for id in ids {
        if let Some(n) = body.find(*id) {
            if n.tag == "wire" && matches!(n.i("layer"), 1..=16 | 91 | 92) {
                let (a, b) = ends(n);
                anchors.insert(key(a));
                anchors.insert(key(b));
            }
        }
    }
    if mode == Mode::Off {
        anchors.clear();
    }
    let on_board = view == View::Brd;
    transform_chosen(body, &set, &xf, on_board);
    // The neighbours follow. Points a new corner of a net must keep off:
    let mut taken: HashSet<(i64, i64)> = HashSet::new();
    if view == View::Sch {
        if let Some(sh) = body.list("sheets").get(sheet) {
            taken.extend(sheet_pins(body, sh).iter().map(|p| key(p.at)));
            taken.extend(sheet_ports(body, sh).iter().map(|q| key(q.3)));
            for tag in ["nets", "busses"] {
                for c in sh.list(tag).iter().flat_map(|n| &n.children).flat_map(|s| &s.children).filter(|c| c.tag == "wire") {
                    let (a, b) = ends(c);
                    taken.extend([key(a), key(b)]);
                }
            }
        }
    }
    // What holds a wire end still: pads and vias, or pins and ports.
    let fixed: HashSet<(i64, i64)> = if on_board {
        board::copper(body, &Rules::of(Some(body))).iter().filter(|c| c.kind != board::Kind::Wire).flat_map(|c| c.anchors.iter().map(|a| key(*a))).collect()
    } else {
        let sh = body.list("sheets").get(sheet);
        sh.map(|sh| sheet_pins(body, sh).iter().map(|p| key(p.at)).chain(sheet_ports(body, sh).iter().map(|q| key(q.3))).collect()).unwrap_or_default()
    };
    let lay = |from: Pt, to: Pt, hint: Pt| if on_board { crate::drag::connect(from, to, hint, false) } else { crate::drag::step_to(from, to, hint, &taken) };
    let stretch = |list: &mut Vec<Node>| {
        // Wires with one end moving: where they stay and where they went from.
        let mut relay: Vec<(u64, Pt, Pt)> = vec![];
        for w in list.iter_mut().filter(|w| !set.contains(&w.id)) {
            if w.tag == "wire" && w.i("layer") != 19 {
                let (a, b) = ends(w);
                let (at_a, at_b) = (anchors.contains(&key(a)), anchors.contains(&key(b)));
                if mode == Mode::Keep && at_a != at_b && w.f("curve") == 0.0 && w.i("layer") != 92 {
                    let (stays, moves) = if at_a { (b, a) } else { (a, b) };
                    relay.push((w.id, stays, moves));
                } else {
                    if at_a {
                        set_pt(w, "x1", "y1", &xf);
                    }
                    if at_b {
                        set_pt(w, "x2", "y2", &xf);
                    }
                }
            } else if w.tag == "junction" && anchors.contains(&key((w.f("x"), w.f("y")))) {
                set_pt(w, "x", "y", &xf);
            }
        }
        // They run there again at the same angles.
        for (id, stays, moves) in relay {
            let Some(w) = list.iter().find(|w| w.id == id).cloned() else { continue };
            let goes = xf.pt(moves);
            let mut path = lay(stays, goes, sub(moves, stays));
            // Where the piece before can simply grow or shrink, it does, so
            // that bends do not pile up with every move.
            if !fixed.contains(&key(stays)) {
                let near: Vec<&Node> = list
                    .iter()
                    .filter(|n| n.tag == "wire" && n.id != id && n.i("layer") == w.i("layer") && !set.contains(&n.id))
                    .filter(|n| same(ends(n).0, stays) || same(ends(n).1, stays))
                    .collect();
                if let [before] = near.as_slice() {
                    let far = if same(ends(before).0, stays) { ends(before).1 } else { ends(before).0 };
                    if before.f("curve") == 0.0 && before.f("width") == w.f("width") && !anchors.contains(&key(far)) {
                        let longer = lay(far, goes, sub(stays, far));
                        let (u, v) = (sub(longer[1], far), sub(stays, far));
                        if (u.0 * v.1 - u.1 * v.0).abs() < 1e-6 && u.0 * v.0 + u.1 * v.1 > 0.0 {
                            let before = before.id;
                            list.retain(|n| n.id != before);
                            path = longer;
                        }
                    }
                }
            }
            let mut pieces = path.windows(2);
            if let (Some(first), Some(mine)) = (pieces.next(), list.iter_mut().find(|n| n.id == id)) {
                mine.setf("x1", first[0].0);
                mine.setf("y1", first[0].1);
                mine.setf("x2", first[1].0);
                mine.setf("y2", first[1].1);
            }
            for run in pieces {
                let mut more = wire(run[0], run[1], w.f("width"), w.i("layer") as u16);
                for k in ["cap", "style"] {
                    if let Some(v) = w.get(k) {
                        more.set(k, v.to_string());
                    }
                }
                list.push(more);
            }
        }
    };
    if on_board {
        if let Some(ss) = body.child_mut("signals") {
            for s in &mut ss.children {
                stretch(&mut s.children);
            }
        }
    } else if let Some(sh) = body.child_mut("sheets").and_then(|s| s.children.get_mut(sheet)) {
        for tag in ["nets", "busses"] {
            if let Some(ns) = sh.child_mut(tag) {
                for seg in ns.children.iter_mut().flat_map(|n| &mut n.children) {
                    stretch(&mut seg.children);
                }
            }
        }
    }
    Ok(())
}

fn prune_empty(list: &mut Vec<Node>) {
    for n in list.iter_mut() {
        n.children.retain(|s| s.tag != "segment" || s.children.iter().any(|c| matches!(c.tag.as_str(), "wire" | "pinref" | "portref")));
    }
    list.retain(|n| !n.children.is_empty());
}

pub fn delete(p: &mut Project, view: View, sheet: usize, ids: &[u64]) -> Result<(), String> {
    if view == View::Lib {
        return libedit::delete(p, ids);
    }
    p.change(|p| {
        let has_sch = p.sch.is_some();
        let sch_parts: HashSet<String> = p
            .sch
            .as_ref()
            .map(|s| netlist(s.body()).parts.values().map(|v| v.0.clone()).collect())
            .unwrap_or_default();
        let doc = p.doc_mut(view)?;
        let body = doc.body_mut();
        for &id in ids {
            let Some(n) = body.find(id).cloned() else { continue };
            match (view, n.tag.as_str()) {
                (View::Brd, "element") => {
                    if has_sch && sch_parts.contains(n.s("name")) {
                        return Err(format!("{} comes from the schematic. Delete it there.", n.s("name")));
                    }
                    let name = n.s("name").to_string();
                    body.remove(id);
                    if let Some(ss) = body.child_mut("signals") {
                        for s in &mut ss.children {
                            s.children.retain(|c| !(c.tag == "contactref" && c.s("element") == name));
                        }
                    }
                }
                (View::Sch, "instance") => {
                    let part = n.s("part").to_string();
                    let gate = n.s("gate").to_string();
                    body.remove(id);
                    let left = body
                        .list("sheets")
                        .iter()
                        .flat_map(|s| s.list("instances"))
                        .any(|i| i.s("part") == part);
                    if !left {
                        if let Some(ps) = body.child_mut("parts") {
                            ps.children.retain(|x| x.s("name") != part);
                        }
                    }
                    if let Some(sheets) = body.child_mut("sheets") {
                        for sh in &mut sheets.children {
                            if let Some(ns) = sh.child_mut("nets") {
                                for seg in ns.children.iter_mut().flat_map(|n| &mut n.children) {
                                    seg.children.retain(|c| {
                                        !(c.tag == "pinref" && c.s("part") == part && (c.s("gate") == gate || !left))
                                    });
                                }
                                prune_empty(&mut ns.children);
                            }
                        }
                    }
                }
                _ => {
                    body.remove(id);
                }
            }
        }
        if view == View::Sch {
            nets::rebuild(body, sheet);
            if let Some(bs) = sheet_mut(body, sheet)?.child_mut("busses") {
                prune_empty(&mut bs.children);
            }
        }
        Ok(())
    })
}

/// Copies objects next to the originals and returns the new ids.
pub fn duplicate(p: &mut Project, view: View, sheet: usize, ids: &[u64], dx: f64, dy: f64) -> Result<Vec<u64>, String> {
    if view == View::Lib {
        return libedit::duplicate(p, ids, dx, dy);
    }
    p.change(|p| {
        let has_sch = p.sch.is_some();
        let doc = p.doc_mut(view)?;
        let body = doc.body_mut();
        let mut made = vec![];
        let xf = Xf::Move(dx, dy);
        for &id in ids {
            let Some(mut n) = body.find(id).cloned() else { continue };
            n.renew_ids();
            match n.tag.as_str() {
                // Lettering is copied with its part, not on its own.
                "attribute" => {}
                "instance" => {
                    let Some(mut part) = body.named("parts", n.s("part")).cloned() else { continue };
                    let prefix: String = part.s("name").trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
                    let name = next_name(&prefix, body.list("parts").iter().map(|x| x.s("name")));
                    part.renew_ids();
                    part.set("name", &name);
                    n.set("part", &name);
                    transform(&mut n, &xf, false);
                    made.push(n.id);
                    body.ensure("parts").children.push(part);
                    sheet_mut(body, sheet)?.ensure("instances").children.push(n);
                }
                "element" => {
                    if has_sch {
                        return Err("Copy parts in the schematic; the board follows.".into());
                    }
                    let prefix: String = n.s("name").trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
                    let name = next_name(&prefix, body.list("elements").iter().map(|x| x.s("name")));
                    n.set("name", name);
                    transform(&mut n, &xf, true);
                    made.push(n.id);
                    body.ensure("elements").children.push(n);
                }
                _ => {
                    // Drawing objects go beside the original.
                    let parent = body.parent_of(id).map(|p| p.id);
                    transform(&mut n, &xf, view == View::Brd);
                    made.push(n.id);
                    if let Some(parent) = parent.and_then(|pid| body.find_mut(pid)) {
                        parent.children.push(n);
                    }
                }
            }
        }
        if view == View::Sch {
            nets::rebuild(body, sheet);
        }
        Ok(made)
    })
}

/// Copies one device with its symbols and packages into a schematic.
pub fn import_device(sch: &mut Node, lib: &Node, lib_name: &str, deviceset: &str) -> Result<String, String> {
    let ds = lib.named("devicesets", deviceset).ok_or("That part is not in the library")?.clone();
    let libs = sch.ensure("libraries");
    // A library of the same name may already hold a different part with this name.
    let mut name = lib_name.to_string();
    let mut n = 1;
    let index = loop {
        match libs.children.iter().position(|l| l.s("name") == name && l.get("urn").is_none()) {
            None => {
                let mut l = Node::new("library").with("name", &name);
                for t in ["packages", "symbols", "devicesets"] {
                    l.ensure(t);
                }
                libs.children.push(l);
                break libs.children.len() - 1;
            }
            Some(i) => {
                let same = |tag: &str, item: &Node| {
                    libs.children[i].named(tag, item.s("name")).map(|x| same_tree(x, item)).unwrap_or(true)
                };
                let clash = !same("devicesets", &ds)
                    || ds.list("gates").iter().any(|g| lib.named("symbols", g.s("symbol")).is_some_and(|s| !same("symbols", s)))
                    || ds
                        .list("devices")
                        .iter()
                        .any(|d| lib.named("packages", d.s("package")).is_some_and(|s| !same("packages", s)));
                if !clash {
                    break i;
                }
                n += 1;
                name = format!("{lib_name}_{n}");
            }
        }
    };
    let target = &mut libs.children[index];
    let mut put = |tag: &str, item: &Node| {
        let list = target.ensure(tag);
        if !list.children.iter().any(|c| c.s("name") == item.s("name")) {
            list.children.push(item.clone());
        }
    };
    for g in ds.list("gates") {
        if let Some(s) = lib.named("symbols", g.s("symbol")) {
            put("symbols", s);
        }
    }
    for d in ds.list("devices") {
        if let Some(s) = lib.named("packages", d.s("package")) {
            put("packages", s);
        }
    }
    put("devicesets", &ds);
    Ok(name)
}

pub fn same_tree(a: &Node, b: &Node) -> bool {
    a.tag == b.tag
        && a.attrs == b.attrs
        && a.children.len() == b.children.len()
        && a.children.iter().zip(&b.children).all(|(x, y)| same_tree(x, y))
}

#[allow(clippy::too_many_arguments)]
pub fn add_part(p: &mut Project, sheet: usize, lib: &Node, lib_name: &str, deviceset: &str, device: &str, at: Pt, rot: &str) -> Result<u64, String> {
    p.change(|p| {
        let doc = p.doc_mut(View::Sch)?;
        let body = doc.body_mut();
        let libname = import_device(body, lib, lib_name, deviceset)?;
        let ds = lib.named("devicesets", deviceset).ok_or("Missing part")?;
        let dev = ds.list("devices").iter().find(|d| d.s("name") == device).or_else(|| ds.list("devices").first());
        let device = dev.map(|d| d.s("name").to_string()).unwrap_or_default();
        let gates = ds.list("gates");
        let placed: HashSet<(String, String)> = body
            .list("sheets")
            .iter()
            .flat_map(|s| s.list("instances"))
            .map(|i| (i.s("part").to_string(), i.s("gate").to_string()))
            .collect();
        // Fill the free gates of a part that is already there first.
        let open = body
            .list("parts")
            .iter()
            .filter(|x| x.s("library") == libname && x.s("deviceset") == deviceset && x.s("device") == device)
            .find_map(|x| {
                gates
                    .iter()
                    .filter(|g| g.s("addlevel") != "request")
                    .find(|g| !placed.contains(&(x.s("name").to_string(), g.s("name").to_string())))
                    .map(|g| (x.s("name").to_string(), g.s("name").to_string()))
            });
        let (part_name, gate_names) = match open {
            Some((n, g)) => (n, vec![g]),
            None => {
                let supply = gates.iter().all(|g| {
                    lib.named("symbols", g.s("symbol"))
                        .map(|s| s.children.iter().filter(|c| c.tag == "pin").all(|c| c.s("direction") == "sup"))
                        .unwrap_or(false)
                        && lib.named("symbols", g.s("symbol")).is_some_and(|s| s.children.iter().any(|c| c.tag == "pin"))
                });
                let prefix = match ds.s("prefix") {
                    "" if supply => "SUPPLY",
                    "" => "U$",
                    x => x,
                };
                let name = next_name(prefix, body.list("parts").iter().map(|x| x.s("name")));
                let part = Node::new("part")
                    .with("name", &name)
                    .with("library", &libname)
                    .with("deviceset", deviceset)
                    .with("device", &device);
                body.ensure("parts").children.push(part);
                let mut first: Vec<String> = gates
                    .iter()
                    .filter(|g| matches!(g.s("addlevel"), "must" | "always"))
                    .map(|g| g.s("name").to_string())
                    .collect();
                if let Some(g) = gates.iter().find(|g| matches!(g.s("addlevel"), "next" | "" | "can")) {
                    first.push(g.s("name").to_string());
                }
                if first.is_empty() {
                    first.extend(gates.first().map(|g| g.s("name").to_string()));
                }
                (name, first)
            }
        };
        let mut id = 0;
        let base = gate_names
            .first()
            .and_then(|g| ds.named("gates", g))
            .map(|g| (g.f("x"), g.f("y")))
            .unwrap_or_default();
        for g in &gate_names {
            let off = ds.named("gates", g).map(|g| sub((g.f("x"), g.f("y")), base)).unwrap_or_default();
            let off = Rot::parse(rot).apply(off);
            let mut inst = Node::new("instance")
                .with("part", &part_name)
                .with("gate", g)
                .withf("x", at.0 + off.0)
                .withf("y", at.1 + off.1);
            if rot != "R0" && !rot.is_empty() {
                inst.set("rot", rot);
            }
            id = inst.id;
            sheet_mut(body, sheet)?.ensure("instances").children.push(inst);
        }
        nets::rebuild(body, sheet);
        Ok(id)
    })
}

/// Places a package straight onto a board that has no schematic.
pub fn add_element(p: &mut Project, lib: &Node, lib_name: &str, deviceset: &str, device: &str, at: Pt, rot: &str) -> Result<u64, String> {
    if p.sch.is_some() {
        return Err("This board has a schematic. Add the part there and it appears on the board.".into());
    }
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let ds = lib.named("devicesets", deviceset).ok_or("Missing part")?;
        let dev = ds
            .list("devices")
            .iter()
            .find(|d| d.s("name") == device)
            .filter(|d| !d.s("package").is_empty())
            .ok_or("This part has no footprint to place")?;
        let package = dev.s("package");
        nets::import_package(body, lib, lib_name, "", package);
        let prefix = if ds.s("prefix").is_empty() { "U$" } else { ds.s("prefix") };
        let name = next_name(prefix, body.list("elements").iter().map(|x| x.s("name")));
        let value = if ds.s("uservalue") == "yes" { String::new() } else { format!("{deviceset}{device}") };
        let mut e = Node::new("element")
            .with("name", name)
            .with("library", lib_name)
            .with("package", package)
            .with("value", value)
            .withf("x", at.0)
            .withf("y", at.1);
        if rot != "R0" && !rot.is_empty() {
            e.set("rot", rot);
        }
        let id = e.id;
        body.ensure("elements").children.push(e);
        Ok(id)
    })
}

/// Adds junctions where wires of a sheet meet in a T or a star.
fn add_junctions(sheet: &mut Node, new_ends: &[Pt]) {
    let Some(nets_node) = sheet.child_mut("nets") else { return };
    let all: Vec<(Pt, Pt)> = nets_node
        .children
        .iter()
        .flat_map(|n| &n.children)
        .flat_map(|s| &s.children)
        .filter(|c| c.tag == "wire")
        .map(ends)
        .collect();
    let have: HashSet<(i64, i64)> = nets_node
        .children
        .iter()
        .flat_map(|n| &n.children)
        .flat_map(|s| &s.children)
        .filter(|c| c.tag == "junction")
        .map(|c| key((c.f("x"), c.f("y"))))
        .collect();
    let mut done = have;
    for &p in new_ends {
        let ends_here = all.iter().filter(|(a, b)| same(*a, p) || same(*b, p)).count();
        let through = all.iter().filter(|(a, b)| !same(*a, p) && !same(*b, p) && seg_point(*a, *b, p) < 0.001).count();
        if ((through > 0 && ends_here > 0) || ends_here >= 3) && done.insert(key(p)) {
            // Put it in a segment that owns a wire ending here, so it survives the rebuild.
            let seg = nets_node
                .children
                .iter_mut()
                .flat_map(|n| &mut n.children)
                .find(|s| s.children.iter().any(|c| c.tag == "wire" && (same(ends(c).0, p) || same(ends(c).1, p))));
            if let Some(s) = seg {
                s.children.push(Node::new("junction").withf("x", p.0).withf("y", p.1));
            }
        }
    }
}

/// Draws a chain of wires. `kind` is "net", "bus" or "draw".
pub fn add_wires(p: &mut Project, view: View, sheet: usize, kind: &str, pts: &[Pt], width: f64, layer: u16) -> Result<(), String> {
    let pts: Vec<Pt> = pts.iter().copied().fold(vec![], |mut v, q| {
        if v.last().is_none_or(|l| !same(*l, q)) {
            v.push(q);
        }
        v
    });
    if pts.len() < 2 {
        return Ok(());
    }
    if view == View::Lib {
        return libedit::wires(p, &pts, width, layer);
    }
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        let wires: Vec<Node> = pts.windows(2).map(|s| wire(s[0], s[1], width, layer)).collect();
        match (view, kind) {
            (View::Sch, "net") => {
                let sh = sheet_mut(body, sheet)?;
                let ns = sh.ensure("nets");
                let mut net = Node::new("net").with("name", "").with("class", "0");
                let mut seg = Node::new("segment");
                seg.children = wires;
                net.children.push(seg);
                ns.children.push(net);
                add_junctions(sh, &pts);
                // An existing wire end landing on the new wire also joins it.
                nets::rebuild(body, sheet);
            }
            (View::Sch, "bus") => {
                let name = next_name("B$", body.list("sheets").iter().flat_map(|s| s.list("busses")).map(|b| b.s("name")));
                let mut bus = Node::new("bus").with("name", name);
                let mut seg = Node::new("segment");
                seg.children = wires;
                bus.children.push(seg);
                sheet_mut(body, sheet)?.ensure("busses").children.push(bus);
            }
            (View::Sch, _) => sheet_mut(body, sheet)?.ensure("plain").children.extend(wires),
            _ => body.ensure("plain").children.extend(wires),
        }
        Ok(())
    })
}

/// Draws copper for a signal: straight pieces, with a via where the layer
/// changes between two of them.
pub fn route(p: &mut Project, signal: &str, segs: &[(Pt, Pt, u16)], vias: &[Pt], width: f64, drill: f64, tidy: bool) -> Result<(), String> {
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let s = body
            .child_mut("signals")
            .and_then(|s| s.children.iter_mut().find(|s| s.s("name") == signal))
            .ok_or("No such signal")?;
        let mut runs: Vec<(Pt, Pt, u16)> = vec![];
        for &(a, b, l) in segs {
            if same(a, b) {
                continue;
            }
            if let Some(last) = runs.last_mut() {
                let (u, v) = (sub(last.1, last.0), sub(b, a));
                let joint = same(last.1, a) && !vias.iter().any(|q| same(*q, a));
                if joint && last.2 == l && (u.0 * v.1 - u.1 * v.0).abs() < 1e-6 && u.0 * v.0 + u.1 * v.1 > 0.0 {
                    last.1 = b;
                    continue;
                }
            }
            runs.push((a, b, l));
        }
        let mut made = HashSet::new();
        for &(a, b, l) in &runs {
            let w = wire(a, b, width, l);
            made.insert(w.id);
            s.children.push(w);
        }
        for v in vias {
            if !s.children.iter().any(|c| c.tag == "via" && same((c.f("x"), c.f("y")), *v)) {
                s.children.push(Node::new("via").withf("x", v.0).withf("y", v.1).with("extent", "1-16").withf("drill", drill));
            }
        }
        if let (true, Some(first), Some(last)) = (tidy, runs.first(), runs.last()) {
            crate::drag::remove_loop(body, signal, (first.0, first.2), (last.1, last.2), &made);
        }
        crate::drag::join_signal(body, signal, &made);
        Ok(())
    })
}

/// Removes routed copper: the given traces and vias, or everything when empty.
pub fn ripup(p: &mut Project, ids: &[u64]) -> Result<usize, String> {
    let set: HashSet<u64> = ids.iter().copied().collect();
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let mut n = 0;
        if let Some(ss) = body.child_mut("signals") {
            for s in &mut ss.children {
                let before = s.children.len();
                s.children.retain(|c| {
                    let routed = c.tag == "via" || (c.tag == "wire" && c.i("layer") <= 16);
                    !(routed && (set.is_empty() || set.contains(&c.id)))
                });
                n += before - s.children.len();
            }
        }
        Ok(n)
    })
}

/// Whether a signal's name belongs to the schematic: it has traces laid, and a
/// net there goes by the name. Other signals can be renamed on the board.
pub fn name_from_schematic(sch: Option<&Node>, signal: &Node) -> bool {
    let name = signal.s("name");
    signal.children.iter().any(|c| c.tag == "wire" && (1..=16).contains(&c.i("layer")))
        && sch.is_some_and(|s| {
            s.list("sheets").iter().flat_map(|x| x.list("nets")).any(|n| n.s("name") == name)
                || netlist(s).pads.values().any(|n| n == name)
        })
}

/// Gives one segment of a net another name, leaving the rest of the net as it
/// is. A net already called that gets the segment.
fn rename_segment(sch: &mut Node, sheet: usize, id: u64, name: &str) -> Result<(), String> {
    let class = sch
        .list("sheets")
        .iter()
        .flat_map(|s| s.list("nets"))
        .find(|n| n.s("name") == name)
        .and_then(|n| n.get("class"))
        .map(str::to_string);
    let nets = sheet_mut(sch, sheet)?.child_mut("nets").ok_or("Pick a net wire")?;
    let (net, segment) = nets
        .children
        .iter()
        .enumerate()
        .find_map(|(n, net)| net.children.iter().position(|s| s.children.iter().any(|c| c.id == id)).map(|s| (n, s)))
        .ok_or("Pick a net wire")?;
    if nets.children[net].s("name") == name {
        return Ok(());
    }
    let class = class.unwrap_or_else(|| nets.children[net].get("class").unwrap_or("0").to_string());
    let segment = nets.children[net].children.remove(segment);
    match nets.children.iter_mut().find(|n| n.s("name") == name) {
        Some(n) => n.children.push(segment),
        None => {
            let mut n = Node::new("net").with("name", name).with("class", class);
            n.children.push(segment);
            nets.children.push(n);
        }
    }
    nets.children.retain(|n| !n.children.is_empty());
    Ok(())
}

pub fn set_property(p: &mut Project, view: View, sheet: usize, id: u64, k: &str, v: &str) -> Result<(), String> {
    if view == View::Lib {
        return libedit::set(p, id, k, v);
    }
    if k == "polysignal" {
        return crate::drag::set_signal(p, id, v);
    }
    if k == "rot" && turn_part(p, view, sheet, id, v)? {
        return Ok(());
    }
    if k == "fitted" {
        let part = p.doc(view)?.body().find(id).map(|n| n.s("part").to_string()).ok_or("That object is gone")?;
        return crate::extra::set_fitted(p, &part, v != "no");
    }
    p.change(|p| {
        let Project { sch, brd, .. } = p;
        if let (View::Brd, "netname", Some(board)) = (view, k, brd.as_ref()) {
            let held = board.body().list("signals").iter().find(|s| s.find(id).is_some()).filter(|s| {
                s.s("name") != v.trim() && name_from_schematic(sch.as_ref().map(|d| d.body()), s)
            });
            if let Some(s) = held {
                return Err(format!("{} is routed, so it is renamed in the schematic", s.s("name")));
            }
        }
        let doc = match view {
            View::Brd => brd.as_mut(),
            _ => sch.as_mut(),
        }
        .ok_or("Nothing is open")?;
        let body = doc.body_mut();
        let node = body.find(id).ok_or("That object is gone")?.clone();
        let v = v.trim();
        let number = || v.parse::<f64>().map_err(|_| format!("\"{v}\" is not a number"));
        match (node.tag.as_str(), k) {
            ("instance", "name" | "value" | "device" | "technology") => {
                let old = node.s("part").to_string();
                if k == "name" {
                    if v.is_empty() || (v != old && body.named("parts", v).is_some()) {
                        return Err(format!("The name \"{v}\" is empty or already used"));
                    }
                    rename_part(body, &old, v);
                } else if let Some(part) = body.child_mut("parts").and_then(|x| x.children.iter_mut().find(|x| x.s("name") == old)) {
                    part.set(k, v);
                }
            }
            ("element", "name") => {
                let old = node.s("name").to_string();
                if v.is_empty() || (v != old && body.named("elements", v).is_some()) {
                    return Err(format!("The name \"{v}\" is empty or already used"));
                }
                // Through the schematic when the part comes from there.
                if let Some(s) = sch.as_mut().filter(|s| s.body().named("parts", &old).is_some()) {
                    if s.body().named("parts", v).is_some() {
                        return Err(format!("The name \"{v}\" is already used in the schematic"));
                    }
                    rename_part(s.body_mut(), &old, v);
                } else if let Some(b) = brd.as_mut() {
                    let body = b.body_mut();
                    if let Some(e) = body.find_mut(id) {
                        e.set("name", v);
                    }
                    if let Some(ss) = body.child_mut("signals") {
                        for c in ss.children.iter_mut().flat_map(|s| &mut s.children) {
                            if c.tag == "contactref" && c.s("element") == old {
                                c.set("element", v);
                            }
                        }
                    }
                }
            }
            ("element", "value") => {
                let name = node.s("name").to_string();
                let in_sch = sch.as_mut().and_then(|s| {
                    s.body_mut().child_mut("parts").and_then(|x| x.children.iter_mut().find(|x| x.s("name") == name))
                });
                if let Some(part) = in_sch {
                    part.set("value", v);
                }
                if let Some(e) = brd.as_mut().and_then(|b| b.body_mut().find_mut(id)) {
                    e.set("value", v);
                }
            }
            (_, "netname") => {
                if v.is_empty() {
                    return Err("A net needs a name".into());
                }
                if view == View::Sch {
                    let sh = sheet_mut(body, sheet)?;
                    let old = sh
                        .list("nets")
                        .iter()
                        .find(|n| n.find(id).is_some())
                        .map(|n| n.s("name").to_string())
                        .ok_or("Pick a net wire")?;
                    if let Some(sheets) = body.child_mut("sheets") {
                        for sh in &mut sheets.children {
                            if let Some(ns) = sh.child_mut("nets") {
                                for n in ns.children.iter_mut().filter(|n| n.s("name") == old) {
                                    n.set("name", v);
                                }
                                nets::merge_named(&mut ns.children);
                            }
                        }
                    }
                } else if let Some(ss) = body.child_mut("signals") {
                    let mut old = None;
                    if let Some(s) = ss.children.iter_mut().find(|s| s.find(id).is_some()) {
                        old = Some(s.s("name").to_string());
                        s.set("name", v);
                    }
                    nets::merge_named(&mut ss.children);
                    if let (Some(s), Some(old)) = (sch.as_mut(), old.filter(|o| o != v)) {
                        back_rename(s.body_mut(), &old, v)?;
                    }
                }
            }
            (_, "netname_piece") => {
                if v.is_empty() {
                    return Err("A net needs a name".into());
                }
                if view != View::Sch {
                    return Err("One piece of a net is renamed in the schematic".into());
                }
                rename_segment(body, sheet, id, v)?;
            }
            (_, "class") => {
                let list = if view == View::Sch { sheet_mut(body, sheet)?.list("nets") } else { body.list("signals") };
                let name = list.iter().find(|n| n.find(id).is_some()).map(|n| n.s("name").to_string()).ok_or("Pick a net wire")?;
                if let Some(s) = sch.as_mut() {
                    if let Some(sheets) = s.body_mut().child_mut("sheets") {
                        for net in sheets.children.iter_mut().filter_map(|sh| sh.child_mut("nets")).flat_map(|ns| &mut ns.children) {
                            if net.s("name") == name {
                                net.set("class", v);
                            }
                        }
                    }
                }
                if let Some(ss) = brd.as_mut().and_then(|b| b.body_mut().child_mut("signals")) {
                    for s in ss.children.iter_mut().filter(|s| s.s("name") == name) {
                        s.set("class", v);
                    }
                }
            }
            (_, "text") => {
                if let Some(n) = body.find_mut(id) {
                    n.text = v.to_string();
                }
            }
            (_, key) => {
                let n = body.find_mut(id).ok_or("That object is gone")?;
                match key {
                    "x" | "y" => {
                        let target = number()?;
                        let delta = target - n.f(key);
                        let xf = if key == "x" { Xf::Move(delta, 0.0) } else { Xf::Move(0.0, delta) };
                        transform(n, &xf, view == View::Brd);
                    }
                    "curve" => {
                        let x = number()?;
                        if x == 0.0 {
                            n.attrs.retain(|a| a.0 != "curve");
                        } else {
                            n.set(key, num(x.clamp(-359.9, 359.9)));
                        }
                    }
                    "width" | "size" | "drill" | "diameter" | "isolate" | "radius" | "ratio" | "spacing" | "rank" => {
                        let x = number()?;
                        if x < 0.0 {
                            return Err("This can't be negative".into());
                        }
                        n.set(key, num(x));
                    }
                    "layer" => {
                        let x = number()? as i64;
                        n.set(key, x);
                    }
                    "rot" => n.set("rot", Rot::parse(v).text()),
                    "extent" => {
                        let l: Vec<u16> = v.split('-').filter_map(|n| n.trim().parse().ok()).collect();
                        if l.len() != 2 || !l.iter().all(|l| (1..=16).contains(l)) || l[0] >= l[1] {
                            return Err("Give the first and last copper layer, like 1-16 or 1-2".into());
                        }
                        n.set(key, format!("{}-{}", l[0], l[1]));
                    }
                    _ => n.set(key, v),
                }
                if view == View::Sch {
                    nets::rebuild(body, sheet);
                }
            }
        }
        Ok(())
    })
}

/// A typed rotation of a part by quarter turns drags its wires along, as the
/// rotate tool does. False when the object or angle needs a plain change.
fn turn_part(p: &mut Project, view: View, sheet: usize, id: u64, v: &str) -> Result<bool, String> {
    let Some(n) = p.doc(view)?.body().find(id) else { return Ok(false) };
    let (now, to) = (Rot::parse(n.s("rot")), Rot::parse(v));
    let quarters = |a: f64| (a.rem_euclid(360.0) / 90.0).fract() == 0.0;
    if !matches!(n.tag.as_str(), "instance" | "element") || now.spin != to.spin || !quarters(to.angle - now.angle) {
        return Ok(false);
    }
    let turn = if to.mirror { now.angle - to.angle } else { to.angle - now.angle };
    tools::as_one(p, |p| {
        if now.mirror != to.mirror {
            apply(p, view, sheet, &[id], "mirror", 0.0, 0.0)?;
        }
        for _ in 0..(turn.rem_euclid(360.0) / 90.0).round() as usize {
            apply(p, view, sheet, &[id], "rotate", 0.0, 0.0)?;
        }
        Ok(true)
    })
}

/// Carries a signal's new name back to the net of the same old name.
fn back_rename(sch: &mut Node, old: &str, new: &str) -> Result<(), String> {
    let named = |sch: &Node| sch.list("sheets").iter().flat_map(|s| s.list("nets")).any(|n| n.s("name") == old);
    if !named(sch) {
        if netlist(sch).pads.values().any(|n| n == old) {
            return Err(format!("The name {old} comes from a supply pin. Change it in the schematic."));
        }
        return Ok(());
    }
    if let Some(sheets) = sch.child_mut("sheets") {
        for ns in sheets.children.iter_mut().filter_map(|s| s.child_mut("nets")) {
            for n in ns.children.iter_mut().filter(|n| n.s("name") == old) {
                n.set("name", new);
            }
            nets::merge_named(&mut ns.children);
        }
    }
    Ok(())
}

pub(crate) fn rename_part(sch: &mut Node, old: &str, new: &str) {
    if let Some(ps) = sch.child_mut("parts") {
        for x in ps.children.iter_mut().filter(|x| x.s("name") == old) {
            x.set("name", new);
        }
    }
    walk(sch, &mut |n| {
        if matches!(n.tag.as_str(), "instance" | "pinref") && n.s("part") == old {
            n.set("part", new);
        }
    });
}

/// Adds a simple object (label, junction, text, circle, box, hole, via,
/// polygon) where the person clicked.
pub fn place(p: &mut Project, view: View, sheet: usize, what: &str, pts: &[Pt], text: &str, layer: u16, width: f64) -> Result<u64, String> {
    let at = *pts.first().ok_or("No position")?;
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        let node = match what {
            "label" => {
                let sh = sheet_mut(body, sheet)?;
                let label = Node::new("label").withf("x", at.0).withf("y", at.1).with("size", "1.778");
                let id = label.id;
                for (list, layer) in [("nets", 95), ("busses", 95)] {
                    if let Some(l) = sh.child_mut(list) {
                        for seg in l.children.iter_mut().flat_map(|n| &mut n.children) {
                            let hit = seg.children.iter().any(|w| {
                                w.tag == "wire" && {
                                    let (a, b) = ends(w);
                                    seg_point(a, b, at) < 1.0
                                }
                            });
                            if hit {
                                seg.children.push(label.with("layer", layer));
                                return Ok(id);
                            }
                        }
                    }
                }
                return Err("Click on a net to label it".into());
            }
            "junction" => {
                let sh = sheet_mut(body, sheet)?;
                let j = Node::new("junction").withf("x", at.0).withf("y", at.1);
                let id = j.id;
                let seg = sh.child_mut("nets").and_then(|ns| {
                    ns.children.iter_mut().flat_map(|n| &mut n.children).find(|s| {
                        s.children.iter().any(|w| {
                            w.tag == "wire" && {
                                let (a, b) = ends(w);
                                seg_point(a, b, at) < 0.001
                            }
                        })
                    })
                });
                seg.ok_or("Click where net wires cross")?.children.push(j);
                nets::rebuild(body, sheet);
                return Ok(id);
            }
            "text" => {
                let mut t = Node::new("text").withf("x", at.0).withf("y", at.1).with("size", "1.778").with("layer", layer);
                t.text = text.to_string();
                t
            }
            "circle" => {
                let r = dist(at, *pts.get(1).ok_or("No radius")?);
                Node::new("circle").withf("x", at.0).withf("y", at.1).withf("radius", r).withf("width", width).with("layer", layer)
            }
            "rect" => {
                let b = *pts.get(1).ok_or("No size")?;
                Node::new("rectangle")
                    .withf("x1", at.0.min(b.0))
                    .withf("y1", at.1.min(b.1))
                    .withf("x2", at.0.max(b.0))
                    .withf("y2", at.1.max(b.1))
                    .with("layer", layer)
            }
            "hole" => Node::new("hole").withf("x", at.0).withf("y", at.1).withf("drill", if width > 0.0 { width } else { 3.2 }),
            "arc" => tools::arc_node(pts, width, layer)?,
            "dimension" => tools::dimension_node(pts, layer)?,
            "frame" if view == View::Sch => tools::frame_node(pts)?,
            "via" if view == View::Brd => {
                let via = Node::new("via").withf("x", at.0).withf("y", at.1).with("extent", "1-16").withf("drill", if width > 0.0 { width } else { VIA_DRILL });
                let id = via.id;
                let ss = body.child_mut("signals").ok_or("This board has no signals yet")?;
                let s = ss.children.iter_mut().find(|s| s.s("name").eq_ignore_ascii_case(text));
                s.ok_or("Give the via the name of a signal on this board")?.children.push(via);
                return Ok(id);
            }
            "polygon" => {
                if pts.len() < 3 {
                    return Err("A polygon needs at least three corners".into());
                }
                let mut poly = Node::new("polygon").withf("width", width.max(0.2)).with("layer", layer);
                for q in pts {
                    poly.children.push(Node::new("vertex").withf("x", q.0).withf("y", q.1));
                }
                // A copper polygon joins a named signal and pours.
                if view == View::Brd && (1..=16).contains(&layer) {
                    if text.is_empty() {
                        return Err("Give the copper area a signal name, e.g. GND".into());
                    }
                    let id = poly.id;
                    let ss = body.ensure("signals");
                    let i = match ss.children.iter().position(|s| s.s("name").eq_ignore_ascii_case(text)) {
                        Some(i) => i,
                        None => {
                            ss.children.push(Node::new("signal").with("name", text));
                            ss.children.len() - 1
                        }
                    };
                    ss.children[i].children.push(poly);
                    return Ok(id);
                }
                poly
            }
            _ => return Err("Unknown object".into()),
        };
        let id = node.id;
        match view {
            View::Sch => sheet_mut(body, sheet)?.ensure("plain").children.push(node),
            _ => body.ensure("plain").children.push(node),
        }
        Ok(id)
    })
}

/// Replaces the board outline with a rectangle of the given size.
pub fn set_outline(p: &mut Project, w: f64, h: f64) -> Result<(), String> {
    if !(w > 1.0 && h > 1.0 && w < 2000.0 && h < 2000.0) {
        return Err("Width and height must be between 1 and 2000 mm".into());
    }
    p.change(|p| {
        let body = p.doc_mut(View::Brd)?.body_mut();
        let plain = body.ensure("plain");
        plain.children.retain(|c| !(c.i("layer") == 20 && c.tag == "wire"));
        let c = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
        for i in 0..4 {
            plain.children.push(wire(c[i], c[(i + 1) % 4], 0.0, 20));
        }
        Ok(())
    })
}
