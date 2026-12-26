//! The board's material as closed rings: its outline less the drill holes and
//! milled cut-outs. Round holes stay true arcs, so overlapping holes and holes
//! bitten out of the edge come out exactly.

use crate::geom::*;
use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};

/// What a wall of the board is: its edge, a plated hole or a bare one.
pub const EDGE: u8 = 0;
pub const PLATED: u8 = 1;
pub const BARE: u8 = 2;

pub struct Circle {
    pub c: Pt,
    pub r: f64,
    pub kind: u8,
}

/// One corner of a ring and the side that leaves it: straight, or an arc
/// turning clockwise about a centre with a radius.
#[derive(Clone, Copy)]
pub struct Corner {
    pub at: Pt,
    pub bend: Option<(Pt, f64)>,
    pub kind: u8,
}

pub type Ring = Vec<Corner>;

/// How far a side turns, clockwise, from `a` to `b` about `c`.
fn sweep(c: Pt, a: Pt, b: Pt) -> f64 {
    let from = (a.1 - c.1).atan2(a.0 - c.0);
    let to = (b.1 - c.1).atan2(b.0 - c.0);
    (from - to).rem_euclid(TAU)
}

/// The ring as points, arcs cut into steps of at most `step` radians, each
/// with the kind of the side that leaves it.
pub fn points(ring: &[Corner], step: f64) -> Vec<(Pt, u8)> {
    let mut out = vec![];
    for (i, k) in ring.iter().enumerate() {
        out.push((k.at, k.kind));
        if let Some((c, r)) = k.bend {
            let turn = sweep(c, k.at, ring[(i + 1) % ring.len()].at);
            let n = (turn / step).ceil().max(1.0) as usize;
            let from = (k.at.1 - c.1).atan2(k.at.0 - c.0);
            for j in 1..n {
                let t = from - turn * j as f64 / n as f64;
                out.push(((c.0 + r * t.cos(), c.1 + r * t.sin()), k.kind));
            }
        }
    }
    out
}

pub fn area(points: &[Pt]) -> f64 {
    (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
}

struct Piece {
    from: usize,
    to: usize,
    bend: Option<(Pt, f64)>,
    kind: u8,
}

/// Points closer than a ten-thousandth of a millimetre are one.
#[derive(Default)]
struct Nodes {
    at: Vec<Pt>,
    seen: HashMap<(i64, i64), usize>,
}

impl Nodes {
    fn node(&mut self, p: Pt) -> usize {
        let (x, y) = ((p.0 * 1e4).round() as i64, (p.1 * 1e4).round() as i64);
        let near = (-1..=1)
            .flat_map(|i| (-1..=1).map(move |j| (x + i, y + j)))
            .find_map(|k| self.seen.get(&k).copied().filter(|&n| dist(self.at[n], p) < 1.5e-4));
        near.unwrap_or_else(|| {
            self.at.push(p);
            self.seen.insert((x, y), self.at.len() - 1);
            self.at.len() - 1
        })
    }
}

/// The direction a side sets off in, or arrives in.
fn heading(at: &[Pt], p: &Piece, end: bool) -> f64 {
    let point = at[if end { p.to } else { p.from }];
    match p.bend {
        // Clockwise round the centre.
        Some((c, _)) => (point.1 - c.1).atan2(point.0 - c.0) - PI / 2.0,
        None => (at[p.to].1 - at[p.from].1).atan2(at[p.to].0 - at[p.from].0),
    }
}

/// Each piece of material: its outer ring (anticlockwise), then the rings of
/// the holes through it (clockwise). `outline` loops nest, a loop within a loop
/// being a cut-out; `cutouts` are removed wherever they lie.
pub fn cut(outline: &[Vec<Pt>], cutouts: &[Vec<Pt>], circles: &[Circle]) -> Vec<Vec<Ring>> {
    // Holes drilled twice count once, and holes that only just touch are
    // pulled a hair apart so that the solid stays sound.
    let mut round: Vec<(Pt, f64, u8)> = vec![];
    let mut sorted: Vec<&Circle> = circles.iter().filter(|c| c.r > 0.005).collect();
    sorted.sort_by(|a, b| b.r.total_cmp(&a.r));
    for c in sorted {
        let mut r = c.r;
        let mut inside_another = false;
        for o in &mut round {
            let d = dist(o.0, c.c);
            if d + r <= o.1 + 0.001 {
                inside_another = true;
                if c.kind == PLATED {
                    o.2 = PLATED;
                }
                break;
            }
            if (d - (o.1 + r)).abs() < 0.001 {
                r -= 0.002;
            }
        }
        if !inside_another {
            round.push((c.c, r, c.kind));
        }
    }

    let holds = |poly: &[Pt], b: &(f64, f64, f64, f64), p: Pt| p.0 >= b.0 && p.0 <= b.2 && p.1 >= b.1 && p.1 <= b.3 && inside(poly, p);
    let boxed = |l: &Vec<Pt>| l.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
    let outer: Vec<_> = outline.iter().map(|l| (l, boxed(l))).collect();
    let inner: Vec<_> = cutouts.iter().map(|l| (l, boxed(l))).collect();
    let material = |p: Pt| {
        outer.iter().filter(|(l, b)| holds(l, b, p)).count() % 2 == 1
            && !inner.iter().any(|(l, b)| holds(l, b, p))
            && !round.iter().any(|(c, r, _)| dist(*c, p) < *r)
    };

    // Every side, and where other sides and holes cross it.
    let segments: Vec<(Pt, Pt, u8)> = outline
        .iter()
        .map(|l| (l, EDGE))
        .chain(cutouts.iter().map(|l| (l, BARE)))
        .flat_map(|(l, kind)| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()], kind)))
        .filter(|s| dist(s.0, s.1) > 1e-4)
        .collect();
    let mut along: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; segments.len()];
    let mut angles: Vec<Vec<f64>> = vec![vec![]; round.len()];
    let cross = |a: Pt, b: Pt| a.0 * b.1 - a.1 * b.0;
    let span = |s: &(Pt, Pt, u8)| (s.0 .0.min(s.1 .0) - 1e-3, s.0 .1.min(s.1 .1) - 1e-3, s.0 .0.max(s.1 .0) + 1e-3, s.0 .1.max(s.1 .1) + 1e-3);
    let spans: Vec<_> = segments.iter().map(span).collect();
    for (i, &(a, b, _)) in segments.iter().enumerate() {
        let r = sub(b, a);
        let length = dist(a, b);
        for (j, &(c, d, _)) in segments.iter().enumerate() {
            let (x, y) = (spans[i], spans[j]);
            if i == j || x.0 > y.2 || y.0 > x.2 || x.1 > y.3 || y.1 > x.3 {
                continue;
            }
            let s = sub(d, c);
            let denom = cross(r, s);
            if denom.abs() > 1e-9 * length * dist(c, d) {
                let t = cross(sub(c, a), s) / denom;
                let u = cross(sub(c, a), r) / denom;
                if (-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-6..=1.0 + 1e-6).contains(&u) {
                    along[i].push(t.clamp(0.0, 1.0));
                }
            } else if cross(sub(c, a), r).abs() / length < 1e-4 {
                for p in [c, d] {
                    let t = ((p.0 - a.0) * r.0 + (p.1 - a.1) * r.1) / (length * length);
                    if (0.0..=1.0).contains(&t) {
                        along[i].push(t);
                    }
                }
            }
        }
        for (k, &(c, radius, _)) in round.iter().enumerate() {
            let x = spans[i];
            if c.0 + radius < x.0 || c.0 - radius > x.2 || c.1 + radius < x.1 || c.1 - radius > x.3 {
                continue;
            }
            let f = sub(a, c);
            let (qa, qb, qc) = (length * length, 2.0 * (f.0 * r.0 + f.1 * r.1), f.0 * f.0 + f.1 * f.1 - radius * radius);
            let disc = qb * qb - 4.0 * qa * qc;
            if disc <= 0.0 {
                continue;
            }
            for t in [(-qb - disc.sqrt()) / (2.0 * qa), (-qb + disc.sqrt()) / (2.0 * qa)] {
                if (-1e-7..=1.0 + 1e-7).contains(&t) {
                    let t = t.clamp(0.0, 1.0);
                    along[i].push(t);
                    angles[k].push((a.1 + r.1 * t - c.1).atan2(a.0 + r.0 * t - c.0).rem_euclid(TAU));
                }
            }
        }
    }
    for i in 0..round.len() {
        for j in i + 1..round.len() {
            let ((a, ra, _), (b, rb, _)) = (round[i], round[j]);
            let d = dist(a, b);
            if d >= ra + rb || d <= (ra - rb).abs() || d < 1e-9 {
                continue;
            }
            let x = (ra * ra - rb * rb + d * d) / (2.0 * d);
            let h = (ra * ra - x * x).max(0.0).sqrt();
            let u = ((b.0 - a.0) / d, (b.1 - a.1) / d);
            for side in [-h, h] {
                let p = (a.0 + u.0 * x - u.1 * side, a.1 + u.1 * x + u.0 * side);
                angles[i].push((p.1 - a.1).atan2(p.0 - a.0).rem_euclid(TAU));
                angles[j].push((p.1 - b.1).atan2(p.0 - b.0).rem_euclid(TAU));
            }
        }
    }

    // Keep the stretches with material on exactly one side, facing left.
    let mut nodes = Nodes::default();
    let mut pieces: Vec<Piece> = vec![];
    let mut had: HashSet<(usize, usize, i64, i64)> = HashSet::new();
    let mut keep = |pieces: &mut Vec<Piece>, p: Piece| {
        let bend = p.bend.map_or((i64::MIN, i64::MIN), |(c, _)| ((c.0 * 1e3).round() as i64, (c.1 * 1e3).round() as i64));
        if p.from != p.to && had.insert((p.from, p.to, bend.0, bend.1)) {
            pieces.push(p);
        }
    };
    let eps = 2e-5;
    for (i, &(a, b, kind)) in segments.iter().enumerate() {
        let t = &mut along[i];
        t.sort_by(f64::total_cmp);
        let length = dist(a, b);
        let normal = ((a.1 - b.1) / length * eps, (b.0 - a.0) / length * eps);
        let point = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        for w in t.windows(2) {
            if (w[1] - w[0]) * length < 1e-4 {
                continue;
            }
            let mid = point((w[0] + w[1]) / 2.0);
            let left = material((mid.0 + normal.0, mid.1 + normal.1));
            let right = material((mid.0 - normal.0, mid.1 - normal.1));
            if left != right {
                let (from, to) = (nodes.node(point(w[0])), nodes.node(point(w[1])));
                let (from, to) = if left { (from, to) } else { (to, from) };
                keep(&mut pieces, Piece { from, to, bend: None, kind });
            }
        }
    }
    for (k, &(c, r, kind)) in round.iter().enumerate() {
        let cuts = &mut angles[k];
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() * r < 1e-4);
        if cuts.len() > 1 && (cuts[0] + TAU - cuts[cuts.len() - 1]) * r < 1e-4 {
            cuts.pop();
        }
        if cuts.is_empty() {
            cuts.push(0.0);
        }
        let point = |t: f64| (c.0 + r * t.cos(), c.1 + r * t.sin());
        for i in 0..cuts.len() {
            let from = cuts[i];
            let to = if i + 1 < cuts.len() { cuts[i + 1] } else { cuts[0] + TAU };
            // No side turns more than half way, so two ends fix it.
            let n = ((to - from) / PI - 1e-9).ceil().max(1.0) as usize;
            for j in 0..n {
                let (a, b) = (from + (to - from) * j as f64 / n as f64, from + (to - from) * (j + 1) as f64 / n as f64);
                let mid = (a + b) / 2.0;
                if material((c.0 + (r + eps) * mid.cos(), c.1 + (r + eps) * mid.sin())) {
                    let (start, end) = (nodes.node(point(b)), nodes.node(point(a)));
                    keep(&mut pieces, Piece { from: start, to: end, bend: Some((c, r)), kind });
                }
            }
        }
    }

    // Join the stretches into rings.
    let mut leaving: Vec<Vec<usize>> = vec![vec![]; nodes.at.len()];
    for (i, p) in pieces.iter().enumerate() {
        leaving[p.from].push(i);
    }
    let mut used = vec![false; pieces.len()];
    let mut rings: Vec<(Ring, Vec<Pt>, f64)> = vec![];
    for first in 0..pieces.len() {
        if used[first] {
            continue;
        }
        let mut chain = vec![first];
        used[first] = true;
        let mut here = first;
        while pieces[here].to != pieces[first].from {
            // Where rings meet, turn as sharply as possible.
            let back = heading(&nodes.at, &pieces[here], true) + PI;
            let turn = |i: usize| {
                let d = (back - heading(&nodes.at, &pieces[i], false)).rem_euclid(TAU);
                if d < 1e-9 { TAU } else { d }
            };
            let Some(next) = leaving[pieces[here].to].iter().copied().filter(|&i| !used[i]).min_by(|&a, &b| turn(a).total_cmp(&turn(b))) else { break };
            used[next] = true;
            chain.push(next);
            here = next;
        }
        if pieces[here].to != pieces[first].from {
            continue;
        }
        let ring: Ring = chain.iter().map(|&i| Corner { at: nodes.at[pieces[i].from], bend: pieces[i].bend, kind: pieces[i].kind }).collect();
        let outline: Vec<Pt> = points(&ring, PI / 8.0).into_iter().map(|p| p.0).collect();
        let size = area(&outline);
        if outline.len() > 2 && size.abs() > 1e-5 {
            rings.push((ring, outline, size));
        }
    }

    // Each hole belongs to the smallest piece of material around it.
    let (holes, mut outers): (Vec<_>, Vec<_>) = rings.into_iter().partition(|r| r.2 < 0.0);
    outers.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut out: Vec<Vec<Ring>> = outers.iter().map(|o| vec![o.0.clone()]).collect();
    for h in holes {
        if let Some(i) = outers.iter().position(|o| o.2 > -h.2 && inside(&o.1, h.1[0])) {
            out[i].push(h.0);
        }
    }
    out
}
