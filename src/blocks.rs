//! Design blocks: a piece of a design kept with both its schematic and its
//! board pieces, so that it can be put into another design whole.

use crate::board::{self, Kind};
use crate::edit::{self, Project, View};
use crate::geom::*;
use crate::model::*;
use crate::tools::{self, Clip};
use crate::xml::Node;
use crate::{nets, rats, scene};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Block {
    pub sch: Option<Clip>,
    pub brd: Option<Clip>,
}

impl Block {
    /// The block as a file's contents.
    pub fn to_node(&self) -> Node {
        let mut out = Node::new("blocks");
        out.children.extend([&self.sch, &self.brd].into_iter().flatten().map(Clip::to_node));
        out
    }

    /// Reads a block file, including the earlier kind that held one side only.
    pub fn from_node(n: &Node) -> Block {
        let mut out = Block::default();
        let sides: Vec<&Node> = if n.tag == "block" { vec![n] } else { n.children.iter().collect() };
        for side in sides {
            let clip = Clip::from_node(side);
            if clip.is_empty() {
                continue;
            }
            if clip.board {
                out.brd = Some(clip);
            } else {
                out.sch = Some(clip);
            }
        }
        out
    }
}

// ---------- gathering ----------

/// What the selection stands for on both the schematic and the board.
pub fn gather(p: &Project, view: View, sheet: usize, ids: &[u64]) -> Result<Block, String> {
    if view == View::Lib {
        return Err("Open the schematic or the board to save a block".into());
    }
    let picked = tools::copy(p, view, sheet, ids, (0.0, 0.0))?;
    let set: HashSet<u64> = ids.iter().copied().collect();
    let on_board = view == View::Brd;
    // The parts in the selection, by name.
    let mut names: HashSet<String> = if on_board {
        picked.elements.iter().map(|e| e.s("name").to_string()).collect()
    } else {
        picked.parts.iter().map(|x| x.0.s("name").to_string()).collect()
    };
    let sch = p.sch.as_ref().and_then(|d| schematic_side(d.body(), &mut names, &set, (!on_board).then_some(sheet)));
    let brd = p.brd.as_ref().and_then(|d| board_side(d.body(), &names, &set, on_board.then_some(&picked)));
    let out = Block { sch, brd };
    if out.sch.is_none() && out.brd.is_none() {
        return Err("Select some parts to save first".into());
    }
    Ok(out)
}

/// Power and ground symbols: parts with no package that only name a net.
fn is_supply(sch: &Node, name: &str) -> bool {
    let Some(part) = sch.named("parts", name) else { return false };
    let Some(info) = PartInfo::of(sch, part) else { return false };
    info.package_name().is_empty()
        && info.deviceset.list("gates").iter().any(|g| {
            info.symbol(g.s("name")).is_some_and(|s| s.children.iter().any(|c| c.tag == "pin" && c.s("direction") == "sup"))
        })
}

/// The corners of the space some objects take, by their own points.
fn reach<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> Option<(f64, f64, f64, f64)> {
    let mut b: Option<(f64, f64, f64, f64)> = None;
    let mut add = |x: f64, y: f64| {
        let c = b.get_or_insert((x, y, x, y));
        *c = (c.0.min(x), c.1.min(y), c.2.max(x), c.3.max(y));
    };
    for n in nodes {
        for (x, y) in [("x", "y"), ("x1", "y1"), ("x2", "y2"), ("x3", "y3")] {
            if n.get(x).is_some() {
                add(n.f(x), n.f(y));
            }
        }
        for v in n.children.iter().filter(|c| c.tag == "vertex") {
            add(v.f("x"), v.f("y"));
        }
    }
    b
}

fn snap(v: f64, grid: f64) -> f64 {
    ((v / grid).round() * grid * 1e6).round() / 1e6
}

/// The point a block is held by: its lowest, leftmost part.
fn handle<'a>(parts: impl Iterator<Item = &'a Node>) -> Option<Pt> {
    parts.map(|n| (n.f("x"), n.f("y"))).min_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)))
}

struct SheetPieces {
    plain: Vec<Node>,
    instances: Vec<Node>,
    wires: Vec<(&'static str, String, String, Vec<Node>)>,
}

/// The direction that leads from a pin's end away from its symbol.
pub(crate) fn away(instance: &Node, pin: &Node) -> Pt {
    let own = place_of(instance).then(pin.f("x"), pin.f("y"), Rot::parse(pin.s("rot")));
    let (tip, base) = (own.pt((-1.0, 0.0)), own.pt((0.0, 0.0)));
    ((tip.0 - base.0).round(), (tip.1 - base.1).round())
}

/// A short net leading away from a pin, with the net's name at its end.
fn stub_from(sheet: &Node, pin: &PinAt, name: &str) -> Option<Vec<Node>> {
    let instance = sheet.list("instances").iter().find(|i| i.id == pin.instance)?;
    let away = away(instance, pin.pin);
    let end = (pin.at.0 + away.0 * 5.08, pin.at.1 + away.1 * 5.08);
    let net = crate::extra::stub(name, &pin.part, &pin.gate, pin.pin.s("name"), pin.at, end, away);
    let segment = net.children.into_iter().next()?;
    Some(segment.children.into_iter().filter(|c| c.tag != "pinref").collect())
}

/// The parts in `names` and the nets among them. Power symbols on those nets
/// come too and are added to `names`. `shown` is the sheet the selection is on.
fn schematic_side(sch: &Node, names: &mut HashSet<String>, set: &HashSet<u64>, shown: Option<usize>) -> Option<Clip> {
    let sheets = sch.list("sheets");
    let real: HashSet<String> = names.iter().filter(|n| !is_supply(sch, n)).cloned().collect();
    let mut pieces: Vec<SheetPieces> = vec![];
    let mut supplies: HashSet<String> = HashSet::new();
    for (i, sh) in sheets.iter().enumerate() {
        let mut out = SheetPieces { plain: vec![], instances: vec![], wires: vec![] };
        if shown == Some(i) {
            out.plain = sh.list("plain").iter().filter(|c| set.contains(&c.id)).cloned().collect();
        }
        let pins = sheet_pins(sch, sh);
        for container in ["nets", "busses"] {
            for net in sh.list(container) {
                for seg in &net.children {
                    let refs: Vec<&str> = seg.children.iter().filter(|c| c.tag == "pinref").map(|c| c.s("part")).collect();
                    // A net entirely between the chosen parts comes whole.
                    let whole = refs.iter().any(|r| real.contains(*r)) && refs.iter().all(|r| real.contains(*r) || is_supply(sch, r));
                    let items: Vec<Node> = seg
                        .children
                        .iter()
                        .filter(|c| c.tag != "pinref" && c.tag != "portref" && (whole || (shown == Some(i) && set.contains(&c.id))))
                        .cloned()
                        .collect();
                    if whole {
                        supplies.extend(refs.iter().filter(|r| !real.contains(**r)).map(|r| r.to_string()));
                    }
                    // A net that also runs to parts left behind: each chosen
                    // pin on it keeps the net's name on a short stub of its own.
                    let mut stubs = vec![];
                    if container == "nets" && !whole {
                        for r in seg.children.iter().filter(|c| c.tag == "pinref" && real.contains(c.s("part"))) {
                            let found = pins.iter().find(|p| p.part == r.s("part") && p.gate == r.s("gate") && p.pin.s("name") == r.s("pin"));
                            let Some(pin) = found else { continue };
                            let wired = items.iter().any(|w| w.tag == "wire" && [ends(w).0, ends(w).1].iter().any(|e| key(*e) == key(pin.at)));
                            if !wired {
                                stubs.push(stub_from(sh, pin, net.s("name")));
                            }
                        }
                    }
                    if items.iter().any(|c| c.tag == "wire") {
                        out.wires.push((container, net.s("name").into(), net.s("class").into(), items));
                    }
                    for items in stubs.into_iter().flatten() {
                        out.wires.push((container, net.s("name").into(), net.s("class").into(), items));
                    }
                }
            }
        }
        pieces.push(out);
    }
    names.extend(supplies);
    for (i, sh) in sheets.iter().enumerate() {
        pieces[i].instances = sh.list("instances").iter().filter(|n| names.contains(n.s("part"))).cloned().collect();
    }
    // Pieces from several sheets are set side by side on one.
    let mut right: Option<f64> = None;
    let start = shown.unwrap_or(0);
    let order = std::iter::once(start).chain((0..pieces.len()).filter(|i| *i != start));
    let mut clip = Clip { board: false, libs: sch.list("libraries").to_vec(), ..Default::default() };
    for i in order {
        let Some(s) = pieces.get_mut(i) else { continue };
        let all = s.plain.iter().chain(&s.instances).chain(s.wires.iter().flat_map(|w| &w.3));
        let Some((x0, _, x1, _)) = reach(all) else { continue };
        let dx = right.map_or(0.0, |r| snap(r + 25.4 - x0, 2.54));
        right = Some(x1 + dx);
        if dx != 0.0 {
            let xf = edit::Xf::Move(dx, 0.0);
            for n in s.plain.iter_mut().chain(&mut s.instances).chain(s.wires.iter_mut().flat_map(|w| &mut w.3)) {
                edit::transform(n, &xf, false);
            }
        }
        clip.plain.append(&mut s.plain);
        clip.wires.append(&mut s.wires);
        for n in s.instances.drain(..) {
            let Some(part) = sch.named("parts", n.s("part")) else { continue };
            match clip.parts.iter_mut().find(|x| x.0.s("name") == part.s("name")) {
                Some(x) => x.1.push(n),
                None => clip.parts.push((part.clone(), vec![n])),
            }
        }
    }
    if clip.is_empty() {
        return None;
    }
    clip.origin = handle(clip.parts.iter().flat_map(|p| &p.1))
        .or_else(|| reach(clip.plain.iter().chain(clip.wires.iter().flat_map(|w| &w.3))).map(|b| (snap(b.0, 2.54), snap(b.1, 2.54))))
        .unwrap_or_default();
    Some(clip)
}

/// The elements in `names`, the copper that joins only them, and whatever else
/// was selected on the board itself.
fn board_side(brd: &Node, names: &HashSet<String>, set: &HashSet<u64>, picked: Option<&Clip>) -> Option<Clip> {
    let elements: Vec<Node> = brd.list("elements").iter().filter(|e| names.contains(e.s("name"))).cloned().collect();
    let inside: HashSet<u64> = elements.iter().map(|e| e.id).collect();
    let rules = Rules::of(Some(brd));
    let copper = board::copper(brd, &rules);
    let mut clip = Clip { board: true, libs: brd.list("libraries").to_vec(), ..Default::default() };
    clip.plain = picked.map(|c| c.plain.clone()).unwrap_or_default();
    for s in brd.list("signals") {
        let name = s.s("name");
        let contacts: Vec<&Node> = s.children.iter().filter(|c| c.tag == "contactref").collect();
        let ours: Vec<&Node> = contacts.iter().copied().filter(|c| names.contains(c.s("element"))).collect();
        let whole = !ours.is_empty() && ours.len() == contacts.len();
        let mut take: HashSet<u64> = HashSet::new();
        if picked.is_some() {
            take.extend(s.children.iter().map(|c| c.id).filter(|id| set.contains(id)));
        }
        if !whole && !ours.is_empty() {
            // Stretches of trace that reach chosen pads and no others.
            let of = |kinds: [Kind; 2]| -> Vec<usize> {
                (0..copper.len()).filter(|&i| copper[i].signal.as_deref() == Some(name) && kinds.contains(&copper[i].kind)).collect()
            };
            let pads = of([Kind::Pad, Kind::Smd]);
            for group in rats::clusters(&copper, &of([Kind::Wire, Kind::Via]), &[]) {
                let mut touched = pads.iter().filter(|&&p| {
                    group.iter().any(|&g| copper[g].layers & copper[p].layers != 0 && copper[g].shape.gap(&copper[p].shape) <= 1e-4)
                });
                let first = touched.next();
                if first.is_some_and(|&p| inside.contains(&copper[p].owner)) && touched.all(|&p| inside.contains(&copper[p].owner)) {
                    take.extend(group.iter().map(|&g| copper[g].obj));
                }
            }
        }
        let mut items: Vec<Node> = s
            .children
            .iter()
            .filter(|c| c.tag != "contactref" && !(c.tag == "wire" && c.i("layer") == 19) && (whole || take.contains(&c.id)))
            .cloned()
            .collect();
        items.extend(ours.into_iter().cloned());
        if !items.is_empty() {
            clip.wires.push(("signals", name.into(), s.s("class").into(), items));
        }
    }
    clip.elements = elements;
    if clip.is_empty() {
        return None;
    }
    clip.origin = handle(clip.elements.iter())
        .or_else(|| reach(clip.plain.iter().chain(clip.wires.iter().flat_map(|w| &w.3))).map(|b| (b.0, b.1)))
        .unwrap_or_default();
    Some(clip)
}

// ---------- putting down ----------

fn everything(clip: &Clip) -> impl Iterator<Item = &Node> {
    clip.plain
        .iter()
        .chain(clip.parts.iter().flat_map(|p| &p.1))
        .chain(&clip.elements)
        .chain(clip.wires.iter().flat_map(|w| &w.3))
}

/// Where the board pieces go when the block was put down on the schematic:
/// below what the board holds.
fn below_board(brd: &Node, clip: &Clip) -> Pt {
    let wires = brd.list("signals").iter().flat_map(|s| &s.children).filter(|c| c.i("layer") != 19);
    let there = reach(brd.list("plain").iter().chain(brd.list("elements")).chain(wires));
    let (Some(there), Some(own)) = (there, reach(everything(clip))) else { return (10.16, 10.16) };
    let bottom = there.1 - (own.3 - own.1) - 10.16;
    (snap(there.0 + clip.origin.0 - own.0, 0.635), snap(bottom + clip.origin.1 - own.1, 0.635))
}

fn blank(sheet: &Node) -> bool {
    ["plain", "instances", "nets", "busses", "moduleinsts"].iter().all(|list| sheet.list(list).is_empty())
}

fn put_sch(p: &mut Project, sheet: usize, clip: &Clip, at: Pt) -> Result<(Vec<u64>, HashMap<String, String>), String> {
    let xf = edit::Xf::Move(at.0 - clip.origin.0, at.1 - clip.origin.1);
    p.change(|p| {
        // A new part must not take the name of something only the board has.
        let taken: HashSet<String> =
            p.brd.iter().flat_map(|b| b.body().list("elements")).map(|e| e.s("name").to_string()).collect();
        let mut made = vec![];
        let names = tools::put_schematic(p.doc_mut(View::Sch)?.body_mut(), sheet, clip, &xf, &taken, &mut made)?;
        Ok((made, names))
    })
}

/// Puts the board pieces down. `parts` gives the name each schematic part of the
/// block was given, so that the element the board has made for it is moved into
/// the block's arrangement.
fn put_brd(p: &mut Project, clip: &Clip, at: Pt, parts: &HashMap<String, String>) -> Result<Vec<u64>, String> {
    let xf = edit::Xf::Move(at.0 - clip.origin.0, at.1 - clip.origin.1);
    p.change(|p| {
        let has_sch = p.sch.is_some();
        let body = p.doc_mut(View::Brd)?.body_mut();
        let mut made = vec![];
        let fresh = |mut n: Node, made: &mut Vec<u64>| {
            n.renew_ids();
            edit::transform(&mut n, &xf, true);
            made.push(n.id);
            n
        };
        let plain: Vec<Node> = clip.plain.iter().map(|n| fresh(n.clone(), &mut made)).collect();
        body.ensure("plain").children.extend(plain);

        let mut placed: HashMap<String, String> = HashMap::new();
        let mut shelf = Node::new("libraries");
        shelf.children = clip.libs.clone();
        let source = Node::new("board").child_node(shelf);
        for e in &clip.elements {
            let old = e.s("name").to_string();
            let mut new = fresh(e.clone(), &mut made);
            if let Some(name) = parts.get(&old) {
                let Some(there) = body.child_mut("elements").and_then(|es| es.children.iter_mut().find(|x| x.s("name") == name)) else {
                    made.pop();
                    continue;
                };
                for key in ["library", "library_urn", "package", "package3d_urn", "value"] {
                    match there.get(key) {
                        Some(v) => {
                            let v = v.to_string();
                            new.set(key, v);
                        }
                        None => new.attrs.retain(|a| a.0 != key),
                    }
                }
                new.set("name", name);
                *there = new;
                placed.insert(old, name.clone());
            } else {
                if let Some(l) = lib(&source, e.s("library"), e.s("library_urn")) {
                    nets::import_package(body, l, e.s("library"), e.s("library_urn"), e.s("package"));
                }
                let name = if body.named("elements", &old).is_some() {
                    let prefix = old.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
                    next_name(&prefix, body.list("elements").iter().map(|x| x.s("name")))
                } else {
                    old.clone()
                };
                new.set("name", &name);
                body.ensure("elements").children.push(new);
                placed.insert(old, name);
            }
        }

        for (_, name, class, items) in &clip.wires {
            let contacts: Vec<(&str, &str)> = items
                .iter()
                .filter(|c| c.tag == "contactref")
                .filter_map(|c| Some((placed.get(c.s("element"))?.as_str(), c.s("pad"))))
                .collect();
            let signals = body.ensure("signals");
            // The signal the schematic has put these pads on, if any.
            let joined = signals.children.iter().position(|s| {
                s.children.iter().any(|c| c.tag == "contactref" && contacts.contains(&(c.s("element"), c.s("pad"))))
            });
            // Pads the new schematic leaves unconnected: their traces would
            // only short against them, so they are left out.
            if has_sch && joined.is_none() && !contacts.is_empty() {
                continue;
            }
            let at_signal = joined.unwrap_or_else(|| {
                let mut name = name.clone();
                if name.starts_with("N$") && signals.children.iter().any(|s| s.s("name") == name) {
                    name = next_name("N$", signals.children.iter().map(|s| s.s("name")));
                }
                signals.children.iter().position(|s| s.s("name") == name).unwrap_or_else(|| {
                    let mut s = Node::new("signal").with("name", &name);
                    if !class.is_empty() && class != "0" {
                        s.set("class", class.as_str());
                    }
                    signals.children.push(s);
                    signals.children.len() - 1
                })
            });
            let signal = &mut signals.children[at_signal];
            // With a schematic, only the schematic says what is connected.
            if !has_sch {
                for (element, pad) in &contacts {
                    signal.children.push(Node::new("contactref").with("element", *element).with("pad", *pad));
                }
            }
            for n in items.iter().filter(|n| n.tag != "contactref") {
                signal.children.push(fresh(n.clone(), &mut made));
            }
        }
        if let Some(signals) = body.child_mut("signals") {
            signals.children.retain(|s| !s.children.is_empty());
        }
        if made.is_empty() {
            return Err("That block has nothing to put on the board".into());
        }
        Ok(made)
    })
}

/// Puts a block down with its handle at `at` in the view it was asked for in.
/// Its other side goes below the board, or on a sheet of its own. One undo
/// takes both away.
pub fn place(p: &mut Project, view: View, sheet: usize, block: &Block, at: Pt) -> Result<Vec<u64>, String> {
    let none = HashMap::new();
    match view {
        View::Sch => {
            let Some(sch) = &block.sch else {
                return Err("That block holds only board pieces; insert it from the board".into());
            };
            let beside = p.brd.as_ref().zip(block.brd.as_ref()).map(|(b, c)| (c, below_board(b.body(), c)));
            tools::as_one(p, |p| {
                let (made, names) = put_sch(p, sheet, sch, at)?;
                if let Some((brd, there)) = beside {
                    put_brd(p, brd, there, &names)?;
                }
                Ok(made)
            })
        }
        View::Brd => {
            let Some(brd) = &block.brd else {
                return Err("That block holds only a schematic; insert it from the schematic".into());
            };
            let Some(doc) = &p.sch else { return put_brd(p, brd, at, &none) };
            let Some(sch) = &block.sch else {
                if !brd.elements.is_empty() {
                    return Err("This block was saved without a schematic, so its parts can't go on a board that has one".into());
                }
                return put_brd(p, brd, at, &none);
            };
            // On a sheet of its own, placed as it was drawn.
            let sheets = doc.body().list("sheets");
            let (spare, count) = (sheets.iter().position(blank), sheets.len());
            tools::as_one(p, |p| {
                if spare.is_none() {
                    p.change(|p| {
                        p.doc_mut(View::Sch)?.body_mut().ensure("sheets").children.push(new_sheet());
                        Ok(())
                    })?;
                }
                let (_, names) = put_sch(p, spare.unwrap_or(count), sch, sch.origin)?;
                put_brd(p, brd, at, &names)
            })
        }
        View::Lib => Err("Insert a block on the schematic or the board".into()),
    }
}

/// The block's own drawing in one view, held by its handle at zero, for showing
/// under the pointer.
pub fn preview(block: &Block, view: View) -> Result<Vec<scene::Prim>, String> {
    let mut p = Project::default();
    let (made, drawn) = match (view, &block.sch, &block.brd) {
        (View::Sch, Some(clip), _) => {
            p.sch = Some(new_schematic());
            let (made, _) = put_sch(&mut p, 0, clip, (0.0, 0.0))?;
            (made, scene::schematic(p.doc(view)?, 0, ""))
        }
        (View::Brd, _, Some(clip)) => {
            p.brd = Some(new_board(100.0, 100.0));
            let made = put_brd(&mut p, clip, (0.0, 0.0), &HashMap::new())?;
            (made, scene::board_scene(p.doc(view)?, &[]))
        }
        (View::Brd, ..) => return Err("That block holds only a schematic; insert it from the schematic".into()),
        _ => return Err("That block holds only board pieces; insert it from the board".into()),
    };
    let made: HashSet<u64> = made.into_iter().collect();
    Ok(drawn.prims.into_iter().filter(|pr| made.contains(&pr.o)).collect())
}
