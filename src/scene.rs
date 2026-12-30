//! Turns a document into a flat list of things to draw. The window only draws
//! this list; hit testing uses the same geometry.

use crate::board::{self, flip_layer};
use crate::font;
use crate::geom::*;
use crate::model::*;
use crate::pour;
use crate::xml::Node;
use serde::Serialize;
use std::collections::HashMap;

/// k: "l" stroked path, "p" filled outline, "t" text stroke, "h" drill hole,
/// "g" poured polygon, "e" the border of a filled polygon (not printed).
#[derive(Serialize, Clone, Debug)]
pub struct Prim {
    pub k: &'static str,
    pub l: u16,
    pub o: u64,
    pub w: f64,
    pub p: Vec<f64>,
    /// The copper of a poured polygon: outer rings and holes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rings: Vec<Vec<f64>>,
}

#[derive(Serialize, Default)]
pub struct Scene {
    pub prims: Vec<Prim>,
    /// Object id -> (minx, miny, maxx, maxy) for parts, elements and frames.
    pub boxes: Vec<(u64, f64, f64, f64, f64)>,
    /// Pin connection points of a schematic sheet.
    pub pins: Vec<Pt>,
    /// Where airwires can end on a board: (element or via id, x, y).
    pub anchors: Vec<(u64, f64, f64)>,
    /// Schematics keep lettering on mirrored parts readable, as the original's
    /// printouts do; only boards show it backwards.
    #[serde(skip)]
    pub readable: bool,
}

fn flat(pts: &[Pt]) -> Vec<f64> {
    pts.iter().flat_map(|p| [(p.0 * 1e4).round() / 1e4, (p.1 * 1e4).round() / 1e4]).collect()
}

fn layer_of(n: &Node) -> u16 {
    n.i("layer") as u16
}

impl Scene {
    fn push(&mut self, k: &'static str, l: u16, o: u64, w: f64, p: Vec<f64>) {
        self.prims.push(Prim { k, l, o, w, p, rings: vec![] });
    }
    pub fn line(&mut self, l: u16, o: u64, w: f64, pts: &[Pt]) {
        self.push("l", l, o, w, flat(pts));
    }
    pub fn fill(&mut self, l: u16, o: u64, pts: &[Pt]) {
        self.push("p", l, o, 0.0, flat(pts));
    }
    fn anchor(&mut self, o: u64, p: Pt) {
        let r = flat(&[p]);
        self.anchors.push((o, r[0], r[1]));
    }
    pub fn shape(&mut self, l: u16, o: u64, s: &Shape) {
        match s.pts.len() {
            1 => self.push("l", l, o, 2.0 * s.r, flat(&[s.pts[0], s.pts[0]])),
            2 => self.push("l", l, o, 2.0 * s.r, flat(&s.pts)),
            _ => self.push("p", l, o, 2.0 * s.r, flat(&s.pts)),
        }
    }
    pub fn hole(&mut self, o: u64, at: Pt, d: f64) {
        self.push("h", 45, o, d, flat(&[at]));
    }
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, l: u16, o: u64, text: &str, size: f64, ratio: f64, align: &str, place: Place, distance: f64) {
        if text.is_empty() {
            return;
        }
        let w = (size * ratio / 100.0).max(0.02);
        let (mut place, mut align) = (place, align.to_string());
        if self.readable && place.rot.mirror {
            place.rot = Rot { angle: (-place.rot.angle).rem_euclid(360.0), mirror: false, spin: place.rot.spin };
            align = match align.split_once('-') {
                Some((v, "left")) => format!("{v}-right"),
                Some((v, "right")) => format!("{v}-left"),
                None if align == "center" => align,
                None => "bottom-right".into(),
                _ => align,
            };
        }
        for s in font::layout(text, size, &align, place, distance, w) {
            self.push("t", l, o, w, flat(&s));
        }
    }
}

/// A <text>, <label> or smashed <attribute> node.
fn text_node(sc: &mut Scene, n: &Node, text: &str, o: u64, layer: u16, place: Place) {
    sc.text(
        layer,
        o,
        text,
        n.fd("size", 1.778),
        n.fd("ratio", 8.0),
        n.get("align").unwrap_or("bottom-left"),
        place,
        n.fd("distance", 50.0),
    );
}

/// Draws a primitive found in a symbol, package or drawing's plain list.
/// `flip` swaps top and bottom layers for mirrored board elements.
pub fn drawn(sc: &mut Scene, n: &Node, o: u64, place: &Place, flip: bool, vars: &dyn Fn(&str) -> Option<String>) {
    let lay = |l: u16| if flip { flip_layer(l) } else { l };
    let layer = lay(layer_of(n));
    match n.tag.as_str() {
        "wire" => {
            let (a, b) = ends(n);
            let pts: Vec<Pt> = arc_points(a, b, n.f("curve")).iter().map(|p| place.pt(*p)).collect();
            sc.line(layer, o, n.f("width"), &pts);
        }
        "circle" => {
            let c = (n.f("x"), n.f("y"));
            let w = n.f("width");
            let r = n.f("radius");
            let mut pts: Vec<Pt> = circle_points(c, r, 48).iter().map(|p| place.pt(*p)).collect();
            if w <= 0.0 && !matches!(layer, 39..=43) {
                sc.fill(layer, o, &pts);
            } else {
                pts.push(pts[0]);
                sc.line(layer, o, w, &pts);
            }
        }
        "rectangle" => {
            let (x1, y1, x2, y2) = (n.f("x1"), n.f("y1"), n.f("x2"), n.f("y2"));
            let c = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
            let rot = Rot::parse(n.s("rot")).angle;
            let pts: Vec<Pt> = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
                .iter()
                .map(|p| place.pt(add(c, rotate(sub(*p, c), rot))))
                .collect();
            sc.fill(layer, o, &pts);
        }
        "polygon" => {
            let pts = board::outline(n, place);
            sc.fill(layer, o, &pts);
        }
        "hole" => {
            let at = place.pt((n.f("x"), n.f("y")));
            sc.hole(o, at, n.f("drill"));
            let mut ring = circle_points(at, n.f("drill") / 2.0, 32);
            ring.push(ring[0]);
            sc.line(20, o, 0.0, &ring);
        }
        "text" => {
            let raw = n.text.as_str();
            let text = match raw.strip_prefix('>') {
                // Placeholders are matched whatever their capitals: >Name is >NAME.
                Some(var) => vars(&var.to_uppercase()).unwrap_or_else(|| raw.to_string()),
                None => raw.to_string(),
            };
            let p = place.then(n.f("x"), n.f("y"), Rot::parse(n.s("rot")));
            text_node(sc, n, &text, o, layer, p);
        }
        "dimension" => {
            let a = place.pt((n.f("x1"), n.f("y1")));
            let b = place.pt((n.f("x2"), n.f("y2")));
            let c = place.pt((n.f("x3"), n.f("y3")));
            let d = sub(b, a);
            let len = d.0.hypot(d.1).max(1e-9);
            let (u, v) = match n.s("dtype") {
                "horizontal" => ((1.0, 0.0), (0.0, 1.0)),
                "vertical" => ((0.0, 1.0), (-1.0, 0.0)),
                _ => ((d.0 / len, d.1 / len), (-d.1 / len, d.0 / len)),
            };
            let off = |p: Pt| {
                let k = (c.0 - p.0) * v.0 + (c.1 - p.1) * v.1;
                (p.0 + v.0 * k, p.1 + v.1 * k)
            };
            let (a2, b2) = (off(a), off(b));
            let w = n.fd("width", 0.13);
            sc.line(layer, o, w, &[a, a2]);
            sc.line(layer, o, w, &[b, b2]);
            sc.line(layer, o, w, &[a2, b2]);
            let val: f64 = ((b2.0 - a2.0) * u.0 + (b2.1 - a2.1) * u.1).abs();
            let val: f64 = match n.s("unit") {
                "mil" => val / 0.0254,
                "inch" => val / 25.4,
                _ => val,
            };
            let text = format!("{:.*}", n.fd("precision", 2.0) as usize, val);
            let ang = u.1.atan2(u.0).to_degrees();
            let mid = ((a2.0 + b2.0) / 2.0 + v.0 * 0.4, (a2.1 + b2.1) / 2.0 + v.1 * 0.4);
            let p = Place { at: mid, rot: Rot { angle: ang, ..Default::default() } };
            sc.text(layer, o, &text, n.fd("textsize", 1.27), n.fd("textratio", 8.0), "bottom-center", p, 50.0);
        }
        "frame" => {
            let (x1, y1, x2, y2) = (n.f("x1"), n.f("y1"), n.f("x2"), n.f("y2"));
            let q = |x: f64, y: f64| place.pt((x, y));
            sc.line(layer, o, 0.0, &[q(x1, y1), q(x2, y1), q(x2, y2), q(x1, y2), q(x1, y1)]);
            let m = 3.81;
            sc.line(layer, o, 0.0, &[q(x1 + m, y1 + m), q(x2 - m, y1 + m), q(x2 - m, y2 - m), q(x1 + m, y2 - m), q(x1 + m, y1 + m)]);
            let (cols, rows) = (n.i("columns").max(1), n.i("rows").max(1));
            for i in 0..cols {
                let w = (x2 - x1) / cols as f64;
                let x = x1 + w * i as f64;
                for (y0, y1_) in [(y1, y1 + m), (y2 - m, y2)] {
                    if i > 0 {
                        sc.line(layer, o, 0.0, &[q(x, y0), q(x, y1_)]);
                    }
                    let p = Place { at: q(x + w / 2.0, (y0 + y1_) / 2.0), rot: Rot::default() };
                    sc.text(layer, o, &(i + 1).to_string(), 2.0, 8.0, "center", p, 50.0);
                }
            }
            for i in 0..rows {
                let h = (y2 - y1) / rows as f64;
                let y = y2 - h * i as f64;
                let letter = ((b'A' + (i % 26) as u8) as char).to_string();
                for (xa, xb) in [(x1, x1 + m), (x2 - m, x2)] {
                    if i > 0 {
                        sc.line(layer, o, 0.0, &[q(xa, y), q(xb, y)]);
                    }
                    let p = Place { at: q((xa + xb) / 2.0, y - h / 2.0), rot: Rot::default() };
                    sc.text(layer, o, &letter, 2.0, 8.0, "center", p, 50.0);
                }
            }
        }
        _ => {}
    }
}

fn bbox_of(prims: &[Prim]) -> Option<(f64, f64, f64, f64)> {
    bounds_where(prims, false)
}

fn bbox_of_all(prims: &[Prim]) -> Option<(f64, f64, f64, f64)> {
    bounds_where(prims, true)
}

fn bounds_where(prims: &[Prim], lettering: bool) -> Option<(f64, f64, f64, f64)> {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for pr in prims.iter().filter(|p| lettering || p.k != "t") {
        for c in pr.p.chunks_exact(2) {
            let r = pr.w / 2.0;
            b = (b.0.min(c[0] - r), b.1.min(c[1] - r), b.2.max(c[0] + r), b.3.max(c[1] + r));
        }
    }
    (b.0 <= b.2).then_some(b)
}

fn smashed_texts(sc: &mut Scene, owner: &Node, value_of: &dyn Fn(&str) -> Option<String>) {
    for a in owner.children.iter().filter(|c| c.tag == "attribute") {
        if a.get("x").is_none() || a.s("display") == "off" {
            continue;
        }
        let name = a.s("name");
        let value = value_of(name).unwrap_or_else(|| a.s("value").to_string());
        let text = match a.s("display") {
            "name" => name.to_string(),
            "both" => format!("{name} = {value}"),
            _ => value,
        };
        text_node(sc, a, &text, a.id, layer_of(a), place_of(a));
    }
}

fn pin_prims(sc: &mut Scene, pin: &Node, o: u64, place: &Place, pad: &str) {
    let len: f64 = match pin.s("length") {
        "point" => 0.0,
        "short" => 2.54,
        "middle" => 5.08,
        _ => 7.62,
    };
    let p = place.then(pin.f("x"), pin.f("y"), Rot::parse(pin.s("rot")));
    let func = pin.s("function");
    let inner_dot = func == "dot" || func == "dotclk";
    let end = if inner_dot { (len - 1.27).max(0.0) } else { len };
    if len > 0.0 {
        sc.line(94, o, 0.1524, &[p.pt((0.0, 0.0)), p.pt((end, 0.0))]);
    }
    if inner_dot {
        let mut c = circle_points(p.pt((len - 0.635, 0.0)), 0.635, 20);
        c.push(c[0]);
        sc.line(94, o, 0.1524, &c);
    }
    if func == "clk" || func == "dotclk" {
        sc.line(94, o, 0.1524, &[p.pt((len, 0.9)), p.pt((len + 1.6, 0.0)), p.pt((len, -0.9))]);
    }
    let mut mark = circle_points(p.pt((0.0, 0.0)), 0.381, 12);
    mark.push(mark[0]);
    sc.line(93, o, 0.0, &mark);
    let visible = pin.get("visible").unwrap_or("both");
    // Text keeps reading left-to-right or bottom-to-top.
    let angle = p.rot.apply((1.0, 0.0));
    let ang = angle.1.atan2(angle.0).to_degrees().round().rem_euclid(360.0);
    let flipped = ang > 90.0 && ang <= 270.0;
    let tr = Rot { angle: if flipped { ang - 180.0 } else { ang }, ..Default::default() };
    if visible == "both" || visible == "pin" {
        let at = p.pt((len + if func == "clk" || func == "dotclk" { 2.2 } else { 1.0 }, 0.0));
        let align = if flipped { "center-right" } else { "center-left" };
        sc.text(200, o, pin_label(pin.s("name")), PIN_LETTERING, 9.0, align, Place { at, rot: tr }, 50.0);
    }
    if (visible == "both" || visible == "pad") && !pad.is_empty() && len > 0.0 {
        let at = p.pt((1.0, 0.0));
        let up = tr.apply((0.0, 0.3));
        let align = if flipped { "bottom-right" } else { "bottom-left" };
        sc.text(200, o, pad, PIN_LETTERING, 9.0, align, Place { at: add(at, up), rot: tr }, 50.0);
    }
}

pub fn schematic(doc: &Doc, sheet_index: usize, file_name: &str) -> Scene {
    let mut sc = Scene { readable: true, ..Default::default() };
    let sch = doc.body();
    let sheets = sch.list("sheets");
    let Some(sheet) = sheets.get(sheet_index) else { return sc };
    let total = sheets.len();
    let sheet_vars = |v: &str| match v {
        "SHEET" => Some(format!("{}/{}", sheet_index + 1, total)),
        "SHEETNR" => Some((sheet_index + 1).to_string()),
        "SHEETS" => Some(total.to_string()),
        "DRAWING_NAME" => Some(file_name.to_string()),
        "LAST_DATE_TIME" | "PLOT_DATE_TIME" => Some(String::new()),
        o => sch.named("attributes", o).map(|a| a.s("value").to_string()),
    };
    for n in sheet.list("plain") {
        drawn(&mut sc, n, n.id, &Place::default(), false, &sheet_vars);
        if n.tag == "frame" {
            sc.boxes.push((n.id, n.f("x1"), n.f("y1"), n.f("x2"), n.f("y2")));
        }
    }
    let parts: HashMap<&str, &Node> = sch.list("parts").iter().map(|p| (p.s("name"), p)).collect();
    // Module ports are added to these further down.
    sc.pins = sheet_pins(sch, sheet).iter().map(|p| p.at).collect();
    for i in sheet.list("instances") {
        let Some(info) = parts.get(i.s("part")).and_then(|p| PartInfo::of(sch, p)) else { continue };
        let gate = i.s("gate");
        let Some(sym) = info.symbol(gate) else { continue };
        let place = place_of(i);
        let name = if info.deviceset.list("gates").len() > 1 {
            format!("{}{}", i.s("part"), gate.strip_prefix("G$").unwrap_or(gate))
        } else {
            i.s("part").to_string()
        };
        let value = info.value();
        let smashed = i.s("smashed") == "yes";
        let vars = |v: &str| match v {
            "NAME" => Some(if smashed { String::new() } else { name.clone() }),
            "VALUE" => Some(if smashed { String::new() } else { value.clone() }),
            "PART" => Some(i.s("part").to_string()),
            "GATE" => Some(gate.to_string()),
            o => info
                .part
                .children
                .iter()
                .find(|a| a.tag == "attribute" && a.s("name") == o)
                .map(|a| a.s("value").to_string())
                .or_else(|| sheet_vars(o)),
        };
        let start = sc.prims.len();
        for n in &sym.children {
            if n.tag == "pin" {
                let pad = info.pads(gate, n.s("name")).join(" ");
                pin_prims(&mut sc, n, i.id, &place, &pad);
            } else {
                drawn(&mut sc, n, i.id, &place, false, &vars);
                if n.tag == "frame" {
                    let (a, b) = (place.pt((n.f("x1"), n.f("y1"))), place.pt((n.f("x2"), n.f("y2"))));
                    sc.boxes.push((i.id, a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)));
                }
            }
        }
        if !sym.children.iter().any(|c| c.tag == "frame") {
            if let Some(b) = bbox_of(&sc.prims[start..]) {
                sc.boxes.push((i.id, b.0, b.1, b.2, b.3));
            }
        }
        if smashed {
            smashed_texts(&mut sc, i, &|n| match n {
                "NAME" => Some(name.clone()),
                "VALUE" => Some(value.clone()),
                _ => None,
            });
        }
    }
    // Module blocks of a hierarchical design: a box with its ports.
    for m in sheet.list("moduleinsts") {
        let Some(module) = sch.named("modules", m.s("module")) else { continue };
        let (hx, hy) = (module.f("dx") / 2.0, module.f("dy") / 2.0);
        let place = place_of(m);
        let q = |x: f64, y: f64| place.pt((x, y));
        let start = sc.prims.len();
        sc.line(90, m.id, 0.254, &[q(-hx, -hy), q(hx, -hy), q(hx, hy), q(-hx, hy), q(-hx, -hy)]);
        for port in module.list("ports") {
            let c = port.f("coord");
            let (inner, outer, label, align) = match port.s("side") {
                "right" => ((hx, c), (hx + PORT_LENGTH, c), (hx - 0.6, c), "center-right"),
                "top" => ((c, hy), (c, hy + PORT_LENGTH), (c, hy - 0.6), "top-center"),
                "bottom" => ((c, -hy), (c, -hy - PORT_LENGTH), (c, -hy + 0.6), "bottom-center"),
                _ => ((-hx, c), (-hx - PORT_LENGTH, c), (-hx + 0.6, c), "center-left"),
            };
            sc.line(90, m.id, 0.1524, &[q(inner.0, inner.1), q(outer.0, outer.1)]);
            sc.pins.push(q(outer.0, outer.1));
            let at = Place { at: q(label.0, label.1), rot: Rot::default() };
            sc.text(90, m.id, port.s("name"), 1.27, 8.0, align, at, 50.0);
        }
        let at = Place { at: q(0.0, 0.0), rot: Rot::default() };
        sc.text(90, m.id, &format!("{}:{}", m.s("name"), m.s("module")), 1.778, 10.0, "center", at, 50.0);
        if let Some(b) = bbox_of(&sc.prims[start..]) {
            sc.boxes.push((m.id, b.0, b.1, b.2, b.3));
        }
    }
    for bus in sheet.list("busses") {
        for seg in &bus.children {
            for n in &seg.children {
                match n.tag.as_str() {
                    "wire" => drawn(&mut sc, n, n.id, &Place::default(), false, &sheet_vars),
                    "label" => text_node(&mut sc, n, bus.s("name"), n.id, layer_of(n), place_of(n)),
                    _ => {}
                }
            }
        }
    }
    for net in sheet.list("nets") {
        for seg in &net.children {
            for n in &seg.children {
                match n.tag.as_str() {
                    "wire" => drawn(&mut sc, n, n.id, &Place::default(), false, &sheet_vars),
                    "junction" => sc.shape(91, n.id, &Shape::disc((n.f("x"), n.f("y")), JUNCTION_SIZE)),
                    "label" => text_node(&mut sc, n, net.s("name"), n.id, layer_of(n), place_of(n)),
                    _ => {}
                }
            }
        }
    }
    sc
}

pub fn pour_prim(pour: &pour::Pour) -> Prim {
    let rings = pour.pieces.iter().flatten().map(|r| flat(r)).collect();
    Prim { k: "g", l: pour.layer, o: pour.id, w: pour.width, p: flat(&pour.area), rings }
}

/// A polygon's border, dotted so it never looks like copper. `k` is "e" around
/// filled copper (not printed) and "l" for a bare outline.
fn dotted(sc: &mut Scene, k: &'static str, l: u16, o: u64, pts: &[Pt]) {
    for side in pts.windows(2) {
        let (a, b) = (side[0], side[1]);
        let len = dist(a, b);
        let mut at = 0.0;
        while at < len {
            let end = (at + 0.7).min(len);
            let p = |d: f64| (a.0 + (b.0 - a.0) * d / len, a.1 + (b.1 - a.1) * d / len);
            sc.push(k, l, o, 0.0, flat(&[p(at), p(end)]));
            at += 1.2;
        }
    }
}

/// Lettering for pads, vias and traces: [x, y, height, text, layer, angle].
pub fn names(brd: &Node) -> serde_json::Value {
    let rules = Rules::of(Some(brd));
    let mut out: Vec<serde_json::Value> = vec![];
    for c in board::copper(brd, &rules) {
        let b = c.shape.bbox();
        let (w, h) = (b.2 - b.0, b.3 - b.1);
        let mut angle = 0.0;
        let (text, size, at) = match c.kind {
            board::Kind::Pad | board::Kind::Smd => {
                let pad = c.label.rsplit(' ').next().unwrap_or("").to_string();
                let text = match &c.signal {
                    Some(s) => format!("{pad}\n{s}"),
                    None => pad,
                };
                (text, w.min(h) * 0.34, ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0))
            }
            board::Kind::Via => (c.signal.clone().unwrap_or_default(), w * 0.22, c.anchors[0]),
            board::Kind::Wire => {
                let (a, z) = (c.anchors[0], c.anchors[1]);
                let name = c.signal.clone().unwrap_or_default();
                // Only where the name fits along the piece.
                let size = c.shape.r * 1.4;
                if dist(a, z) < size * 0.7 * name.len() as f64 {
                    continue;
                }
                let deg = (z.1 - a.1).atan2(z.0 - a.0).to_degrees();
                angle = if deg > 90.0 { deg - 180.0 } else if deg <= -90.0 { deg + 180.0 } else { deg };
                (name, size, ((a.0 + z.0) / 2.0, (a.1 + z.1) / 2.0))
            }
            board::Kind::Plain => continue,
        };
        let layer = match c.kind {
            board::Kind::Pad => 17,
            board::Kind::Via => 18,
            _ => c.layers.trailing_zeros() as u16 + 1,
        };
        let r = flat(&[at]);
        out.push(serde_json::json!([r[0], r[1], size, text, layer, angle]));
    }
    serde_json::Value::Array(out)
}

/// `pours` are the polygons that show their copper.
pub fn board_scene(doc: &Doc, pours: &[pour::Pour]) -> Scene {
    let mut sc = Scene::default();
    let brd = doc.body();
    let rules = Rules::of(Some(brd));
    let attrs = |v: &str| brd.named("attributes", v).map(|a| a.s("value").to_string());
    sc.prims.extend(pours.iter().filter(|p| !p.empty).map(pour_prim));
    for n in brd.list("plain") {
        drawn(&mut sc, n, n.id, &Place::default(), false, &attrs);
    }
    for e in brd.list("elements") {
        let Some(pkg) = board::package(brd, e) else { continue };
        let place = place_of(e);
        let flip = place.rot.mirror;
        let smashed = e.s("smashed") == "yes";
        let vars = |v: &str| match v {
            "NAME" => Some(if smashed { String::new() } else { e.s("name").to_string() }),
            "VALUE" => Some(if smashed { String::new() } else { e.s("value").to_string() }),
            o => e
                .children
                .iter()
                .find(|a| a.tag == "attribute" && a.s("name") == o)
                .map(|a| a.s("value").to_string())
                .or_else(|| attrs(o)),
        };
        let start = sc.prims.len();
        for n in &pkg.children {
            match n.tag.as_str() {
                "pad" => {
                    sc.anchor(e.id, place.pt((n.f("x"), n.f("y"))));
                    sc.shape(17, e.id, &board::pad_shape(n, &place, &rules));
                    sc.hole(e.id, place.pt((n.f("x"), n.f("y"))), n.f("drill"));
                }
                "smd" => {
                    let l = n.i("layer") as u16;
                    sc.anchor(e.id, place.pt((n.f("x"), n.f("y"))));
                    sc.shape(if flip { flip_layer(l) } else { l }, e.id, &board::smd_shape(n, &place, 0.0, &rules));
                }
                _ => drawn(&mut sc, n, e.id, &place, flip, &vars),
            }
        }
        if let Some(b) = bbox_of(&sc.prims[start..]) {
            sc.boxes.push((e.id, b.0, b.1, b.2, b.3));
        }
        let ol = if flip { 24 } else { 23 };
        let c = place.at;
        sc.line(ol, e.id, 0.0, &[(c.0 - 0.4, c.1), (c.0 + 0.4, c.1)]);
        sc.line(ol, e.id, 0.0, &[(c.0, c.1 - 0.4), (c.0, c.1 + 0.4)]);
        if smashed {
            smashed_texts(&mut sc, e, &|n| match n {
                "NAME" => Some(e.s("name").to_string()),
                "VALUE" => Some(e.s("value").to_string()),
                _ => None,
            });
        }
    }
    for s in brd.list("signals") {
        for n in &s.children {
            match n.tag.as_str() {
                "wire" => drawn(&mut sc, n, n.id, &Place::default(), false, &attrs),
                "via" => {
                    sc.anchor(n.id, (n.f("x"), n.f("y")));
                    sc.shape(18, n.id, &board::via_shape(n, &rules));
                    sc.hole(n.id, (n.f("x"), n.f("y")), n.f("drill"));
                }
                "polygon" => {
                    let mut pts = board::outline(n, &Place::default());
                    if let Some(f) = pts.first().copied() {
                        pts.push(f);
                        let filled = pours.iter().any(|p| p.id == n.id && !p.empty);
                        dotted(&mut sc, if filled { "e" } else { "l" }, layer_of(n), n.id, &pts);
                    }
                }
                _ => {}
            }
        }
    }
    sc
}

/// The symbol or footprint open in the library editor. Every object can be
/// picked on its own.
pub fn library_scene(lib: &Node, container: &str, name: &str) -> Scene {
    let is_package = container == "packages";
    let mut sc = Scene { readable: !is_package, ..Default::default() };
    let rules = Rules::of(None);
    let zero = Place::default();
    let vars = |v: &str| Some(format!(">{v}"));
    let arm = if is_package { 0.5 } else { 1.27 };
    sc.line(if is_package { 23 } else { 93 }, 0, 0.0, &[(-arm, 0.0), (arm, 0.0)]);
    sc.line(if is_package { 23 } else { 93 }, 0, 0.0, &[(0.0, -arm), (0.0, arm)]);
    let Some(item) = lib.named(container, name) else { return sc };
    for n in &item.children {
        let start = sc.prims.len();
        let at = (n.f("x"), n.f("y"));
        match n.tag.as_str() {
            "pin" => {
                pin_prims(&mut sc, n, n.id, &zero, "");
                sc.pins.push(at);
            }
            "pad" | "smd" => {
                let shape = if n.tag == "pad" { board::pad_shape(n, &zero, &rules) } else { board::smd_shape(n, &zero, 0.0, &rules) };
                let layer = if n.tag == "pad" { 17 } else { n.i("layer") as u16 };
                sc.shape(layer, n.id, &shape);
                if n.tag == "pad" {
                    sc.hole(n.id, at, n.f("drill"));
                }
                let b = shape.bbox();
                let size = ((b.2 - b.0).min(b.3 - b.1) * 0.35).clamp(0.2, 1.0);
                let up = if n.tag == "pad" { n.f("drill") / 2.0 + size * 0.7 } else { 0.0 };
                sc.text(200, n.id, n.s("name"), size, 12.0, "center", Place { at: (at.0, at.1 + up), rot: Rot::default() }, 50.0);
                sc.pins.push(at);
            }
            _ => drawn(&mut sc, n, n.id, &zero, false, &vars),
        }
        if n.tag == "frame" {
            sc.boxes.push((n.id, n.f("x1"), n.f("y1"), n.f("x2"), n.f("y2")));
        } else if n.tag == "text" {
            if let Some(b) = bbox_of_all(&sc.prims[start..]) {
                sc.boxes.push((n.id, b.0, b.1, b.2, b.3));
            }
        }
    }
    sc
}

/// One package or symbol drawn on its own, for the library browser.
pub fn preview(lib: &Node, deviceset: &str, device: &str) -> (Scene, Scene) {
    let (mut sym_sc, mut pkg_sc) = (Scene { readable: true, ..Default::default() }, Scene::default());
    let Some(ds) = lib.named("devicesets", deviceset) else { return (sym_sc, pkg_sc) };
    let dev = ds.list("devices").iter().find(|d| d.s("name") == device);
    let rules = Rules::of(None);
    let vars = |v: &str| Some(format!(">{v}"));
    for g in ds.list("gates") {
        let Some(sym) = lib.named("symbols", g.s("symbol")) else { continue };
        let place = Place::new(g.f("x"), g.f("y"), "R0");
        for n in &sym.children {
            if n.tag == "pin" {
                let pad = dev
                    .map(|d| {
                        d.list("connects")
                            .iter()
                            .filter(|c| c.s("gate") == g.s("name") && c.s("pin") == n.s("name"))
                            .map(|c| c.s("pad"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                pin_prims(&mut sym_sc, n, 0, &place, &pad);
            } else {
                drawn(&mut sym_sc, n, 0, &place, false, &vars);
            }
        }
    }
    if let Some(pkg) = dev.and_then(|d| lib.named("packages", d.s("package"))) {
        let zero = Place::default();
        for n in &pkg.children {
            match n.tag.as_str() {
                "pad" => {
                    pkg_sc.shape(17, 0, &board::pad_shape(n, &zero, &rules));
                    pkg_sc.hole(0, (n.f("x"), n.f("y")), n.f("drill"));
                }
                "smd" => pkg_sc.shape(n.i("layer") as u16, 0, &board::smd_shape(n, &zero, 0.0, &rules)),
                _ => drawn(&mut pkg_sc, n, 0, &zero, false, &vars),
            }
        }
    }
    (sym_sc, pkg_sc)
}
