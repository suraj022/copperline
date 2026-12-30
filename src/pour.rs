//! Polygon pours: the copper each signal polygon really gets.
//!
//! A pour is its outline drawn with the polygon's line width, less everything
//! it must keep clear of, plus the spokes of its thermals. As in the original,
//! polygons of a better rank (lower number) are made first and cut out of the
//! rest, cutouts and the restrict layers remove copper, pieces that connect to
//! nothing are dropped unless Keep islands is on, and a polygon is only an
//! outline until Ratsnest calculates it.

use crate::board::{self, layer_bit, Copper, Drawing, Kind};
use crate::geom::*;
use crate::model::Rules;
use crate::xml::Node;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use std::collections::HashMap;

/// A closed ring of points.
pub type Ring = Vec<Pt>;
/// One connected piece of copper: its outer ring, then its holes.
pub type Piece = Vec<Ring>;

type Contour = Vec<[f64; 2]>;

#[derive(Clone)]
pub struct Pour {
    pub id: u64,
    pub layer: u16,
    pub signal: String,
    pub rank: i64,
    pub isolate: f64,
    /// The outline as drawn.
    pub area: Vec<Pt>,
    pub width: f64,
    /// The copper made.
    pub pieces: Vec<Piece>,
    /// Nothing is left of it.
    pub empty: bool,
}

fn signed_area(r: &[Pt]) -> f64 {
    (0..r.len()).map(|i| r[i].0 * r[(i + 1) % r.len()].1 - r[(i + 1) % r.len()].0 * r[i].1).sum::<f64>() / 2.0
}

/// Counter-clockwise, so that overlapping shapes add up.
fn turned(mut c: Contour) -> Contour {
    let pts: Vec<Pt> = c.iter().map(|p| (p[0], p[1])).collect();
    if signed_area(&pts) < 0.0 {
        c.reverse();
    }
    c
}

/// A round-ended line, its curves drawn just outside the true ones so that
/// clearances are never short.
fn stadium(a: Pt, b: Pt, r: f64) -> Contour {
    const HALF: usize = 8;
    let step = std::f64::consts::PI / HALF as f64;
    let r = r / (step / 2.0).cos();
    let start = (b.1 - a.1).atan2(b.0 - a.0) - std::f64::consts::FRAC_PI_2;
    let mut out = Vec::with_capacity(2 * HALF + 2);
    for (centre, from) in [(b, start), (a, start + std::f64::consts::PI)] {
        for i in 0..=HALF {
            let t = from + step * i as f64;
            out.push([centre.0 + r * t.cos(), centre.1 + r * t.sin()]);
        }
    }
    out
}

/// The outlines that together cover a shape.
fn cover(s: &Shape, out: &mut Vec<Contour>) {
    match s.pts.len() {
        0 => {}
        1 if s.r > 0.0 => out.push(stadium(s.pts[0], s.pts[0], s.r)),
        2 if s.r > 0.0 => out.push(stadium(s.pts[0], s.pts[1], s.r)),
        1 | 2 => {}
        n => {
            out.push(turned(s.pts.iter().map(|p| [p.0, p.1]).collect()));
            if s.r > 0.0 {
                out.extend((0..n).map(|i| stadium(s.pts[i], s.pts[(i + 1) % n], s.r)));
            }
        }
    }
}

fn apply(subject: Vec<Contour>, clip: &[Contour], rule: OverlayRule) -> Vec<Vec<Contour>> {
    subject.overlay(&clip.to_vec(), rule, FillRule::NonZero)
}

/// Overlay results as pieces, outer rings counter-clockwise and holes clockwise.
fn pieces_of(shapes: Vec<Vec<Contour>>) -> Vec<Piece> {
    shapes
        .into_iter()
        .map(|shape| {
            shape
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    let mut r: Ring = c.into_iter().map(|p| (p[0], p[1])).collect();
                    if (signed_area(&r) < 0.0) == (i == 0) {
                        r.reverse();
                    }
                    r
                })
                .collect()
        })
        .collect()
}

fn contours(pieces: &[Piece]) -> Vec<Contour> {
    pieces.iter().flatten().map(|r| r.iter().map(|p| [p.0, p.1]).collect()).collect()
}

/// The copper of several pours as one, so that no hole of one erases another.
/// Larger pieces come first, so islands inside holes are drawn after them.
pub fn merged(pours: &[&Pour]) -> Vec<Piece> {
    let all: Vec<Contour> = pours.iter().flat_map(|p| contours(&p.pieces)).collect();
    let mut out = pieces_of(apply(all, &[], OverlayRule::Subject));
    out.sort_by(|a, b| signed_area(&b[0]).total_cmp(&signed_area(&a[0])));
    out
}

/// The copper of one face as whole pieces, kept to the board's material and
/// split into what the solder mask covers and what its openings leave bare.
pub fn faced(pours: &[&Pour], shapes: &[Shape], material: &[Ring], openings: &[Shape]) -> (Vec<Piece>, Vec<Piece>) {
    let ring = |r: &Ring| r.iter().map(|p| [p.0, p.1]).collect::<Contour>();
    let mut all: Vec<Contour> = merged(pours).iter().flatten().map(ring).collect();
    for s in shapes {
        cover(s, &mut all);
    }
    let flat = |found: Vec<Vec<Contour>>| found.into_iter().flatten().collect::<Vec<Contour>>();
    let metal = flat(apply(all, &[], OverlayRule::Subject));
    let board: Vec<Contour> = material.iter().map(ring).collect();
    let metal = flat(apply(metal, &board, OverlayRule::Intersect));
    let mut open = vec![];
    for s in openings {
        cover(s, &mut open);
    }
    let covered = pieces_of(apply(metal.clone(), &open, OverlayRule::Difference));
    (covered, pieces_of(apply(metal, &open, OverlayRule::Intersect)))
}

/// A piece with its edges sorted into horizontal bands, for quick tests.
pub struct Indexed {
    bands: HashMap<i64, Vec<(Pt, Pt)>>,
    bbox: (f64, f64, f64, f64),
}

const BAND: f64 = 1.0;

impl Indexed {
    pub fn new(piece: &Piece) -> Indexed {
        let mut bands: HashMap<i64, Vec<(Pt, Pt)>> = HashMap::new();
        let mut bbox = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for ring in piece {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                bbox = (bbox.0.min(a.0), bbox.1.min(a.1), bbox.2.max(a.0), bbox.3.max(a.1));
                for k in (a.1.min(b.1) / BAND).floor() as i64..=(a.1.max(b.1) / BAND).floor() as i64 {
                    bands.entry(k).or_default().push((a, b));
                }
            }
        }
        Indexed { bands, bbox }
    }

    /// Whether a point lies on the copper (not in a hole).
    fn holds(&self, p: Pt) -> bool {
        let mut inside = false;
        for (a, b) in self.bands.get(&((p.1 / BAND).floor() as i64)).into_iter().flatten() {
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
                inside = !inside;
            }
        }
        inside
    }

    pub fn touches(&self, s: &Shape) -> bool {
        let q = s.bbox();
        let b = self.bbox;
        if q.0 > b.2 || q.2 < b.0 || q.1 > b.3 || q.3 < b.1 {
            return false;
        }
        if s.pts.iter().any(|p| self.holds(*p)) {
            return true;
        }
        // Otherwise it must meet an edge.
        for k in (q.1 / BAND).floor() as i64..=(q.3 / BAND).floor() as i64 {
            for &(a, b) in self.bands.get(&k).into_iter().flatten() {
                if a.0.min(b.0) > q.2 + 0.001 || a.0.max(b.0) < q.0 - 0.001 {
                    continue;
                }
                if s.gap(&Shape { pts: vec![a, b], r: 0.0 }) <= 0.001 {
                    return true;
                }
            }
        }
        false
    }
}

/// Every polygon's copper as it would be made.
pub fn all(brd: &Node) -> Vec<Pour> {
    let rules = Rules::of(Some(brd));
    let copper = board::copper(brd, &rules);
    with(brd, &rules, &copper)
}

/// What every pour on the board keeps clear of, apart from copper of signals.
struct Obstacles {
    drawings: Vec<Drawing>,
    holes: Vec<(Pt, f64)>,
    cutouts: Vec<(u16, Shape)>,
}

pub fn with(brd: &Node, rules: &Rules, copper: &[Copper]) -> Vec<Pour> {
    let mut polys: Vec<(&str, &Node)> = polygons(brd).filter(|(_, p)| layer_bit(p.i("layer") as u16) != 0).collect();
    if polys.is_empty() {
        return vec![];
    }
    let drawings = board::drawings(brd);
    let mut cutouts: Vec<(u16, Shape)> = drawings.iter().filter(|d| d.cutout).map(|d| (d.layer, d.shape.clone())).collect();
    cutouts.extend(
        polys
            .iter()
            .filter(|(_, p)| p.s("pour") == "cutout")
            .map(|(_, p)| (p.i("layer") as u16, Shape { pts: board::outline(p, &Place::default()), r: p.f("width") / 2.0 })),
    );
    let obstacles = Obstacles { drawings, holes: board::holes(brd), cutouts };
    polys.retain(|(_, p)| p.s("pour") != "cutout");
    polys.sort_by_key(|(_, p)| rank_of(p));

    let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut done: Vec<Pour> = vec![];
    for group in polys.chunk_by(|a, b| rank_of(a.1) == rank_of(b.1)) {
        // Polygons of one rank don't affect each other, so they are made side by side.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let made = std::sync::Mutex::new((0..group.len()).map(|_| None).collect::<Vec<Option<Pour>>>());
        std::thread::scope(|scope| {
            for _ in 0..workers.min(group.len()) {
                scope.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(signal, poly)) = group.get(i) else { break };
                    let pour = make(brd, rules, copper, &obstacles, &done, signal, poly);
                    made.lock().unwrap()[i] = Some(pour);
                });
            }
        });
        let mut made: Vec<Pour> = made.into_inner().unwrap().into_iter().flatten().collect();
        let keep_islands: Vec<bool> = group.iter().map(|(_, p)| p.s("orphans") == "yes").collect();
        remove_orphans(&mut made, &keep_islands, &done, copper);
        done.extend(made);
    }
    done
}

/// Drops the pieces that reach no pad, via or trace of their signal, directly
/// or through another area of the signal. A signal made of polygons alone
/// keeps every piece.
fn remove_orphans(made: &mut [Pour], keep_islands: &[bool], done: &[Pour], copper: &[Copper]) {
    let groups: std::collections::BTreeSet<(String, u16)> = made.iter().map(|p| (p.signal.clone(), p.layer)).collect();
    for (signal, layer) in groups {
        let bit = layer_bit(layer);
        let own: Vec<&Copper> = copper.iter().filter(|c| c.signal.as_deref() == Some(signal.as_str())).collect();
        if own.is_empty() {
            continue;
        }
        let same = |p: &&Pour| p.signal == signal && p.layer == layer;
        let together: Vec<&Pour> = made.iter().filter(same).chain(done.iter().filter(same)).collect();
        let live: Vec<Indexed> = merged(&together)
            .iter()
            .map(Indexed::new)
            .filter(|whole| own.iter().any(|c| c.layers & bit != 0 && whole.touches(&c.shape)))
            .collect();
        for (pour, &kept) in made.iter_mut().zip(keep_islands) {
            if kept || pour.signal != signal || pour.layer != layer {
                continue;
            }
            pour.pieces.retain(|piece| {
                let corner = Shape { pts: vec![piece[0][0]], r: 0.001 };
                live.iter().any(|whole| whole.touches(&corner))
            });
            pour.empty = pour.pieces.is_empty();
        }
    }
}

fn rank_of(poly: &Node) -> i64 {
    match poly.i("rank") {
        0 => 1,
        r => r,
    }
}

fn make(brd: &Node, rules: &Rules, copper: &[Copper], obstacles: &Obstacles, better: &[Pour], signal: &str, poly: &Node) -> Pour {
    let layer = poly.i("layer") as u16;
    let bit = layer_bit(layer);
    let area = board::outline(poly, &Place::default());
    let width = poly.f("width");
    let isolate = poly.f("isolate");
    let rank = rank_of(poly);
    let mut pour = Pour {
        id: poly.id,
        layer,
        signal: signal.into(),
        rank,
        isolate,
        area: area.clone(),
        width,
        pieces: vec![],
        empty: true,
    };
    if area.len() < 3 {
        return pour;
    }
    let reach = Shape { pts: area.clone(), r: width / 2.0 };
    let box_ = reach.bbox();
    let near = |s: &Shape| {
        let b = s.bbox();
        !(b.0 > box_.2 || b.2 < box_.0 || b.1 > box_.3 || b.3 < box_.1)
    };
    let grown = |s: &Shape, by: f64| Shape { pts: s.pts.clone(), r: s.r + by };
    let own_class = board::class_clearance(brd, Some(signal), None);

    // What must stay free of copper, and the gaps round thermals.
    let mut keep: Vec<Shape> = vec![];
    let mut gaps: Vec<Shape> = vec![];
    let mut thermal_pads: Vec<&Copper> = vec![];
    let thermal_gap = rules.len("slThermalIsolate");
    let thermals = poly.s("thermals") != "no";
    let via_thermals = rules.num("slThermalsForVias") > 0.0;
    for c in copper.iter().filter(|c| c.layers & bit != 0 && c.kind != Kind::Plain) {
        if c.signal.as_deref() != Some(signal) {
            let md = match c.kind {
                Kind::Pad => rules.len("mdWirePad"),
                Kind::Via => rules.len("mdWireVia"),
                _ => rules.len("mdWireWire"),
            };
            let gap = isolate.max(md).max(board::class_clearance(brd, Some(signal), c.signal.as_deref()));
            let s = grown(&c.shape, gap);
            if near(&s) {
                keep.push(s);
            }
        } else if thermals
            && c.thermals
            && (matches!(c.kind, Kind::Pad | Kind::Smd) || (via_thermals && c.kind == Kind::Via))
            && c.shape.gap(&reach) <= 1e-4
        {
            gaps.push(grown(&c.shape, thermal_gap));
            thermal_pads.push(c);
        }
    }
    let bare = isolate.max(rules.len("mdWireWire")).max(own_class);
    let edge = isolate.max(rules.len("mdCopperDimension"));
    for d in &obstacles.drawings {
        let by = match d.layer {
            20 => edge,
            41 if layer == 1 => isolate,
            42 if layer == 16 => isolate,
            l if l == layer && !d.cutout => bare,
            _ => continue,
        };
        // The outline is a line to stay away from, whatever its drawn width.
        let s = if d.layer == 20 && d.shape.pts.len() < 3 {
            Shape { pts: d.shape.pts.clone(), r: by }
        } else {
            grown(&d.shape, by)
        };
        if near(&s) {
            keep.push(s);
        }
    }
    for (at, drill) in &obstacles.holes {
        let s = Shape::disc(*at, drill + 2.0 * isolate.max(rules.len("mdDrill")));
        if near(&s) {
            keep.push(s);
        }
    }
    keep.extend(obstacles.cutouts.iter().filter(|(l, s)| *l == layer && near(s)).map(|(_, s)| s.clone()));

    // Better-ranked polygons of other signals are cut out, with their gap.
    let above: Vec<(&Pour, f64)> = better
        .iter()
        .filter(|b| b.layer == layer && b.rank < rank && b.signal != signal && !b.empty)
        .map(|b| (b, isolate.max(rules.len("mdWireWire")).max(board::class_clearance(brd, Some(signal), Some(&b.signal)))))
        .collect();

    // The thermal gaps come last, so spokes can cross them but nothing else.
    let mut others = vec![];
    for (b, gap) in &above {
        others.extend(contours(&b.pieces));
        for ring in b.pieces.iter().flatten() {
            // Only the edges near this polygon need their gap drawn.
            let edges = (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]));
            others.extend(edges.filter(|(p, q)| near(&Shape::capsule(*p, *q, 2.0 * gap))).map(|(p, q)| stadium(p, q, *gap)));
        }
    }
    let mut clip = vec![];
    for s in &keep {
        cover(s, &mut clip);
    }
    let free = clip.len();
    for s in &gaps {
        cover(s, &mut clip);
    }
    clip.extend(others.iter().cloned());

    let outline_contour: Contour = turned(area.iter().map(|p| [p.0, p.1]).collect());
    let mut edges = vec![];
    if width > 0.0 {
        edges.extend((0..area.len()).map(|i| stadium(area[i], area[(i + 1) % area.len()], width / 2.0)));
    }
    let mut subject = if poly.s("pour") == "hatch" {
        let squares = hatch_squares(box_, poly.fd("spacing", 1.27), width);
        let mut s: Vec<Contour> = apply(vec![outline_contour], &squares, OverlayRule::Difference).into_iter().flatten().collect();
        s.extend(edges);
        apply(s, &[], OverlayRule::Subject).into_iter().flatten().collect::<Vec<_>>()
    } else {
        let mut s = vec![outline_contour];
        s.extend(edges);
        s
    };
    subject = apply(subject, &clip, OverlayRule::Difference).into_iter().flatten().collect();

    // Spokes join thermal pads; whatever must stay free is taken off them.
    let mut arms = vec![];
    for c in thermal_pads {
        // Half the drill of a pad or half the short side of an SMD, kept
        // between one and two polygon widths.
        let wide = c.spoke.max(width).min(2.0 * width).max(0.1);
        let bb = c.shape.bbox();
        let at = c.anchors[0];
        let rx = (bb.2 - bb.0) / 2.0 + thermal_gap + width;
        let ry = (bb.3 - bb.1) / 2.0 + thermal_gap + width;
        for end in [(at.0 - rx, at.1), (at.0 + rx, at.1), (at.0, at.1 - ry), (at.0, at.1 + ry)] {
            if reach.point_dist(end) <= 1e-6 {
                cover(&Shape::capsule(at, end, wide), &mut arms);
            }
        }
    }
    let shapes = if arms.is_empty() {
        apply(subject, &[], OverlayRule::Subject)
    } else {
        clip.truncate(free);
        clip.extend(others);
        let arms: Vec<Contour> = apply(arms, &clip, OverlayRule::Difference).into_iter().flatten().collect();
        apply(subject, &arms, OverlayRule::Union)
    };
    // Hatching is all lines of the polygon's own width already.
    let shapes = if poly.s("pour") == "hatch" { shapes } else { no_slivers(shapes, width) };
    pour.pieces = pieces_of(shapes);
    pour.empty = pour.pieces.is_empty();
    pour
}

/// Takes out what is narrower than `width`, as the original's pour does: it is
/// drawn with lines that wide, so copper only reaches where such a line fits.
fn no_slivers(shapes: Vec<Vec<Contour>>, width: f64) -> Vec<Vec<Contour>> {
    // A hair under half the width, so that spokes exactly that wide stay.
    let half = width / 2.0 - 0.003;
    if half <= 0.0 || shapes.is_empty() {
        return shapes;
    }
    let round = |by: f64| OutlineStyle::new(by).line_join(LineJoin::Round(std::f64::consts::PI / 8.0));
    // Shrink by half the width, grow back, and stay within what was there.
    let core = shapes.outline(&round(-half));
    if core.is_empty() {
        return core;
    }
    let grown = core.outline(&round(half));
    let flat = |s: &[Vec<Contour>]| s.iter().flatten().cloned().collect::<Vec<Contour>>();
    apply(flat(&grown), &flat(&shapes), OverlayRule::Intersect)
}

/// The square openings of a hatched pour: lines `width` wide, `spacing` apart.
fn hatch_squares(b: (f64, f64, f64, f64), spacing: f64, width: f64) -> Vec<Contour> {
    let open = spacing - width;
    // Too fine to matter, or too many to draw: pour it solid.
    if open <= 0.02 || (b.2 - b.0) * (b.3 - b.1) / (spacing * spacing) > 40_000.0 {
        return vec![];
    }
    let mut out = vec![];
    let mut x = (b.0 / spacing).floor() * spacing;
    while x < b.2 {
        let mut y = (b.1 / spacing).floor() * spacing;
        while y < b.3 {
            let (x0, y0) = (x + width / 2.0, y + width / 2.0);
            out.push(vec![[x0, y0], [x0 + open, y0], [x0 + open, y0 + open], [x0, y0 + open]]);
            y += spacing;
        }
        x += spacing;
    }
    out
}

/// Polygons of one rank and different signals that run into each other: the
/// original leaves these to the design rule check, and they would short.
pub fn clashes(brd: &Node, rules: &Rules, pours: &[Pour]) -> Vec<(String, String, u16, Pt)> {
    let mut out = vec![];
    for (i, a) in pours.iter().enumerate() {
        for b in &pours[i + 1..] {
            if a.layer != b.layer || a.rank != b.rank || a.signal == b.signal || a.empty || b.empty {
                continue;
            }
            let gap = rules
                .len("mdWireWire")
                .max(a.isolate)
                .max(b.isolate)
                .max(board::class_clearance(brd, Some(&a.signal), Some(&b.signal)));
            let mut other = contours(&b.pieces);
            for ring in b.pieces.iter().flatten() {
                other.extend((0..ring.len()).map(|i| stadium(ring[i], ring[(i + 1) % ring.len()], (gap - 0.002).max(0.0))));
            }
            let common = apply(contours(&a.pieces), &other, OverlayRule::Intersect);
            if let Some(p) = common.first().and_then(|s| s.first()).and_then(|c| c.first()) {
                out.push((a.signal.clone(), b.signal.clone(), a.layer, (p[0], p[1])));
            }
        }
    }
    out
}

/// A calculated polygon, kept until it is calculated again.
pub struct Filled {
    outline: String,
    settings: String,
    pour: Pour,
}

fn polygons(brd: &Node) -> impl Iterator<Item = (&str, &Node)> {
    brd.list("signals").iter().flat_map(|s| s.children.iter().filter(|c| c.tag == "polygon").map(move |p| (s.s("name"), p)))
}

/// Where the polygon runs: changing this turns it back into an outline.
fn outline_of(poly: &Node) -> String {
    poly.children.iter().filter(|c| c.tag == "vertex").map(|v| format!("{} {} {};", v.s("x"), v.s("y"), v.s("curve"))).collect()
}

/// How it pours: changing this recalculates a polygon that is showing copper.
fn settings_of(signal: &str, poly: &Node) -> String {
    ["layer", "width", "isolate", "rank", "pour", "thermals", "orphans", "spacing"]
        .iter()
        .fold(signal.to_string(), |a, k| a + "|" + poly.s(k))
}

pub fn calculate(brd: &Node) -> HashMap<u64, Filled> {
    let mut pours: HashMap<u64, Pour> = all(brd).into_iter().map(|p| (p.id, p)).collect();
    polygons(brd)
        .filter_map(|(signal, poly)| {
            let pour = pours.remove(&poly.id)?;
            Some((poly.id, Filled { outline: outline_of(poly), settings: settings_of(signal, poly), pour }))
        })
        .collect()
}

/// The copper of each polygon as far as it is known without pouring again:
/// what it showed when last calculated, or else its whole outline.
pub fn current(brd: &Node, filled: &HashMap<u64, Filled>) -> Vec<Pour> {
    polygons(brd)
        .filter(|(_, p)| layer_bit(p.i("layer") as u16) != 0 && p.s("pour") != "cutout")
        .map(|(signal, poly)| match filled.get(&poly.id) {
            Some(f) if f.outline == outline_of(poly) && f.settings == settings_of(signal, poly) => f.pour.clone(),
            _ => {
                let area = board::outline(poly, &Place::default());
                Pour {
                    id: poly.id,
                    layer: poly.i("layer") as u16,
                    signal: signal.into(),
                    rank: rank_of(poly),
                    isolate: poly.f("isolate"),
                    width: poly.f("width"),
                    pieces: if area.len() < 3 { vec![] } else { vec![vec![area.clone()]] },
                    empty: area.len() < 3,
                    area,
                }
            }
        })
        .collect()
}

/// The polygons that show copper now.
pub fn shown(brd: &Node, filled: &mut HashMap<u64, Filled>) -> Vec<Pour> {
    let (mut out, mut changed) = (vec![], vec![]);
    for (signal, poly) in polygons(brd) {
        match filled.get(&poly.id) {
            Some(f) if f.outline == outline_of(poly) => {
                if f.settings == settings_of(signal, poly) {
                    out.push(f.pour.clone());
                } else {
                    changed.push(poly.id);
                }
            }
            _ => {}
        }
    }
    if !changed.is_empty() {
        let mut fresh = calculate(brd);
        for id in changed {
            match fresh.remove(&id) {
                Some(f) => {
                    out.push(f.pour.clone());
                    filled.insert(id, f);
                }
                None => {
                    filled.remove(&id);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod sliver_tests {
    use super::*;

    #[test]
    fn narrow_necks_go_and_the_rest_stays() {
        let area = |s: &[Vec<Contour>]| {
            s.iter().flatten().map(|c| signed_area(&c.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>())).sum::<f64>()
        };
        let square = |x: f64, y: f64, w: f64, h: f64| vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        // Two blocks joined by a neck thinner than the line: they part.
        let joined = apply(vec![square(0.0, 0.0, 3.0, 3.0), square(3.0, 1.4, 1.0, 0.2), square(4.0, 0.0, 3.0, 3.0)], &[], OverlayRule::Subject);
        assert_eq!(joined.len(), 1);
        let parted = no_slivers(joined, 0.4);
        assert_eq!(parted.len(), 2);
        assert!((area(&parted) - 18.0).abs() < 0.2, "{}", area(&parted));
        // A frame 1 mm wide round a hole is left as it was, corners rounded.
        let frame = apply(vec![square(0.0, 0.0, 10.0, 10.0)], &[square(1.0, 1.0, 8.0, 8.0)], OverlayRule::Difference);
        let kept = no_slivers(frame.clone(), 0.4);
        assert_eq!((kept.len(), kept[0].len()), (1, 2));
        assert!((area(&kept) - area(&frame)).abs() < 0.1, "{} {}", area(&kept), area(&frame));
        // A spoke exactly as wide as the line stays.
        let spoke = apply(vec![square(0.0, 0.0, 3.0, 3.0), square(3.0, 1.3, 1.0, 0.4), square(4.0, 0.0, 3.0, 3.0)], &[], OverlayRule::Subject);
        assert_eq!(no_slivers(spoke, 0.4).len(), 1);
    }
}
