//! Board geometry: where pads are, what copper exists and how polygons pour.

use crate::geom::*;
use crate::model::*;
use crate::xml::Node;
use std::collections::HashMap;

pub fn flip_layer(l: u16) -> u16 {
    match l {
        1..=16 => 17 - l,
        21 => 22, 22 => 21, 23 => 24, 24 => 23, 25 => 26, 26 => 25, 27 => 28, 28 => 27,
        29 => 30, 30 => 29, 31 => 32, 32 => 31, 33 => 34, 34 => 33, 35 => 36, 36 => 35,
        37 => 38, 38 => 37, 39 => 40, 40 => 39, 41 => 42, 42 => 41, 51 => 52, 52 => 51,
        o => o,
    }
}

pub fn element_lib<'a>(brd: &'a Node, e: &Node) -> Option<&'a Node> {
    lib(brd, e.s("library"), e.s("library_urn"))
}

pub fn package<'a>(brd: &'a Node, e: &Node) -> Option<&'a Node> {
    element_lib(brd, e)?.named("packages", e.s("package"))
}

/// The copper outline of a through-hole pad.
pub fn pad_shape(pad: &Node, place: &Place, rules: &Rules) -> Shape {
    let d = rules.pad_diameter(pad);
    let at = place.pt((pad.f("x"), pad.f("y")));
    let p = place.then(pad.f("x"), pad.f("y"), Rot::parse(pad.s("rot")));
    let h = d / 2.0;
    match pad.s("shape") {
        "square" => Shape { pts: [(-h, -h), (h, -h), (h, h), (-h, h)].iter().map(|q| p.pt(*q)).collect(), r: 0.0 },
        "octagon" => {
            let k = h * (std::f64::consts::PI / 8.0).tan();
            Shape {
                pts: [(h, k), (k, h), (-k, h), (-h, k), (-h, -k), (-k, -h), (k, -h), (h, -k)]
                    .iter()
                    .map(|q| p.pt(*q))
                    .collect(),
                r: 0.0,
            }
        }
        "long" => {
            let e = d * rules.num("psElongationLong") / 100.0 / 2.0;
            Shape::capsule(p.pt((-e, 0.0)), p.pt((e, 0.0)), d)
        }
        "offset" => {
            let e = d * rules.num("psElongationOffset") / 100.0;
            Shape::capsule(at, p.pt((e, 0.0)), d)
        }
        _ => Shape::disc(at, d),
    }
}

pub fn smd_shape(smd: &Node, place: &Place, grow: f64, rules: &Rules) -> Shape {
    let p = place.then(smd.f("x"), smd.f("y"), Rot::parse(smd.s("rot")));
    let (hx, hy) = (smd.f("dx") / 2.0, smd.f("dy") / 2.0);
    let r = hx.min(hy) * rules.smd_roundness(smd);
    let (ix, iy) = (hx - r, hy - r);
    let pts: Vec<Pt> = [(-ix, -iy), (ix, -iy), (ix, iy), (-ix, iy)].iter().map(|q| p.pt(*q)).collect();
    let pts = if ix < 1e-9 && iy < 1e-9 {
        vec![pts[0]]
    } else if ix < 1e-9 || iy < 1e-9 {
        vec![pts[0], pts[2]]
    } else {
        pts
    };
    Shape { pts, r: r + grow }
}

pub fn via_shape(v: &Node, rules: &Rules) -> Shape {
    let at = (v.f("x"), v.f("y"));
    let d = rules.via_diameter(v);
    match v.s("shape") {
        "square" => {
            let h = d / 2.0;
            Shape { pts: vec![(at.0 - h, at.1 - h), (at.0 + h, at.1 - h), (at.0 + h, at.1 + h), (at.0 - h, at.1 + h)], r: 0.0 }
        }
        _ => Shape::disc(at, d),
    }
}

/// The first and last copper layer a via joins ("1-16" goes right through).
pub fn via_span(v: &Node) -> (u16, u16) {
    let mut n = v.s("extent").split('-').filter_map(|n| n.trim().parse::<u16>().ok()).filter(|l| (1..=16).contains(l));
    match (n.next(), n.next()) {
        (Some(a), Some(b)) => (a.min(b), a.max(b)),
        _ => (1, 16),
    }
}

/// Polygon outline with curved edges expanded.
pub fn outline(poly: &Node, place: &Place) -> Vec<Pt> {
    let v: Vec<&Node> = poly.children.iter().filter(|c| c.tag == "vertex").collect();
    let mut out = vec![];
    for i in 0..v.len() {
        let a = (v[i].f("x"), v[i].f("y"));
        let n = v[(i + 1) % v.len()];
        let mut seg = arc_points(a, (n.f("x"), n.f("y")), v[i].f("curve"));
        seg.pop();
        out.extend(seg.iter().map(|p| place.pt(*p)));
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Pad,
    Smd,
    Wire,
    Via,
    Plain,
}

pub const ALL_COPPER: u32 = 0xFFFF;

pub fn layer_bit(l: u16) -> u32 {
    if (1..=16).contains(&l) {
        1 << (l - 1)
    } else {
        0
    }
}

#[derive(Clone, Debug)]
pub struct Copper {
    pub shape: Shape,
    pub layers: u32,
    /// Signal name; None for copper that belongs to no signal.
    pub signal: Option<String>,
    pub kind: Kind,
    pub obj: u64,
    /// Element id for pads and SMDs.
    pub owner: u64,
    pub anchors: Vec<Pt>,
    pub thermals: bool,
    /// Natural width of a thermal spoke to it.
    pub spoke: f64,
    pub label: String,
}

impl Copper {
    /// Copper of a signal that is not on the board yet.
    pub fn new(kind: Kind, shape: Shape, layers: u32, signal: &str, label: String) -> Copper {
        Copper { shape, layers, signal: Some(signal.into()), kind, obj: 0, owner: 0, anchors: vec![], thermals: false, spoke: 0.0, label }
    }
}

/// (element name, pad name) -> signal name
pub fn contacts(brd: &Node) -> HashMap<(String, String), String> {
    let mut m = HashMap::new();
    for s in brd.list("signals") {
        for c in s.children.iter().filter(|c| c.tag == "contactref") {
            m.insert((c.s("element").to_string(), c.s("pad").to_string()), s.s("name").to_string());
        }
    }
    m
}

pub fn copper(brd: &Node, rules: &Rules) -> Vec<Copper> {
    let con = contacts(brd);
    let mut out = vec![];
    for e in brd.list("elements") {
        let Some(pkg) = package(brd, e) else { continue };
        let place = place_of(e);
        for c in &pkg.children {
            let signal = con.get(&(e.s("name").to_string(), c.s("name").to_string())).cloned();
            let label = format!("{} pad {}", e.s("name"), c.s("name"));
            match c.tag.as_str() {
                "pad" => out.push(Copper {
                    shape: pad_shape(c, &place, rules),
                    layers: ALL_COPPER,
                    signal,
                    kind: Kind::Pad,
                    obj: e.id,
                    owner: e.id,
                    anchors: vec![place.pt((c.f("x"), c.f("y")))],
                    thermals: c.s("thermals") != "no",
                    spoke: c.f("drill") / 2.0,
                    label,
                }),
                "smd" => {
                    let l = c.i("layer") as u16;
                    let l = if place.rot.mirror { flip_layer(l) } else { l };
                    out.push(Copper {
                        shape: smd_shape(c, &place, 0.0, rules),
                        layers: layer_bit(l),
                        signal,
                        kind: Kind::Smd,
                        obj: e.id,
                        owner: e.id,
                        anchors: vec![place.pt((c.f("x"), c.f("y")))],
                        thermals: c.s("thermals") != "no",
                        spoke: c.f("dx").min(c.f("dy")) / 2.0,
                        label,
                    })
                }
                _ => {}
            }
        }
    }
    for s in brd.list("signals") {
        let name = s.s("name").to_string();
        for w in &s.children {
            if w.tag == "wire" {
                let l = w.i("layer") as u16;
                if layer_bit(l) == 0 {
                    continue;
                }
                let (a, b) = ends(w);
                let pts = arc_points(a, b, w.f("curve"));
                for seg in pts.windows(2) {
                    out.push(Copper {
                        shape: Shape::capsule(seg[0], seg[1], w.f("width")),
                        layers: layer_bit(l),
                        signal: Some(name.clone()),
                        kind: Kind::Wire,
                        obj: w.id,
                        owner: 0,
                        anchors: vec![seg[0], seg[1]],
                        thermals: false,
                        spoke: 0.0,
                        label: format!("trace of {name}"),
                    });
                }
            } else if w.tag == "via" {
                let (from, to) = via_span(w);
                out.push(Copper {
                    shape: via_shape(w, rules),
                    layers: (from..=to).fold(0, |m, l| m | layer_bit(l)),
                    signal: Some(name.clone()),
                    kind: Kind::Via,
                    obj: w.id,
                    owner: 0,
                    anchors: vec![(w.f("x"), w.f("y"))],
                    thermals: false,
                    spoke: w.f("drill") / 2.0,
                    label: format!("via of {name}"),
                });
            }
        }
    }
    for d in drawings(brd) {
        if d.cutout || layer_bit(d.layer) == 0 {
            continue;
        }
        out.push(Copper {
            shape: d.shape,
            layers: layer_bit(d.layer),
            signal: None,
            kind: Kind::Plain,
            obj: d.obj,
            owner: d.owner,
            anchors: vec![],
            thermals: false,
            spoke: 0.0,
            label: d.label,
        });
    }
    out
}

/// Something drawn on a copper, outline or restrict layer that belongs to no
/// signal: lettering, shapes and lines, on the board or inside a footprint.
pub struct Drawing {
    pub layer: u16,
    pub obj: u64,
    /// The element whose footprint holds it, or 0.
    pub owner: u64,
    pub shape: Shape,
    /// A cutout polygon: it removes poured copper instead of being copper.
    pub cutout: bool,
    pub label: String,
}

pub fn drawings(brd: &Node) -> Vec<Drawing> {
    let mut out = vec![];
    let attribute = |v: &str| brd.named("attributes", v).map(|a| a.s("value").to_string());
    for n in brd.list("plain") {
        draw_into(&mut out, n, n.id, 0, &Place::default(), false, &attribute, "copper drawing");
    }
    for e in brd.list("elements") {
        let Some(pkg) = package(brd, e) else { continue };
        let place = place_of(e);
        let smashed = e.s("smashed") == "yes";
        let vars = |v: &str| match v {
            "NAME" => Some(if smashed { String::new() } else { e.s("name").to_string() }),
            "VALUE" => Some(if smashed { String::new() } else { e.s("value").to_string() }),
            o => attribute(o),
        };
        let label = format!("copper drawing of {}", e.s("name"));
        for n in pkg.children.iter().filter(|n| !matches!(n.tag.as_str(), "pad" | "smd" | "hole")) {
            draw_into(&mut out, n, e.id, e.id, &place, place.rot.mirror, &vars, &label);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_into(out: &mut Vec<Drawing>, n: &Node, obj: u64, owner: u64, place: &Place, flip: bool, vars: &dyn Fn(&str) -> Option<String>, label: &str) {
    if n.tag == "hole" {
        return;
    }
    let layer = n.i("layer") as u16;
    let layer = if flip { flip_layer(layer) } else { layer };
    if !matches!(layer, 1..=16 | 20 | 41 | 42) {
        return;
    }
    let mut add = |shape: Shape, cutout: bool| out.push(Drawing { layer, obj, owner, shape, cutout, label: label.into() });
    if n.tag == "polygon" {
        add(Shape { pts: outline(n, place), r: n.f("width") / 2.0 }, n.s("pour") == "cutout");
        return;
    }
    let mut scene = crate::scene::Scene::default();
    crate::scene::drawn(&mut scene, n, obj, place, flip, vars);
    for p in &scene.prims {
        let pts: Vec<Pt> = p.p.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        match p.k {
            "p" => add(Shape { pts, r: p.w / 2.0 }, false),
            // A line of no width leaves no copper; the outline still counts.
            "l" | "t" if p.w > 0.0 || !matches!(layer, 1..=16) => {
                for s in pts.windows(2) {
                    add(Shape::capsule(s[0], s[1], p.w), false);
                }
            }
            _ => {}
        }
    }
}

/// Holes without copper, on the board and in footprints: centre and drill.
pub fn holes(brd: &Node) -> Vec<(Pt, f64)> {
    let mut out: Vec<(Pt, f64)> = brd.list("plain").iter().filter(|h| h.tag == "hole").map(|h| ((h.f("x"), h.f("y")), h.f("drill"))).collect();
    for e in brd.list("elements") {
        let Some(pkg) = package(brd, e) else { continue };
        let place = place_of(e);
        out.extend(pkg.children.iter().filter(|c| c.tag == "hole").map(|h| (place.pt((h.f("x"), h.f("y"))), h.f("drill"))));
    }
    out
}

/// The clearance the net classes ask between copper of two signals, `None` for
/// copper of no signal. It is a table: each class stores its clearance to
/// itself and to the lower-numbered classes. A class's clearance to itself is
/// also kept against everything else.
pub fn class_clearance(brd: &Node, a: Option<&str>, b: Option<&str>) -> f64 {
    let class = |s: Option<&str>| s.and_then(|name| brd.named("signals", name)).map(|s| s.i("class"));
    let entry = |of, to| {
        brd.list("classes")
            .iter()
            .find(|c| c.i("number") == of)
            .and_then(|c| c.children.iter().find(|x| x.tag == "clearance" && x.i("class") == to))
            .map_or(0.0, |x| x.f("value"))
    };
    let (a, b) = (class(a), class(b));
    let own = a.map_or(0.0, |a| entry(a, a)).max(b.map_or(0.0, |b| entry(b, b)));
    match (a, b) {
        (Some(a), Some(b)) => own.max(entry(a.max(b), a.min(b))),
        _ => own,
    }
}

/// [`class_clearance`] with the board's signals and classes looked up once,
/// for checking very many pairs.
pub struct Clearances<'a> {
    of: HashMap<&'a str, i64>,
    table: HashMap<(i64, i64), f64>,
}

impl<'a> Clearances<'a> {
    pub fn of(brd: &'a Node) -> Clearances<'a> {
        let of = brd.list("signals").iter().map(|s| (s.s("name"), s.i("class"))).collect();
        let mut table = HashMap::new();
        for c in brd.list("classes") {
            for x in c.children.iter().filter(|x| x.tag == "clearance") {
                table.entry((c.i("number"), x.i("class"))).or_insert_with(|| x.f("value"));
            }
        }
        Clearances { of, table }
    }

    pub fn between(&self, a: Option<&str>, b: Option<&str>) -> f64 {
        let class = |s: Option<&str>| s.and_then(|name| self.of.get(name).copied());
        let entry = |of, to| self.table.get(&(of, to)).copied().unwrap_or(0.0);
        let (a, b) = (class(a), class(b));
        let own = a.map_or(0.0, |a| entry(a, a)).max(b.map_or(0.0, |b| entry(b, b)));
        match (a, b) {
            (Some(a), Some(b)) => own.max(entry(a.max(b), a.min(b))),
            _ => own,
        }
    }
}

/// The largest clearance any net class asks.
pub fn widest_class_clearance(brd: &Node) -> f64 {
    brd.list("classes").iter().flat_map(|c| &c.children).filter(|x| x.tag == "clearance").map(|x| x.f("value")).fold(0.0, f64::max)
}

/// The copper layers of this board: those in its layer setup, plus any that
/// already carry traces or polygons.
pub fn copper_layers(brd: &Node) -> Vec<u16> {
    let mut out = vec![1];
    let rules = Rules::of(Some(brd));
    out.extend(rules.text("layerSetup").split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u16>().ok()));
    out.extend(brd.list("signals").iter().flat_map(|s| &s.children).filter_map(|c| c.get("layer")?.parse::<u16>().ok()));
    out.retain(|l| (1..=16).contains(l));
    out.sort_unstable();
    out.dedup();
    out
}

/// Bounding box of a package's drawn parts, in its own coordinates.
pub fn package_box(pkg: &Node, rules: &Rules) -> (f64, f64, f64, f64) {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut take = |s: Shape| {
        let x = s.bbox();
        b = (b.0.min(x.0), b.1.min(x.1), b.2.max(x.2), b.3.max(x.3));
    };
    let zero = Place::default();
    for c in &pkg.children {
        match c.tag.as_str() {
            "pad" => take(pad_shape(c, &zero, rules)),
            "smd" => take(smd_shape(c, &zero, 0.0, &rules)),
            "wire" => {
                let (p, q) = ends(c);
                take(Shape::capsule(p, q, c.f("width")))
            }
            "circle" => take(Shape::disc((c.f("x"), c.f("y")), 2.0 * c.f("radius"))),
            "hole" => take(Shape::disc((c.f("x"), c.f("y")), c.f("drill"))),
            _ => {}
        }
    }
    if b.0 > b.2 {
        (-1.0, -1.0, 1.0, 1.0)
    } else {
        b
    }
}
