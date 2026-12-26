//! Schematic connectivity, and carrying schematic changes over to the board.

use crate::board;
use crate::geom::*;
use crate::model::*;
use crate::xml::Node;
use std::collections::{BTreeMap, HashMap, HashSet};

struct Uf(Vec<usize>);
impl Uf {
    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b);
    }
}

fn auto_name(n: &str) -> bool {
    n.starts_with("N$") || n.is_empty()
}

struct Item {
    node: Node,
    seg: usize,
    net: String,
}

/// Recomputes which wires and pins of one sheet belong together after an edit.
/// Nets keep their names; joined nets take the named one; pieces split off an
/// unnamed net get a fresh number.
pub fn rebuild(sch: &mut Node, sheet_index: usize) {
    let mut highest = 0usize;
    for sh in sch.list("sheets") {
        for n in sh.list("nets") {
            if let Some(k) = n.s("name").strip_prefix("N$").and_then(|v| v.parse::<usize>().ok()) {
                highest = highest.max(k);
            }
        }
    }
    let Some(sheet) = sch.list("sheets").get(sheet_index) else { return };
    let (mut wires, mut junctions, mut others) = (vec![], vec![], vec![]);
    let mut refs: HashMap<(String, String, String), (usize, String)> = HashMap::new();
    let mut classes: HashMap<String, String> = HashMap::new();
    let mut order: Vec<String> = vec![];
    let mut seg = 0;
    for net in sheet.list("nets") {
        let name = net.s("name").to_string();
        classes.insert(name.clone(), net.s("class").to_string());
        order.push(name.clone());
        for s in &net.children {
            seg += 1;
            for c in &s.children {
                let item = || Item { node: c.clone(), seg, net: name.clone() };
                match c.tag.as_str() {
                    "wire" => wires.push(item()),
                    "junction" => junctions.push(c.clone()),
                    "pinref" => {
                        refs.insert((c.s("part").into(), c.s("gate").into(), c.s("pin").into()), (seg, name.clone()));
                    }
                    _ => others.push(item()),
                }
            }
        }
    }
    let pins: Vec<(String, String, String, Pt, Option<String>)> = sheet_pins(sch, sheet)
        .into_iter()
        .map(|p| {
            let sup = (p.pin.s("direction") == "sup").then(|| pin_label(p.pin.s("name")).to_string());
            (p.part, p.gate, p.pin.s("name").to_string(), p.at, sup)
        })
        .collect();

    // A port reference has no position of its own, which would let it drift to
    // the wrong piece when a net is cut.
    let ports = sheet_ports(sch, sheet);
    let spot = |n: &Node| -> Pt {
        if n.tag == "portref" {
            if let Some(q) = ports.iter().find(|q| q.1 == n.s("moduleinst") && q.2 == n.s("port")) {
                return q.3;
            }
        }
        (n.f("x"), n.f("y"))
    };
    let nw = wires.len();
    let mut uf = Uf((0..nw + pins.len()).collect());
    let mut at_end: HashMap<(i64, i64), usize> = HashMap::new();
    for (i, w) in wires.iter().enumerate() {
        let (a, b) = ends(&w.node);
        for p in [a, b] {
            match at_end.get(&key(p)) {
                Some(&j) => uf.join(i, j),
                None => {
                    at_end.insert(key(p), i);
                }
            }
        }
    }
    let mut at_pin: HashMap<(i64, i64), usize> = HashMap::new();
    for (i, p) in pins.iter().enumerate() {
        if let Some(&w) = at_end.get(&key(p.3)) {
            uf.join(nw + i, w);
        }
        match at_pin.get(&key(p.3)) {
            Some(&j) => uf.join(nw + i, j),
            None => {
                at_pin.insert(key(p.3), nw + i);
            }
        }
    }
    for j in &junctions {
        let p = (j.f("x"), j.f("y"));
        let mut first = at_pin.get(&key(p)).copied();
        for (i, w) in wires.iter().enumerate() {
            let (a, b) = ends(&w.node);
            if seg_point(a, b, p) < 0.001 {
                match first {
                    Some(f) => uf.join(f, i),
                    None => first = Some(i),
                }
            }
        }
    }

    let mut groups: BTreeMap<usize, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for i in 0..nw {
        let r = uf.root(i);
        groups.entry(r).or_default().0.push(i);
    }
    for i in 0..pins.len() {
        let r = uf.root(nw + i);
        groups.entry(r).or_default().1.push(i);
    }

    let mut claimed: HashSet<(String, usize)> = HashSet::new();
    let mut renames: HashMap<String, String> = HashMap::new();
    let mut result: Vec<(String, Vec<usize>, Vec<usize>)> = vec![];
    for (_, (ws, ps)) in groups {
        if ws.is_empty() && ps.len() < 2 {
            continue;
        }
        let mut old: Vec<(String, usize)> = vec![];
        for &i in &ws {
            if !wires[i].net.is_empty() {
                old.push((wires[i].net.clone(), wires[i].seg));
            }
        }
        for &i in &ps {
            if let Some((s, n)) = refs.get(&(pins[i].0.clone(), pins[i].1.clone(), pins[i].2.clone())) {
                old.push((n.clone(), *s));
            }
        }
        let supply = ps.iter().find_map(|&i| pins[i].4.clone());
        let chosen = supply.clone().or_else(|| {
            old.iter()
                .find(|o| !auto_name(&o.0))
                .or_else(|| old.iter().find(|o| !o.0.is_empty()))
                .map(|o| o.0.clone())
        });
        let mut name = chosen.unwrap_or_default();
        let from = old.iter().find(|o| o.0 == name).map(|o| o.1);
        if let Some(s) = from {
            if !claimed.insert((name.clone(), s)) && auto_name(&name) {
                name.clear();
            }
        }
        if name.is_empty() {
            highest += 1;
            name = format!("N${highest}");
        }
        for (o, _) in &old {
            if *o != name && from.is_none_or(|_| true) && auto_name(o) && !o.is_empty() {
                // Only carry the merge to other sheets when both really met here.
                if old.iter().any(|x| x.0 == name) || supply.is_some() {
                    renames.insert(o.clone(), name.clone());
                }
            }
        }
        result.push((name, ws, ps));
    }

    let mut nets: Vec<Node> = vec![];
    let names: Vec<String> = order.iter().cloned().chain(result.iter().map(|r| r.0.clone())).collect();
    let mut made: HashSet<String> = HashSet::new();
    let mut label_used = vec![false; others.len()];
    // Labels and the like stay with the closest piece of their old segment.
    let mut owner = vec![usize::MAX; others.len()];
    for (li, l) in others.iter().enumerate() {
        let p = spot(&l.node);
        let mut best = (f64::MAX, usize::MAX);
        for (gi, g) in result.iter().enumerate() {
            for &i in &g.1 {
                let (a, b) = ends(&wires[i].node);
                let penalty = if wires[i].seg == l.seg { 0.0 } else { 1e6 };
                let d = seg_point(a, b, p) + penalty;
                if d < best.0 {
                    best = (d, gi);
                }
            }
        }
        if best.0 < 1e6 {
            owner[li] = best.1;
        }
    }
    for name in names {
        if !made.insert(name.clone()) {
            continue;
        }
        let mut net = Node::new("net")
            .with("name", &name)
            .with("class", classes.get(&name).map(String::as_str).filter(|c| !c.is_empty()).unwrap_or("0"));
        for (gi, (n, ws, ps)) in result.iter().enumerate() {
            if *n != name {
                continue;
            }
            let mut s = Node::new("segment");
            for &i in ps {
                s.children.push(Node::new("pinref").with("part", &pins[i].0).with("gate", &pins[i].1).with("pin", &pins[i].2));
            }
            for &i in ws {
                s.children.push(wires[i].node.clone());
            }
            let mut seen = HashSet::new();
            for j in &junctions {
                let p = (j.f("x"), j.f("y"));
                let touches = ws.iter().any(|&i| {
                    let (a, b) = ends(&wires[i].node);
                    seg_point(a, b, p) < 0.001
                });
                if touches && seen.insert(key(p)) {
                    s.children.push(j.clone());
                }
            }
            for (li, l) in others.iter().enumerate() {
                if owner[li] == gi && !label_used[li] {
                    label_used[li] = true;
                    s.children.push(l.node.clone());
                }
            }
            net.children.push(s);
        }
        if !net.children.is_empty() {
            nets.push(net);
        }
    }
    if let Some(sheet) = sch.child_mut("sheets").and_then(|s| s.children.get_mut(sheet_index)) {
        sheet.ensure("nets").children = nets;
    }
    if !renames.is_empty() {
        if let Some(sheets) = sch.child_mut("sheets") {
            for sheet in &mut sheets.children {
                if let Some(ns) = sheet.child_mut("nets") {
                    for n in &mut ns.children {
                        if let Some(to) = renames.get(n.s("name")) {
                            n.set("name", to);
                        }
                    }
                    merge_named(&mut ns.children);
                }
            }
        }
    }
}

/// Joins list entries that share a name into one.
pub fn merge_named(list: &mut Vec<Node>) {
    let mut out: Vec<Node> = vec![];
    for n in list.drain(..) {
        match out.iter_mut().find(|o| o.s("name") == n.s("name")) {
            Some(o) => o.children.extend(n.children),
            None => out.push(n),
        }
    }
    *list = out;
}

/// Copies a package (and its library entry) into a board's libraries.
pub fn import_package(brd: &mut Node, from_lib: &Node, lib_name: &str, urn: &str, package: &str) {
    let Some(pkg) = from_lib.named("packages", package).cloned() else { return };
    let libs = brd.ensure("libraries");
    let i = match libs.children.iter().position(|l| l.s("name") == lib_name && l.s("urn") == urn) {
        Some(i) => i,
        None => {
            let mut l = Node::new("library").with("name", lib_name);
            if !urn.is_empty() {
                l.set("urn", urn);
            }
            l.ensure("packages");
            libs.children.push(l);
            libs.children.len() - 1
        }
    };
    let pkgs = libs.children[i].ensure("packages");
    if !pkgs.children.iter().any(|p| p.s("name") == package) {
        pkgs.children.push(pkg);
    }
}

/// Finds room to the left of the board for a newly arrived element.
fn free_spot(brd: &Node, size: (f64, f64)) -> Pt {
    let rules = Rules::of(Some(brd));
    let taken: Vec<(f64, f64, f64, f64)> = brd
        .list("elements")
        .iter()
        .filter_map(|e| {
            let p = board::package(brd, e)?;
            let b = board::package_box(p, &rules);
            let place = place_of(e);
            let (a, c) = (place.pt((b.0, b.1)), place.pt((b.2, b.3)));
            Some((a.0.min(c.0), a.1.min(c.1), a.0.max(c.0), a.1.max(c.1)))
        })
        .collect();
    let (w, h) = (size.0 + 1.0, size.1 + 1.0);
    for col in 1..400 {
        let x = -5.08 * col as f64 - w;
        for row in 0..40 {
            let y = 2.54 * row as f64;
            if !taken.iter().any(|t| x < t.2 && x + w > t.0 && y < t.3 && y + h > t.1) {
                return (x, y);
            }
        }
    }
    (-w, 0.0)
}

/// Adds an element for a part, using the package stored in `source`.
fn add_element(brd: &mut Node, source: &Node, name: &str, value: &str, libname: &str, urn: &str, package: &str) {
    let Some(l) = lib(source, libname, urn) else { return };
    import_package(brd, l, libname, urn, package);
    let rules = Rules::of(Some(brd));
    let Some(pkg) = l.named("packages", package) else { return };
    let b = board::package_box(pkg, &rules);
    let spot = free_spot(brd, (b.2 - b.0, b.3 - b.1));
    let grid = BRD_GRID;
    let x = ((spot.0 - b.0) / grid).round() * grid;
    let y = ((spot.1 - b.1) / grid).round() * grid;
    let mut e = Node::new("element").with("name", name).with("library", libname);
    if !urn.is_empty() {
        e.set("library_urn", urn);
    }
    let e = e.with("package", package).with("value", value).withf("x", x).withf("y", y);
    brd.ensure("elements").children.push(e);
}

fn signal_mut<'a>(brd: &'a mut Node, name: &str) -> &'a mut Node {
    let signals = brd.ensure("signals");
    let i = match signals.children.iter().position(|s| s.s("name") == name) {
        Some(i) => i,
        None => {
            signals.children.push(Node::new("signal").with("name", name));
            signals.children.len() - 1
        }
    };
    &mut signals.children[i]
}

/// Applies what changed in the schematic (`before` to `after`) to the board,
/// leaving everything else on the board alone.
pub fn annotate(brd: &mut Node, sch: &Node, before: &Netlist, after: &Netlist) {
    let element_names: HashSet<String> = brd.list("elements").iter().map(|e| e.s("name").to_string()).collect();
    // Parts that went away or changed package.
    for (id, old) in &before.parts {
        let gone = after.parts.get(id).is_none_or(|n| n.4 != old.4 || n.2 != old.2);
        if gone {
            if let Some(es) = brd.child_mut("elements") {
                es.children.retain(|e| e.s("name") != old.0);
            }
            if let Some(ss) = brd.child_mut("signals") {
                for s in &mut ss.children {
                    s.children.retain(|c| !(c.tag == "contactref" && c.s("element") == old.0));
                }
            }
        }
    }
    // Renames and new values. Two passes so names can swap.
    let renamed: Vec<(String, String)> = after
        .parts
        .iter()
        .filter_map(|(id, n)| {
            let o = before.parts.get(id)?;
            (o.0 != n.0 && o.4 == n.4 && element_names.contains(&o.0)).then(|| (o.0.clone(), n.0.clone()))
        })
        .collect();
    for (from, to) in &renamed {
        if let Some(es) = brd.child_mut("elements") {
            for e in es.children.iter_mut().filter(|e| e.s("name") == from) {
                e.set("name", to);
            }
        }
        if let Some(ss) = brd.child_mut("signals") {
            for c in ss.children.iter_mut().flat_map(|s| &mut s.children) {
                if c.tag == "contactref" && c.s("element") == from {
                    c.set("element", to);
                }
            }
        }
    }
    for (id, n) in &after.parts {
        if before.parts.get(id).is_some_and(|o| o.1 != n.1) {
            if let Some(es) = brd.child_mut("elements") {
                for e in es.children.iter_mut().filter(|e| e.s("name") == n.0) {
                    e.set("value", &n.1);
                }
            }
        }
    }
    // New parts.
    for (id, n) in &after.parts {
        let fresh = before.parts.get(id).is_none_or(|o| o.4 != n.4 || o.2 != n.2);
        if fresh && !brd.list("elements").iter().any(|e| e.s("name") == n.0) {
            add_element(brd, sch, &n.0, &n.1, &n.2, &n.3, &n.4);
        }
    }
    // Net renames: every old pad moved to one new name that did not exist before.
    let old_names: HashSet<&String> = before.pads.values().collect();
    let new_names: HashSet<&String> = after.pads.values().collect();
    for name in &old_names {
        if new_names.contains(*name) {
            continue;
        }
        let moved: HashSet<&String> =
            before.pads.iter().filter(|(_, v)| v == name).filter_map(|(k, _)| after.pads.get(k)).collect();
        if moved.len() == 1 {
            let to = (*moved.iter().next().unwrap()).clone();
            if let Some(ss) = brd.child_mut("signals") {
                for s in &mut ss.children {
                    if s.s("name") == name.as_str() {
                        s.set("name", &to);
                    }
                }
                merge_named(&mut ss.children);
            }
        }
    }
    // Pads whose connection changed.
    let keys: HashSet<&(u64, String)> = before.pads.keys().chain(after.pads.keys()).collect();
    let mut keys: Vec<_> = keys.into_iter().collect();
    keys.sort();
    let mut emptied: HashSet<String> = HashSet::new();
    for k in keys {
        let (b, a) = (before.pads.get(k), after.pads.get(k));
        let Some(info) = after.parts.get(&k.0) else { continue };
        let fresh = before.parts.get(&k.0).is_none_or(|o| o.4 != info.4 || o.2 != info.2);
        if b == a && !fresh {
            continue;
        }
        let element = &info.0;
        if let Some(ss) = brd.child_mut("signals") {
            for s in &mut ss.children {
                let n = s.children.len();
                s.children
                    .retain(|c| !(c.tag == "contactref" && c.s("element") == element && c.s("pad") == k.1));
                if s.children.len() != n {
                    emptied.insert(s.s("name").to_string());
                }
            }
        }
        if let Some(a) = a {
            signal_mut(brd, a).children.insert(0, Node::new("contactref").with("element", element).with("pad", &k.1));
        }
    }
    if let Some(ss) = brd.child_mut("signals") {
        ss.children.retain(|s| {
            let name = s.s("name").to_string();
            let has_contact = s.children.iter().any(|c| c.tag == "contactref");
            let dropped = !new_names.contains(&name) && (old_names.contains(&name) || emptied.contains(&name));
            has_contact || !dropped
        });
    }
}

/// A board that matches a schematic, for "switch to board" on a new design.
pub fn board_from(sch: &Node, (width, height): (f64, f64)) -> Doc {
    let mut doc = new_board(width, height);
    let after = netlist(sch);
    annotate(doc.body_mut(), sch, &Netlist::default(), &after);
    doc
}

/// Differences between the two files, in plain words.
pub fn consistency(sch: &Node, brd: &Node) -> Vec<String> {
    let n = netlist(sch);
    let con = board::contacts(brd);
    let elements: HashMap<&str, &Node> = brd.list("elements").iter().map(|e| (e.s("name"), e)).collect();
    let mut out = vec![];
    for (id, p) in &n.parts {
        let Some(e) = elements.get(p.0.as_str()) else {
            out.push(format!("Part {} is in the schematic but not on the board", p.0));
            continue;
        };
        if e.s("package") != p.4 {
            out.push(format!("{} has package {} on the board but {} in the schematic", p.0, e.s("package"), p.4));
        }
        if e.s("value") != p.1 {
            out.push(format!("{} has a different value on the board ({} / {})", p.0, e.s("value"), p.1));
        }
        for ((pid, pad), net) in &n.pads {
            if pid == id {
                let on_board = con.get(&(p.0.clone(), pad.clone()));
                if on_board != Some(net) {
                    out.push(format!(
                        "{} pad {pad} is on net {net} in the schematic but {} on the board",
                        p.0,
                        on_board.map(String::as_str).unwrap_or("unconnected")
                    ));
                }
            }
        }
    }
    out
}
