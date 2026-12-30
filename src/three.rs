//! The board as a solid object: the slab cut to its outline and drilled, with
//! each part as its 3D model or a plain block over its footprint. The 3D view draws this and
//! the STEP export writes it.
//!
//! Design files carry no part heights, so they are estimated from the kind of
//! part and its package; a HEIGHT attribute (in mm) on a part overrides them.

use crate::autodesk;
use crate::board::{self, flip_layer};
use crate::cam;
use crate::geom::*;
use crate::model::*;
use crate::models3d::{self, Choice, Store};
use crate::region::{self, Corner, Ring};
use crate::scene::{self, Scene};
use crate::xml::Node;
use serde_json::{json, Value};
use std::path::PathBuf;

/// Thickness of an ordinary two-layer board.
pub const THICKNESS: f64 = 1.6;

/// Thickness of one-ounce copper.
pub const COPPER: f64 = 0.035;

/// An upright prism: its outline (anticlockwise), any holes through it
/// (clockwise), and the heights of its two ends.
pub struct Solid {
    pub name: String,
    pub kind: &'static str,
    pub rings: Vec<Ring>,
    pub z0: f64,
    pub z1: f64,
}

/// A ring with straight sides only.
pub fn straight(points: &[Pt]) -> Ring {
    points.iter().map(|&at| Corner { at, bend: None, kind: region::EDGE }).collect()
}

fn corners(ring: &[Corner]) -> Vec<Pt> {
    ring.iter().map(|c| c.at).collect()
}

fn wound(mut r: Vec<Pt>, anticlockwise: bool) -> Vec<Pt> {
    if (region::area(&r) > 0.0) != anticlockwise {
        r.reverse();
    }
    r
}

/// A closed outline without its repeated points.
fn tidy(mut r: Vec<Pt>) -> Vec<Pt> {
    r.dedup_by(|a, b| dist(*a, *b) < 1e-3);
    while r.len() > 1 && dist(r[0], r[r.len() - 1]) < 1e-3 {
        r.pop();
    }
    r
}

/// Every drilled hole that goes right through, plated or not.
pub fn drills(brd: &Node) -> Vec<region::Circle> {
    let mut out = vec![];
    let mut add = |c: Pt, drill: f64, kind: u8| out.push(region::Circle { c, r: drill / 2.0, kind });
    for e in brd.list("elements") {
        let Some(pkg) = board::package(brd, e) else { continue };
        let place = place_of(e);
        for c in pkg.children.iter().filter(|c| c.tag == "pad" || c.tag == "hole") {
            add(place.pt((c.f("x"), c.f("y"))), c.f("drill"), if c.tag == "pad" { region::PLATED } else { region::BARE });
        }
    }
    for s in brd.list("signals") {
        for v in s.children.iter().filter(|c| c.tag == "via" && board::via_span(c) == (1, 16)) {
            add((v.f("x"), v.f("y")), v.f("drill"), region::PLATED);
        }
    }
    for h in brd.list("plain").iter().filter(|h| h.tag == "hole") {
        add((h.f("x"), h.f("y")), h.f("drill"), region::BARE);
    }
    out
}

/// The board itself: one slab for each piece of material, with its cut-outs,
/// milled slots and every through hole.
fn slabs(doc: &Doc) -> Vec<Solid> {
    let loops = |found: Vec<Vec<Pt>>| -> Vec<Vec<Pt>> { found.into_iter().map(tidy).filter(|r| r.len() > 2).collect() };
    region::cut(&loops(cam::outline(doc).0), &loops(cam::milled(doc)), &drills(doc.body()))
        .into_iter()
        .map(|rings| Solid { name: "Board".into(), kind: "board", rings, z0: 0.0, z1: THICKNESS })
        .collect()
}

type Box2 = (f64, f64, f64, f64);

fn extent(points: &[Pt]) -> Option<Box2> {
    points.iter().fold(None, |b, p| {
        let b: Box2 = b.unwrap_or((p.0, p.1, p.0, p.1));
        Some((b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)))
    })
}

/// The outline of a part's body in its footprint's own coordinates, and
/// whether it is round.
fn body_of(pkg: &Node) -> Option<(Vec<Pt>, bool)> {
    let pads: Vec<Pt> = pkg
        .children
        .iter()
        .filter_map(|c| match c.tag.as_str() {
            "pad" => Some(vec![(c.f("x"), c.f("y"))]),
            "smd" => {
                let s = board::smd_shape(c, &Place::default(), 0.0, &crate::model::Rules::of(None)).bbox();
                Some(vec![(s.0, s.1), (s.2, s.3)])
            }
            _ => None,
        })
        .flatten()
        .collect();
    let pads = extent(&pads)?;
    let drawn = |layers: &[u16]| {
        let mut sc = Scene::default();
        let mut circles: Vec<(Pt, f64)> = vec![];
        for c in &pkg.children {
            let l = c.i("layer") as u16;
            if !(layers.contains(&l) || layers.contains(&flip_layer(l))) || c.tag == "text" {
                continue;
            }
            if c.tag == "circle" {
                circles.push(((c.f("x"), c.f("y")), c.f("radius")));
            }
            scene::drawn(&mut sc, c, 0, &Place::default(), false, &|_| None);
        }
        let points: Vec<Pt> = sc.prims.iter().flat_map(|p| p.p.chunks_exact(2).map(|c| (c[0], c[1]))).collect();
        extent(&points).map(|b| (b, circles))
    };
    // The documentation drawing shows the body best; then the silkscreen.
    let sensible = |b: &Box2| (b.2 - b.0) > 0.4 && (b.3 - b.1) > 0.4;
    let (b, circles) = drawn(&[51]).filter(|d| sensible(&d.0)).or_else(|| drawn(&[21]).filter(|d| sensible(&d.0))).unwrap_or((pads, vec![]));
    let (w, h) = (b.2 - b.0, b.3 - b.1);
    if let Some((c, r)) = circles.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)) {
        if 2.0 * r >= 0.85 * w.max(h) && w.min(h) >= 0.85 * w.max(h) {
            return Some((circle_points(c, r, 20), true));
        }
    }
    Some((vec![(b.0, b.1), (b.2, b.1), (b.2, b.3), (b.0, b.3)], false))
}

/// The kind of part (for its colour) and how tall it stands.
fn kind_of(name: &str, package: &str, through: bool, round: bool, size: f64) -> (&'static str, f64) {
    let prefix: String = name.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_uppercase();
    let package = package.to_uppercase();
    let chip = [("0201", 0.3), ("0402", 0.35), ("0603", 0.45), ("0805", 0.6), ("1206", 0.6), ("1210", 0.9)]
        .iter()
        .find(|c| package.contains(c.0))
        .map(|c| c.1);
    match prefix.as_str() {
        "R" | "RN" => ("resistor", chip.unwrap_or(if through { 2.5 } else { 0.6 })),
        "C" if round => ("electrolytic", (size * 1.2).clamp(3.0, 16.0)),
        "C" => ("capacitor", chip.map_or(if through { 5.0 } else { 1.4 }, |h| h + 0.3)),
        "LED" => ("led", if round { (size * 1.5).min(10.0) } else { chip.unwrap_or(0.8) }),
        "D" => ("chip", chip.unwrap_or(if through { 2.7 } else { 1.2 })),
        "L" | "FB" => ("inductor", chip.unwrap_or(3.0)),
        "U" | "IC" => ("chip", if through { 4.0 } else { 1.5 }),
        "Q" | "T" => ("chip", if through { 8.0 } else { 1.1 }),
        "Y" | "X" | "XTAL" if package.contains("CRYSTAL") || package.contains("HC49") || package.contains("XTAL") => ("metal", 3.5),
        "Y" | "XTAL" => ("metal", 1.2),
        "J" | "JP" | "P" | "CN" | "CON" | "X" | "SV" | "K" | "USB" | "ST" => ("connector", if through { 8.5 } else { 3.0 }),
        "S" | "SW" | "BTN" => ("connector", 4.0),
        _ => ("other", chip.unwrap_or(if through { 5.0 } else { 1.5 })),
    }
}

/// One block for every part that is fitted and has something to stand on the
/// board.
fn parts(doc: &Doc) -> Vec<Solid> {
    let brd = doc.body();
    let mut out = vec![];
    for e in brd.list("elements") {
        let Some(pkg) = board::package(brd, e) else { continue };
        let name = e.s("name");
        let upper = name.to_uppercase();
        let pads = pkg.children.iter().filter(|c| c.tag == "pad" || c.tag == "smd").count();
        // Logos, fiducials, test points and mounting holes have no body.
        if e.s("populate") == "no" || pads == 0 || (pads == 1 && pkg.children.iter().any(|c| c.tag == "smd")) {
            continue;
        }
        if ["FID", "TP", "MOUNT", "LOGO", "FRAME"].iter().any(|p| upper.starts_with(p)) {
            continue;
        }
        let Some((shape, round)) = body_of(pkg) else { continue };
        let place = place_of(e);
        let through = pkg.children.iter().any(|c| c.tag == "pad");
        let ring: Vec<Pt> = shape.iter().map(|p| place.pt(*p)).collect();
        let b = extent(&shape).unwrap_or_default();
        let (kind, estimate) = kind_of(name, e.s("package"), through, round, (b.2 - b.0).max(b.3 - b.1));
        let stated = e
            .children
            .iter()
            .find(|a| a.tag == "attribute" && a.s("name").eq_ignore_ascii_case("height"))
            .and_then(|a| a.s("value").trim().trim_end_matches("mm").trim().parse::<f64>().ok());
        let height = stated.unwrap_or(estimate);
        if height <= 0.0 {
            continue;
        }
        let (z0, z1) = if place.rot.mirror { (-height, 0.0) } else { (THICKNESS, THICKNESS + height) };
        let pins: Vec<Pt> = pkg.children.iter().filter(|c| c.tag == "pad" || c.tag == "smd").map(|c| place.pt((c.f("x"), c.f("y")))).collect();
        out.push((Solid { name: name.into(), kind, rings: vec![straight(&wound(tidy(ring), true))], z0, z1 }, pins));
    }
    out.retain(|p| p.0.rings[0].len() > 2);
    headers(out)
}

/// A footprint that surrounds several other parts is not one body: it is the
/// plug-on pattern of a whole board, so only its pin rows stand up.
fn headers(found: Vec<(Solid, Vec<Pt>)>) -> Vec<Solid> {
    let middles: Vec<(Pt, bool)> = found
        .iter()
        .map(|(s, _)| {
            let b = extent(&corners(&s.rings[0])).unwrap_or_default();
            (((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0), s.z1 <= 0.0)
        })
        .collect();
    let mut out = vec![];
    for (i, (s, pins)) in found.into_iter().enumerate() {
        let under = s.z1 <= 0.0;
        let enclosed = middles.iter().enumerate().filter(|(j, m)| *j != i && m.1 == under && inside(&corners(&s.rings[0]), m.0)).count();
        if enclosed < 3 {
            out.push(s);
            continue;
        }
        for row in rows(&pins) {
            let Some((x0, y0, x1, y1)) = extent(&row) else { continue };
            let r = 1.27;
            let ring = vec![(x0 - r, y0 - r), (x1 + r, y0 - r), (x1 + r, y1 + r), (x0 - r, y1 + r)];
            let (z0, z1) = if under { (-8.5, 0.0) } else { (THICKNESS, THICKNESS + 8.5) };
            out.push(Solid { name: s.name.clone(), kind: "connector", rings: vec![straight(&ring)], z0, z1 });
        }
    }
    out
}

/// Pins no more than a pitch or so apart belong to the same row.
fn rows(pins: &[Pt]) -> Vec<Vec<Pt>> {
    let mut left = pins.to_vec();
    let mut out = vec![];
    while let Some(first) = left.pop() {
        let mut row = vec![first];
        let mut i = 0;
        while i < row.len() {
            let at = row[i];
            let (near, far): (Vec<Pt>, Vec<Pt>) = left.into_iter().partition(|p| dist(*p, at) <= 3.0);
            row.extend(near);
            left = far;
            i += 1;
        }
        out.push(row);
    }
    out
}

pub fn solids(doc: &Doc) -> Vec<Solid> {
    let mut out = slabs(doc);
    out.extend(parts(doc));
    out
}

/// The traces, pours and pads of both faces as flat faces, a copper's thickness
/// off the board: "track" under the solder mask, "pad" where it is open. Faces
/// keep the file a fraction of the size that solids would make it.
pub fn copper(doc: &Doc) -> Vec<Solid> {
    // Round holes in as fine steps as round copper.
    let material: Vec<Vec<Pt>> = slabs(doc)
        .iter()
        .flat_map(|s| &s.rings)
        .map(|r| tidy(region::points(r, std::f64::consts::PI / 16.0).into_iter().map(|p| p.0).collect()))
        .collect();
    let [top, bottom] = cam::copper_faces(doc, &material);
    let mut out = vec![];
    for (side, (covered, bare), z) in [("Top", top, THICKNESS + COPPER), ("Bottom", bottom, -COPPER)] {
        for (what, kind, pieces) in [("copper", "track", covered), ("pads", "pad", bare)] {
            for piece in pieces {
                let mut rings = piece.into_iter().map(tidy);
                // Slivers left by the cutting are not worth a solid.
                let Some(outer) = rings.next().filter(|r| r.len() > 2 && region::area(r).abs() >= 1e-3) else { continue };
                let rings = std::iter::once(outer).chain(rings.filter(|r| r.len() > 2)).map(|r| straight(&r)).collect();
                out.push(Solid { name: format!("{side} {what}"), kind, rings, z0: z, z1: z });
            }
        }
    }
    out
}

/// The colours of the board and its copper, mixed as the preview shows them:
/// its solder mask lets a little of what is under it through.
pub fn paint(doc: &Doc) -> [(&'static str, [f64; 3]); 4] {
    let stored = |name: &str, usual: u32| -> [f64; 3] {
        let found = doc.body().list("mfgpreviewcolors").iter().find(|c| c.s("name") == name);
        let value = found.and_then(|c| u32::from_str_radix(c.s("color").trim_start_matches("0x"), 16).ok()).unwrap_or(usual);
        [16, 8, 0].map(|shift| f64::from((value >> shift) & 0xff) / 255.0)
    };
    let mask = stored("soldermaskcolor", 0x008000);
    let metal = stored("coppercolor", 0xffbf00);
    let under = |base: [f64; 3]| std::array::from_fn(|i| 0.8 * mask[i] + 0.2 * base[i]);
    [("board", under(stored("substratecolor", 0x786e46))), ("track", under(metal)), ("pad", metal), ("plating", metal)]
}

/// Where a footprint's own space lands on the board.
struct Frame {
    at: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    z: [f64; 3],
}

impl Frame {
    fn of(element: &Node) -> Frame {
        let place = place_of(element);
        let (at, along) = (place.pt((0.0, 0.0)), place.pt((1.0, 0.0)));
        let (c, s) = (along.0 - at.0, along.1 - at.1);
        // A part underneath is turned over.
        if place.rot.mirror {
            Frame { at: [at.0, at.1, 0.0], x: [c, s, 0.0], y: [s, -c, 0.0], z: [0.0, 0.0, -1.0] }
        } else {
            Frame { at: [at.0, at.1, THICKNESS], x: [c, s, 0.0], y: [-s, c, 0.0], z: [0.0, 0.0, 1.0] }
        }
    }
    fn direction(&self, v: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| self.x[i] * v[0] + self.y[i] * v[1] + self.z[i] * v[2])
    }
    fn matrix(&self) -> Vec<f64> {
        [(self.x, 0.0), (self.y, 0.0), (self.z, 0.0), (self.at, 1.0)].iter().flat_map(|(v, w)| [v[0], v[1], v[2], *w]).collect()
    }
}

/// A model and where it stands: `x` and `z` are the directions its own
/// rightward and upward axes point once on the board.
pub struct Standing {
    pub name: String,
    pub key: String,
    pub file: PathBuf,
    pub at: [f64; 3],
    pub x: [f64; 3],
    pub z: [f64; 3],
}

fn file_of(store: &Store, key: &str) -> Option<PathBuf> {
    Some(store.file(key)).filter(|f| f.exists())
}

/// The fitted parts that have a model to show, lined up as chosen.
pub fn standing(doc: &Doc, store: &Store) -> Vec<Standing> {
    let brd = doc.body();
    let choices = models3d::load(&store.own);
    brd.list("elements")
        .iter()
        .filter(|e| e.s("populate") != "no")
        .filter_map(|e| {
            let choice = choices.get(&models3d::footprint(e));
            let key = models3d::key_of(brd, e, choice)?;
            let file = file_of(store, &key)?;
            let none = Choice::default();
            let c = choice.unwrap_or(&none);
            let frame = Frame::of(e);
            let moved = frame.direction(c.offset);
            Some(Standing {
                name: e.s("name").into(),
                key,
                file,
                at: std::array::from_fn(|i| frame.at[i] + moved[i]),
                x: frame.direction(models3d::turned(c.rotate, [1.0, 0.0, 0.0])),
                z: frame.direction(models3d::turned(c.rotate, [0.0, 0.0, 1.0])),
            })
        })
        .collect()
}

/// Names in the order a person reads them: R2 before R10.
fn natural(name: &str) -> (String, u64) {
    let prefix: String = name.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let number = name[prefix.len()..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
    (prefix, number)
}

/// What the 3D view draws: the board's walls, a block for each part without a
/// model, and for every fitted part where its model goes and what it shows.
/// The board's two faces come from the preview.
pub fn model(doc: &Doc, store: &Store) -> Value {
    let brd = doc.body();
    let choices = models3d::load(&store.own);
    let fitted: Vec<&Node> = brd.list("elements").iter().filter(|e| e.s("populate") != "no").collect();
    let mut shared: std::collections::HashMap<String, usize> = Default::default();
    for e in &fitted {
        *shared.entry(models3d::footprint(e)).or_default() += 1;
    }
    let mut list: Vec<Value> = fitted
        .iter()
        .map(|e| {
            let footprint = models3d::footprint(e);
            let none = Choice::default();
            let choice = choices.get(&footprint).unwrap_or(&none);
            let key = models3d::key_of(brd, e, Some(choice)).filter(|k| file_of(store, k).is_some());
            let package = autodesk::package_of(brd, e);
            let downloaded = package.as_ref().is_some_and(|p| p.file(&store.downloads).exists());
            let state = match (&key, &choice.file) {
                _ if choice.removed => "removed",
                (Some(_), Some(_)) => "file",
                (Some(_), None) => "autodesk",
                _ if package.as_ref().is_some_and(|p| p.without_model(&store.downloads)) => "unavailable",
                _ if package.is_some() => "missing",
                _ => "none",
            };
            let centre = board::package(brd, e)
                .and_then(body_of)
                .and_then(|b| extent(&b.0))
                .map_or([0.0, 0.0], |b| [(b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0]);
            json!({
                "name": e.s("name"), "value": e.s("value"), "footprint": e.s("package"), "group": footprint,
                "shared": shared[&footprint], "key": key, "state": state, "file": choice.name, "library": choice.library, "snapeda": choice.snapeda, "downloaded": downloaded,
                "place": Frame::of(e).matrix(), "offset": choice.offset, "rotate": choice.rotate, "centre": centre,
            })
        })
        .collect();
    list.sort_by_key(|p| natural(p["name"].as_str().unwrap_or("")));
    let flat = |r: &[Corner]| r.iter().flat_map(|c| [c.at.0, c.at.1]).collect::<Vec<f64>>();
    let blocks: Vec<Value> = parts(doc)
        .iter()
        .filter(|s| !list.iter().any(|p| p["name"] == s.name.as_str() && !p["key"].is_null()))
        .map(|s| json!({"name": s.name, "kind": s.kind, "ring": flat(&s.rings[0]), "z0": s.z0, "z1": s.z1}))
        .collect();
    // Each ring as x, y and the kind of the side leaving that point.
    let walls: Vec<Vec<f64>> = slabs(doc)
        .iter()
        .flat_map(|s| &s.rings)
        .map(|r| region::points(r, std::f64::consts::PI / 10.0).into_iter().flat_map(|(p, kind)| [p.0, p.1, kind as f64]).collect())
        .collect();
    json!({"thickness": THICKNESS, "walls": walls, "parts": blocks, "list": list})
}
