//! Electrical rule check (schematic) and design rule check (board).

use crate::board::{self, Copper, Kind};
use crate::geom::*;
use crate::model::*;
use crate::pour;
use crate::rats;
use crate::xml::Node;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Serialize, Debug, Clone)]
pub struct Issue {
    pub severity: &'static str,
    pub kind: String,
    pub message: String,
    pub x: f64,
    pub y: f64,
    /// The other end of a connection still to be made.
    pub to: Option<Pt>,
    pub sheet: usize,
    /// Names this finding, so it can be accepted and stay accepted.
    pub hash: String,
    pub approved: bool,
    /// The place to hatch: a line (or one point) and how far round it, in mm.
    pub line: Vec<Pt>,
    pub r: f64,
    /// The objects concerned, traces first.
    pub obj: Vec<u64>,
    /// What can be put right in one step: "width", "drill", "route", "ripup"
    /// or none.
    pub fix: &'static str,
    /// What more there is to say: the measured distance, the layer.
    pub detail: String,
}

fn issue(out: &mut Vec<Issue>, severity: &'static str, kind: &str, message: String, at: Pt, sheet: usize) {
    out.push(Issue::new(severity, kind, message, at, sheet));
}

impl Issue {
    pub fn new(severity: &'static str, kind: &str, message: String, at: Pt, sheet: usize) -> Issue {
        let text = format!("{kind}|{message}|{sheet}|{:.2}|{:.2}", at.0, at.1);
        // FNV-1a: the same finding gets the same name every run.
        let hash = text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        Issue { severity, kind: kind.into(), message, x: at.0, y: at.1, to: None, sheet, hash: format!("{hash:016x}"), approved: false, line: vec![], r: 0.0, obj: vec![], fix: "", detail: String::new() }
    }
}

/// A finding shown at the exact spot. It is still named by `at`, so that what
/// was accepted before stays accepted.
fn pointed<'a>(out: &'a mut Vec<Issue>, kind: &str, message: String, at: Pt, spot: Pt) -> &'a mut Issue {
    let mut found = Issue::new("error", kind, message, at, 0);
    (found.x, found.y) = spot;
    found.line = vec![spot];
    out.push(found);
    out.last_mut().expect("just pushed")
}

fn md(v: f64) -> String {
    format!("{:.3} mm", v)
}

/// The copper layers in a set, in words.
fn layers_of(bits: u32) -> String {
    let names: Vec<String> = (1..=16)
        .filter(|l| bits & board::layer_bit(*l) != 0)
        .map(|l| match l {
            1 => "Top".into(),
            16 => "Bottom".into(),
            _ => format!("layer {l}"),
        })
        .collect();
    if names.len() > 2 { "all layers".into() } else { names.join(" and ") }
}

/// The finding when two pieces of copper of different signals are closer than
/// the rules ask.
fn too_close(out: &mut Vec<Issue>, rules: &Rules, classes: &board::Clearances, a: &Copper, of_a: Option<&str>, b: &Copper, of_b: Option<&str>) -> bool {
    let need = required(rules, a, b).max(classes.between(of_a, of_b));
    let gap = a.shape.gap(&b.shape);
    if gap >= need - 1e-4 {
        return false;
    }
    let (kind, msg) = if gap <= 0.0 {
        ("Overlap", format!("{} overlaps {}", a.label, b.label))
    } else {
        ("Clearance", format!("{} is {} from {} (needs {})", a.label, md(gap), b.label, md(need)))
    };
    let at = centre(if a.kind == Kind::Wire { &b.shape } else { &a.shape });
    let found = pointed(out, kind, msg, at, a.shape.spot(&b.shape));
    // The more the limit is missed by, the larger the hatched place.
    found.r = if gap <= 0.0 { need.max(0.2) } else { (need - gap / 2.0).max(0.1) };
    found.obj = vec![a.obj, b.obj];
    if a.kind != Kind::Wire {
        found.obj.reverse();
    }
    // A trace at fault can be taken up and laid again.
    if a.kind == Kind::Wire || b.kind == Kind::Wire {
        found.fix = "ripup";
    }
    found.detail = format!("On {}", layers_of(a.layers & b.layers));
    true
}

fn apart(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), by: f64) -> bool {
    a.0 > b.2 + by || b.0 > a.2 + by || a.1 > b.3 + by || b.1 > a.3 + by
}

fn widest_clearance(brd: &Node, rules: &Rules) -> f64 {
    ["mdWireWire", "mdWirePad", "mdWireVia", "mdPadPad", "mdPadVia", "mdViaVia", "mdSmdPad", "mdSmdVia", "mdSmdSmd"]
        .iter()
        .fold(board::widest_class_clearance(brd), |m, k| m.max(rules.len(k)))
}

/// Copper too near the board's edge, or inside an area that forbids it.
fn out_of_bounds(out: &mut Vec<Issue>, brd: &Node, rules: &Rules, copper: &[Copper]) {
    let edge = rules.len("mdCopperDimension");
    let outline: Vec<Shape> = brd
        .list("plain")
        .iter()
        .filter(|w| w.tag == "wire" && w.i("layer") == 20)
        .flat_map(|w| {
            let (a, b) = ends(w);
            arc_points(a, b, w.f("curve")).windows(2).map(|s| Shape::capsule(s[0], s[1], 0.0)).collect::<Vec<_>>()
        })
        .collect();
    let boxes: Vec<_> = outline.iter().map(Shape::bbox).collect();
    let mut near_edge = HashSet::new();
    for c in copper {
        let b = c.shape.bbox();
        for (o, ob) in outline.iter().zip(&boxes) {
            let gap = if apart(b, *ob, edge) { edge } else { c.shape.gap(o) };
            if gap < edge - 1e-4 && near_edge.insert(c.obj) {
                let found = pointed(out, "Dimension", format!("{} is too close to the board edge", c.label), centre(&c.shape), c.shape.spot(o));
                found.r = (edge / 2.0).max(0.2);
                found.obj = vec![c.obj];
                found.fix = if c.kind == Kind::Wire { "ripup" } else { "" };
                found.detail = format!("{} from the edge (needs {}), on {}", md(gap), md(edge), layers_of(c.layers));
            }
        }
    }
    // Areas where copper or vias are forbidden.
    for r in brd.list("plain") {
        let layer = r.i("layer");
        if !(41..=43).contains(&layer) {
            continue;
        }
        let area = match r.tag.as_str() {
            "rectangle" => Shape {
                pts: vec![(r.f("x1"), r.f("y1")), (r.f("x2"), r.f("y1")), (r.f("x2"), r.f("y2")), (r.f("x1"), r.f("y2"))],
                r: 0.0,
            },
            "polygon" => Shape { pts: board::outline(r, &Place::default()), r: 0.0 },
            "circle" => Shape::disc((r.f("x"), r.f("y")), 2.0 * r.f("radius") + r.f("width")),
            _ => continue,
        };
        let within = area.bbox();
        for c in copper {
            let hit = match layer {
                41 => c.kind == Kind::Wire && c.layers & 1 != 0,
                42 => c.kind == Kind::Wire && c.layers & 0x8000 != 0,
                _ => c.kind == Kind::Via,
            };
            if hit && !apart(c.shape.bbox(), within, 0.0) && c.shape.gap(&area) <= 0.0 {
                let found = pointed(out, "Restrict", format!("{} is inside a restricted area", c.label), centre(&c.shape), c.shape.spot(&area));
                found.r = 0.3;
                found.obj = vec![c.obj];
                found.fix = if c.kind == Kind::Wire { "ripup" } else { "" };
                found.detail = format!("On {}", layers_of(c.layers));
            }
        }
    }
}

/// A trace thinner than the rules allow, hatched along its whole length.
fn thin(out: &mut Vec<Issue>, signal: &str, line: Vec<Pt>, width: f64, min: f64, obj: u64) {
    if width >= min - 1e-4 || line.len() < 2 {
        return;
    }
    let msg = format!("Trace of {signal} is {} wide (minimum {})", md(width), md(min));
    let half = (line.len() - 1) / 2;
    let middle = ((line[half].0 + line[line.len() - 1 - half].0) / 2.0, (line[half].1 + line[line.len() - 1 - half].1) / 2.0);
    let found = pointed(out, "Width", msg, line[0], middle);
    found.r = min / 2.0;
    found.line = line;
    found.obj = vec![obj];
    found.fix = "width";
}

/// The rules as they bear on copper that is being laid and is not yet part of
/// the board: width, drill, clearance to other signals, the edge and forbidden
/// areas. `copper` and `standing` are the board's as it is.
pub fn check_new(brd: &Node, copper: &[Copper], standing: &[Option<String>], signal: &str, new: &[Copper], wires: &[(Pt, Pt, f64)], vias: &[(Pt, f64)]) -> Vec<Issue> {
    let rules = Rules::of(Some(brd));
    let classes = board::Clearances::of(brd);
    let reach = widest_clearance(brd, &rules);
    let mut out = vec![];
    let boxes: Vec<_> = copper.iter().map(|c| c.shape.bbox()).collect();
    let mut seen = HashSet::new();
    for (k, n) in new.iter().enumerate() {
        let own = n.shape.bbox();
        for (i, b) in copper.iter().enumerate() {
            let of_b = standing[i].as_deref();
            if apart(own, boxes[i], reach) || n.layers & b.layers == 0 || of_b == Some(signal) || seen.contains(&(k, b.obj)) {
                continue;
            }
            if too_close(&mut out, &rules, &classes, n, Some(signal), b, of_b) {
                seen.insert((k, b.obj));
            }
        }
    }
    for &(a, b, width) in wires {
        thin(&mut out, signal, vec![a, b], width, rules.len("msWidth"), 0);
    }
    let smallest = rules.len("msDrill");
    for &(at, drill) in vias {
        if drill < smallest - 1e-4 {
            let msg = format!("Drill of via of {signal} is {} (minimum {})", md(drill), md(smallest));
            pointed(&mut out, "Drill Size", msg, at, at).r = smallest / 2.0;
        }
    }
    out_of_bounds(&mut out, brd, &rules, new);
    out
}

/// Marks the findings the drawing lists as accepted.
pub fn approvals(body: &Node, mut issues: Vec<Issue>) -> Vec<Issue> {
    let accepted: HashSet<&str> = body.list("errors").iter().map(|a| a.s("hash")).collect();
    for i in &mut issues {
        i.approved = accepted.contains(i.hash.as_str());
    }
    issues
}

struct NetInfo {
    pins: Vec<(String, String, String, Pt, usize)>, // part, pin, direction, position, sheet
    segments: Vec<(usize, Pt, bool)>,               // sheet, a point, has label or supply pin
}

pub fn erc(sch: &Node) -> Vec<Issue> {
    let mut out = vec![];
    let mut connected: HashMap<(String, String, String), String> = HashMap::new();
    let mut nets: BTreeMap<String, NetInfo> = BTreeMap::new();
    let mut placed: HashSet<(String, String)> = HashSet::new();
    for (si, sheet) in sch.list("sheets").iter().enumerate() {
        let pins = sheet_pins(sch, sheet);
        let pin_map: HashMap<(&str, &str, &str), &PinAt> =
            pins.iter().map(|p| ((p.part.as_str(), p.gate.as_str(), p.pin.s("name")), p)).collect();
        for i in sheet.list("instances") {
            placed.insert((i.s("part").into(), i.s("gate").into()));
        }
        let mut wire_ends: Vec<(Pt, String)> = vec![];
        for net in sheet.list("nets") {
            let name = net.s("name").to_string();
            let info = nets.entry(name.clone()).or_insert_with(|| NetInfo { pins: vec![], segments: vec![] });
            for seg in &net.children {
                let mut visual = seg.children.iter().any(|c| c.tag == "label" || c.tag == "portref");
                let mut point = (0.0, 0.0);
                for c in &seg.children {
                    if c.tag == "wire" {
                        let (a, b) = ends(c);
                        point = a;
                        wire_ends.push((a, name.clone()));
                        wire_ends.push((b, name.clone()));
                    } else if c.tag == "pinref" {
                        let k = (c.s("part"), c.s("gate"), c.s("pin"));
                        connected.insert((k.0.into(), k.1.into(), k.2.into()), name.clone());
                        if let Some(p) = pin_map.get(&k) {
                            visual |= p.pin.s("direction") == "sup";
                            info.pins.push((k.0.into(), k.2.into(), p.pin.s("direction").into(), p.at, si));
                        }
                    }
                }
                info.segments.push((si, point, visual));
            }
        }
        // Wire ends that almost meet something.
        let mut seen = HashSet::new();
        for (i, (p, n)) in wire_ends.iter().enumerate() {
            for (q, m) in &wire_ends[i + 1..] {
                let d = dist(*p, *q);
                if d > 0.001 && d < 0.6 && seen.insert((key(*p), key(*q))) {
                    let msg = if n == m {
                        format!("Close but unconnected wires in net {n}")
                    } else {
                        format!("Close but unconnected wires in nets {n} and {m}")
                    };
                    issue(&mut out, "warning", "Close wires", msg, *p, si);
                }
            }
        }
        for p in &pins {
            let k = (p.part.clone(), p.gate.clone(), p.pin.s("name").to_string());
            if connected.contains_key(&k) {
                continue;
            }
            let dir = p.pin.s("direction");
            let name = pin_label(p.pin.s("name"));
            match dir {
                "sup" => issue(&mut out, "error", "Supply", format!("SUPPLY pin {} without net", p.part), p.at, si),
                "nc" | "pwr" => {}
                "in" => issue(&mut out, "error", "Unconnected", format!("Unconnected INPUT pin {} {name}", p.part), p.at, si),
                _ => issue(&mut out, "warning", "Unconnected", format!("Unconnected pin {} {name}", p.part), p.at, si),
            }
        }
    }
    let supplies: HashSet<String> = nets
        .iter()
        .filter(|(_, n)| n.pins.iter().any(|p| p.2 == "sup"))
        .map(|(name, _)| name.clone())
        .collect();
    for (name, n) in &nets {
        let real: Vec<_> = n.pins.iter().filter(|p| p.2 != "sup").collect();
        let at = n.segments.first().map(|s| (s.1, s.0)).unwrap_or(((0.0, 0.0), 0));
        if real.len() + n.pins.iter().filter(|p| p.2 == "sup").count() < 2 {
            issue(&mut out, "warning", "One pin", format!("Only one pin on net {name}"), at.0, at.1);
        }
        let outputs: Vec<_> = real.iter().filter(|p| p.2 == "out").collect();
        if outputs.len() > 1 {
            issue(&mut out, "error", "Outputs", format!("More than one OUTPUT pin on net {name}"), outputs[1].3, outputs[1].4);
        }
        if !outputs.is_empty() && supplies.contains(name) {
            issue(&mut out, "error", "Outputs", format!("OUTPUT and SUPPLY pins mixed on net {name}"), outputs[0].3, outputs[0].4);
        }
        for p in real.iter().filter(|p| p.2 == "pwr") {
            let pin = pin_label(&p.1);
            if pin != name {
                issue(&mut out, "warning", "Power", format!("POWER pin {} {pin} connected to {name}", p.0), p.3, p.4);
            }
            if !supplies.contains(name) {
                issue(&mut out, "warning", "Power", format!("No SUPPLY for POWER pin {} {pin}", p.0), p.3, p.4);
            }
        }
        if n.segments.len() > 1 {
            for s in n.segments.iter().filter(|s| !s.2) {
                issue(
                    &mut out,
                    "warning",
                    "Hidden link",
                    format!("Segment of net {name} has no visual connection (like Label, Bus or Supply pin) to other segments of the same net"),
                    s.1,
                    s.0,
                );
            }
        }
    }
    for part in sch.list("parts") {
        let Some(info) = PartInfo::of(sch, part) else {
            issue(&mut out, "error", "Library", format!("Part {} refers to a library entry that is missing", part.s("name")), (0.0, 0.0), 0);
            continue;
        };
        if info.deviceset.s("uservalue") == "yes" && info.value().is_empty() {
            let at = sch
                .list("sheets")
                .iter()
                .enumerate()
                .find_map(|(i, s)| {
                    s.list("instances").iter().find(|x| x.s("part") == part.s("name")).map(|x| ((x.f("x"), x.f("y")), i))
                })
                .unwrap_or_default();
            issue(&mut out, "warning", "Value", format!("Part {} has no value", part.s("name")), at.0, at.1);
        }
        for gate in info.deviceset.list("gates") {
            if placed.contains(&(part.s("name").to_string(), gate.s("name").to_string())) {
                continue;
            }
            let Some(sym) = info.symbol(gate.s("name")) else { continue };
            for pin in sym.children.iter().filter(|c| c.tag == "pin" && c.s("direction") == "in") {
                issue(
                    &mut out,
                    "error",
                    "Unused gate",
                    format!("Part {} has uninvoked gate {} with unconnected input pin {}", part.s("name"), gate.s("name"), pin_label(pin.s("name"))),
                    (0.0, 0.0),
                    0,
                );
            }
        }
    }
    out
}

struct Buckets {
    size: f64,
    map: HashMap<(i64, i64), Vec<usize>>,
}

impl Buckets {
    fn cells(&self, b: (f64, f64, f64, f64), grow: f64) -> Vec<(i64, i64)> {
        let c = |v: f64| (v / self.size).floor() as i64;
        let mut out = vec![];
        for x in c(b.0 - grow)..=c(b.2 + grow) {
            for y in c(b.1 - grow)..=c(b.3 + grow) {
                out.push((x, y));
            }
        }
        out
    }
}

fn required(rules: &Rules, a: &Copper, b: &Copper) -> f64 {
    use Kind::*;
    let k = match (a.kind, b.kind) {
        (Pad, Pad) => "mdPadPad",
        (Smd, Smd) => "mdSmdSmd",
        (Via, Via) => "mdViaVia",
        (Pad, Via) | (Via, Pad) => "mdPadVia",
        (Smd, Via) | (Via, Smd) => "mdSmdVia",
        (Smd, Pad) | (Pad, Smd) => "mdSmdPad",
        (Pad, _) | (_, Pad) => "mdWirePad",
        (Via, _) | (_, Via) => "mdWireVia",
        _ => "mdWireWire",
    };
    rules.len(k)
}

fn centre(s: &Shape) -> Pt {
    let b = s.bbox();
    ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0)
}

/// The signal each piece of copper is at. Copper drawn in a footprint that
/// touches the pads of one signal, directly or through more of the drawing,
/// is part of that pad's shape and so of that signal.
pub fn standing_signals(copper: &[Copper]) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = copper.iter().map(|c| c.signal.clone()).collect();
    let mut owners: BTreeMap<u64, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for (i, c) in copper.iter().enumerate() {
        match c.kind {
            Kind::Plain if c.owner != 0 => owners.entry(c.owner).or_default().0.push(i),
            Kind::Pad | Kind::Smd if c.owner != 0 => owners.entry(c.owner).or_default().1.push(i),
            _ => {}
        }
    }
    // Footprints can draw thousands of lines: their boxes are compared first.
    let boxes: Vec<_> = copper.iter().map(|c| c.shape.bbox()).collect();
    let touch = |a: usize, b: usize| {
        copper[a].layers & copper[b].layers != 0 && !apart(boxes[a], boxes[b], 0.0) && copper[a].shape.gap(&copper[b].shape) <= 0.0
    };
    for (mut left, pads) in owners.into_values() {
        while let Some(first) = left.pop() {
            let mut joined = vec![first];
            let mut next = 0;
            while next < joined.len() {
                let at = joined[next];
                let (more, rest): (Vec<usize>, Vec<usize>) = left.iter().partition(|&&i| touch(at, i));
                joined.extend(more);
                left = rest;
                next += 1;
            }
            let signals: HashSet<&String> = pads
                .iter()
                .filter(|&&p| joined.iter().any(|&i| touch(i, p)))
                .filter_map(|&p| copper[p].signal.as_ref())
                .collect();
            // Two signals joined by the drawing would be a short, and stays one.
            if signals.len() == 1 {
                let signal = signals.into_iter().next().cloned();
                for i in joined {
                    out[i] = signal.clone();
                }
            }
        }
    }
    out
}

pub fn drc(brd: &Node) -> Vec<Issue> {
    let rules = Rules::of(Some(brd));
    let copper = board::copper(brd, &rules);
    let mut out = vec![];
    let classes = board::Clearances::of(brd);
    let boxes: Vec<_> = copper.iter().map(|c| c.shape.bbox()).collect();

    let mut grid = Buckets { size: 2.54, map: HashMap::new() };
    for (i, c) in copper.iter().enumerate() {
        for cell in grid.cells(c.shape.bbox(), 0.0) {
            grid.map.entry(cell).or_default().push(i);
        }
    }
    let max_clear = widest_clearance(brd, &rules);
    let signals = standing_signals(&copper);
    let mut seen: HashSet<(u64, u64)> = HashSet::new();
    for (i, a) in copper.iter().enumerate() {
        let mut near: Vec<usize> = grid
            .cells(boxes[i], max_clear)
            .iter()
            .filter_map(|c| grid.map.get(c))
            .flatten()
            .copied()
            .filter(|&j| j > i)
            .collect();
        near.sort_unstable();
        near.dedup();
        for j in near {
            let b = &copper[j];
            let (of_a, of_b) = (signals[i].as_deref(), signals[j].as_deref());
            if a.layers & b.layers == 0 || (of_a.is_some() && of_a == of_b) || apart(boxes[i], boxes[j], max_clear) {
                continue;
            }
            // Pads of one footprint are the library's business unless both carry signals.
            if a.owner != 0 && a.owner == b.owner && (of_a.is_none() || of_b.is_none()) {
                continue;
            }
            if a.kind == Kind::Plain && b.kind == Kind::Plain {
                continue;
            }
            let pair = (a.obj.min(b.obj), a.obj.max(b.obj));
            if !seen.contains(&pair) && too_close(&mut out, &rules, &classes, a, of_a, b, of_b) {
                seen.insert(pair);
            }
        }
    }
    let min_width = rules.len("msWidth");
    let min_drill = rules.len("msDrill");
    // Where, how wide, whose, and the via to widen if it is one.
    let mut drills: Vec<(Pt, f64, String, u64)> = vec![];
    for s in brd.list("signals") {
        for c in &s.children {
            if c.tag == "wire" && (1..=16).contains(&c.i("layer")) {
                let (a, b) = ends(c);
                thin(&mut out, s.s("name"), arc_points(a, b, c.f("curve")), c.f("width"), min_width, c.id);
            }
            if c.tag == "via" {
                drills.push(((c.f("x"), c.f("y")), c.f("drill"), format!("via of {}", s.s("name")), c.id));
            }
        }
    }
    for e in brd.list("elements") {
        if let Some(p) = board::package(brd, e) {
            let place = place_of(e);
            for c in p.children.iter().filter(|c| c.tag == "pad" || c.tag == "hole") {
                // A footprint's plain holes have no name of their own.
                let which = if c.s("name").is_empty() { "hole" } else { c.s("name") };
                drills.push((place.pt((c.f("x"), c.f("y"))), c.f("drill"), format!("{} {which}", e.s("name")), 0));
            }
        }
    }
    for h in brd.list("plain").iter().filter(|h| h.tag == "hole") {
        drills.push(((h.f("x"), h.f("y")), h.f("drill"), "board hole".into(), 0));
    }
    drills.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
    for (i, a) in drills.iter().enumerate() {
        if a.1 < min_drill - 1e-4 {
            let msg = format!("Drill of {} is {} (minimum {})", a.2, md(a.1), md(min_drill));
            let found = pointed(&mut out, "Drill Size", msg, a.0, a.0);
            found.r = min_drill / 2.0;
            if a.3 != 0 {
                found.obj = vec![a.3];
                found.fix = "drill";
            }
        }
        for b in drills[i + 1..].iter().take_while(|b| b.0 .0 - a.0 .0 < 10.0) {
            let gap = dist(a.0, b.0) - (a.1 + b.1) / 2.0;
            if gap < rules.len("mdDrill") - 1e-4 {
                let between = ((a.0 .0 + b.0 .0) / 2.0, (a.0 .1 + b.0 .1) / 2.0);
                let found = pointed(&mut out, "Drill Distance", format!("Drills of {} and {} are too close", a.2, b.2), a.0, between);
                found.r = (rules.len("mdDrill") / 2.0).max(0.2);
                found.detail = format!("{} apart (needs {})", md(gap.max(0.0)), md(rules.len("mdDrill")));
            }
        }
    }
    out_of_bounds(&mut out, brd, &rules, &copper);
    // Still to route.
    let pours = pour::with(brd, &rules, &copper);
    for (a, b, layer, at) in pour::clashes(brd, &rules, &pours) {
        let msg = format!("Polygons of {a} and {b} overlap on layer {layer} with the same rank; give one a higher rank number");
        pointed(&mut out, "Overlap", msg, at, at).r = 0.5;
    }
    let mut members: Vec<_> = rats::by_signal(&copper).into_iter().collect();
    members.sort();
    for (name, m) in members {
        let p: Vec<_> = pours.iter().filter(|p| p.signal == name).collect();
        let groups = rats::clusters(&copper, &m, &p);
        for (a, b, i, j) in rats::spanning(&copper, &groups) {
            let who = |g: &Vec<usize>| rats::pads_of(&copper, g).into_iter().next().unwrap_or_else(|| "a trace".into());
            let msg = format!("{name}: {} and {} are not connected yet", who(&groups[i]), who(&groups[j]));
            issue(&mut out, "warning", "Airwire", msg, a, 0);
            if let Some(found) = out.last_mut() {
                found.to = Some(b);
                found.fix = "route";
            }
        }
    }
    // A trace of several pieces over one pad is one finding, not several.
    let mut said = HashSet::new();
    out.retain(|i| said.insert(i.hash.clone()));
    out
}
