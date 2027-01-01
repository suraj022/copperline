//! The Optimize button: traces, other copper lines and net lines made as few
//! straight pieces as they can be without coming apart or breaking a clearance.
//! Only electrical layers are touched; drawings are left as they are.

use crate::board::{self, layer_bit, Copper, Kind};
use crate::edit::{Project, View};
use crate::geom::*;
use crate::model::*;
use crate::xml::Node;
use serde::Serialize;
use std::collections::HashSet;

#[derive(Default, Serialize, Debug)]
pub struct Optimized {
    /// Pieces of line that are gone.
    pub removed: usize,
    /// Loose ends moved onto what they nearly touched.
    pub closed: usize,
}

/// What the lines being tidied must respect.
struct Around<'a> {
    /// How far apart or out of line two pieces may be and still be made one.
    reach: f64,
    /// Points a line stays put at, with the layers they are on.
    pins: Vec<(Pt, u32)>,
    /// Copper a line has to keep touching.
    pads: Vec<(Shape, u32)>,
    /// Whether a new straight piece would be in nothing's way.
    clear: Box<dyn Fn(Pt, Pt, f64, i64) -> bool + 'a>,
    /// Whether small steps and kinks may be taken out, which changes the shape.
    reshape: bool,
}

const ALL_LAYERS: u32 = u32::MAX;

fn layers_of(w: &Node) -> u32 {
    match w.i("layer") {
        l @ 1..=16 => layer_bit(l as u16),
        _ => ALL_LAYERS,
    }
}

/// A line that carries current: copper (layers 1 to 16) or a net (91). Airwires
/// and drawings are not.
fn line(w: &Node) -> bool {
    w.tag == "wire" && matches!(w.i("layer"), 1..=16 | 91)
}

fn straight(w: &Node) -> bool {
    line(w) && w.f("curve") == 0.0
}

fn alike(a: &Node, b: &Node) -> bool {
    a.i("layer") == b.i("layer") && (a.f("width") - b.f("width")).abs() < 1e-6 && a.get("style") == b.get("style") && a.get("cap") == b.get("cap")
}

fn unit(v: Pt) -> Pt {
    let n = v.0.hypot(v.1);
    if n < 1e-12 {
        (0.0, 0.0)
    } else {
        (v.0 / n, v.1 / n)
    }
}

fn dot(a: Pt, b: Pt) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn cross(a: Pt, b: Pt) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn set_end(w: &mut Node, second: bool, p: Pt) {
    let k = if second { ("x2", "y2") } else { ("x1", "y1") };
    w.setf(k.0, p.0);
    w.setf(k.1, p.1);
}

/// Along a multiple of 45°.
fn squared(a: Pt, b: Pt) -> bool {
    let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
    dx < 1e-3 || dy < 1e-3 || (dx - dy).abs() < 1e-3
}

fn ends_at(list: &[Node], q: Pt, layer: i64) -> Vec<usize> {
    (0..list.len())
        .filter(|&i| {
            let w = &list[i];
            line(w) && w.i("layer") == layer && (same(ends(w).0, q) || same(ends(w).1, q))
        })
        .collect()
}

fn junction(list: &[Node], q: Pt) -> bool {
    list.iter().any(|j| j.tag == "junction" && same((j.f("x"), j.f("y")), q))
}

fn held(list: &[Node], around: &Around, q: Pt, layers: u32) -> bool {
    around.pins.iter().any(|(p, l)| l & layers != 0 && same(*p, q))
        || around.pads.iter().any(|(s, l)| l & layers != 0 && s.point_dist(q) < 1e-3)
        || junction(list, q)
}

/// Moves ends that touch nothing onto an end or a pin that is nearly there.
fn close_gaps(list: &mut Vec<Node>, chosen: &HashSet<u64>, around: &Around, done: &mut Optimized) {
    let mut i = 0;
    while i < list.len() {
        if !straight(&list[i]) || !(chosen.is_empty() || chosen.contains(&list[i].id)) {
            i += 1;
            continue;
        }
        for second in [false, true] {
            let w = &list[i];
            let (a, b) = ends(w);
            let (q, other) = if second { (b, a) } else { (a, b) };
            let (layer, layers) = (w.i("layer"), layers_of(w));
            if ends_at(list, q, layer).len() > 1 || held(list, around, q, layers) {
                continue;
            }
            let ends_near = list
                .iter()
                .enumerate()
                .filter(|(j, x)| *j != i && line(x) && x.i("layer") == layer)
                .flat_map(|(_, x)| [ends(x).0, ends(x).1]);
            let pins = around.pins.iter().filter(|(_, l)| l & layers != 0).map(|p| p.0);
            let target = ends_near
                .chain(pins)
                .filter(|t| !same(*t, q) && !same(*t, other) && dist(*t, q) <= around.reach)
                .min_by(|x, y| dist(*x, q).total_cmp(&dist(*y, q)));
            if let Some(t) = target {
                set_end(&mut list[i], second, t);
                done.closed += 1;
            }
        }
        i += 1;
    }
}

/// Drops pieces of no length, and makes one of two that lie over each other.
fn overlaps(list: &mut Vec<Node>, chosen: &HashSet<u64>, around: &Around, done: &mut Optimized) {
    let before = list.len();
    list.retain(|w| !(straight(w) && dist(ends(w).0, ends(w).1) < 1e-3));
    done.removed += before - list.len();
    loop {
        let mut found = None;
        'search: for i in 0..list.len() {
            let w = &list[i];
            if !straight(w) {
                continue;
            }
            let (a, b) = ends(w);
            let u = unit(sub(b, a));
            let long = dist(a, b);
            for j in 0..list.len() {
                let x = &list[j];
                if i == j || !straight(x) || !alike(w, x) || !(chosen.is_empty() || chosen.contains(&w.id) || chosen.contains(&x.id)) {
                    continue;
                }
                let (c, e) = ends(x);
                if cross(u, sub(c, a)).abs() > 1e-3 || cross(u, sub(e, a)).abs() > 1e-3 {
                    continue;
                }
                let (s, t) = (dot(u, sub(c, a)), dot(u, sub(e, a)));
                let (low, high) = (s.min(t), s.max(t));
                if high.min(long) - low.max(0.0) <= 1e-3 {
                    continue;
                }
                let from = if low < 0.0 { if s < t { c } else { e } } else { a };
                let to = if high > long { if s > t { c } else { e } } else { b };
                // An end that would fall inside the joined piece must join nothing else.
                let needed = [a, b, c, e].into_iter().any(|q| {
                    !same(q, from) && !same(q, to) && (held(list, around, q, layers_of(w)) || ends_at(list, q, w.i("layer")).iter().any(|&k| k != i && k != j))
                });
                if !needed {
                    found = Some((i, j, from, to));
                    break 'search;
                }
            }
        }
        let Some((i, j, from, to)) = found else { return };
        set_end(&mut list[i], false, from);
        set_end(&mut list[i], true, to);
        list.remove(j);
        done.removed += 1;
    }
}

/// A run of pieces with nothing else joining between its ends: the corner
/// points, and the wires that make it.
fn runs(list: &[Node], around: &Around) -> Vec<(Vec<Pt>, Vec<u64>)> {
    let next = |at: Pt, from: usize, used: &HashSet<u64>| -> Option<usize> {
        let w = &list[from];
        if held(list, around, at, layers_of(w)) {
            return None;
        }
        let here = ends_at(list, at, w.i("layer"));
        let [a, b] = here.as_slice() else { return None };
        let other = if *a == from { *b } else { *a };
        let x = &list[other];
        (straight(x) && alike(w, x) && !used.contains(&x.id)).then_some(other)
    };
    let mut used = HashSet::new();
    let mut out = vec![];
    for start in 0..list.len() {
        if !straight(&list[start]) || !used.insert(list[start].id) {
            continue;
        }
        let (a, b) = ends(&list[start]);
        let mut points = std::collections::VecDeque::from([a, b]);
        let mut members = vec![list[start].id];
        for forward in [true, false] {
            let mut current = start;
            loop {
                let tip = if forward { points[points.len() - 1] } else { points[0] };
                let Some(n) = next(tip, current, &used) else { break };
                let (c, e) = ends(&list[n]);
                let far = if same(c, tip) { e } else { c };
                if forward {
                    points.push_back(far);
                } else {
                    points.push_front(far);
                }
                used.insert(list[n].id);
                members.push(list[n].id);
                current = n;
            }
        }
        if members.len() > 1 {
            out.push((points.into_iter().collect(), members));
        }
    }
    out
}

/// One simpler form of the run, or None when there is nothing left to take out.
/// The gentlest changes come first.
fn simpler(p: &[Pt], free: (bool, bool), width: f64, layer: i64, around: &Around) -> Option<Vec<Pt>> {
    let n = p.len() - 1;
    let fits = |new: &[Pt]| {
        let fresh = new.windows(2).filter(|s| !p.windows(2).any(|o| same(o[0], s[0]) && same(o[1], s[1])));
        fresh.into_iter().all(|s| (around.clear)(s[0], s[1], width, layer))
            && around.pads.iter().all(|(shape, l)| {
                let on = if (1..=16).contains(&layer) { layer_bit(layer as u16) } else { ALL_LAYERS };
                let touches = |line: &[Pt]| line.windows(2).any(|s| shape.gap(&Shape::capsule(s[0], s[1], width)) <= 1e-6);
                l & on == 0 || !touches(p) || touches(new)
            })
    };
    let joined = |i: usize, j: usize| {
        let mut new = p[..=i].to_vec();
        new.extend_from_slice(&p[j..]);
        new
    };
    // Straight on: the drawing does not change at all.
    for v in 1..n {
        let (u, w) = (sub(p[v], p[v - 1]), sub(p[v + 1], p[v]));
        if cross(unit(u), unit(w)).abs() < 1e-6 && dot(u, w) > 0.0 {
            return Some(joined(v - 1, v + 1));
        }
    }
    if !around.reshape {
        return None;
    }
    let near = |i: usize, j: usize| !same(p[i], p[j]) && p[i + 1..j].iter().all(|q| seg_point(p[i], p[j], *q) <= around.reach);
    // One piece along 0, 45 or 90 degrees does for several.
    for i in 0..n {
        for j in (i + 2..=n).rev() {
            if squared(p[i], p[j]) && near(i, j) {
                let new = joined(i, j);
                if fits(&new) {
                    return Some(new);
                }
            }
        }
    }
    // A small step between two parallel pieces: bring one onto the other's line.
    for k in 0..n {
        for m in [k + 2, k + 3] {
            if m >= n {
                continue;
            }
            let (u, v) = (unit(sub(p[k + 1], p[k])), unit(sub(p[m + 1], p[m])));
            let off = cross(u, sub(p[m], p[k]));
            let middle: f64 = p[k + 1..=m].windows(2).map(|s| dist(s[0], s[1])).sum();
            if cross(u, v).abs() > 1e-4 || dot(u, v) < 0.0 || off.abs() < 1e-4 || off.abs() > around.reach || middle > 4.0 * around.reach {
                continue;
            }
            let shift = (-u.1 * off, u.0 * off);
            // Where the piece next along meets the line moved to.
            let meet = |a: Pt, b: Pt, on: Pt| {
                let d = sub(b, a);
                let den = cross(d, u);
                (den.abs() > 1e-9).then(|| add(a, (d.0 * cross(sub(on, a), u) / den, d.1 * cross(sub(on, a), u) / den)))
            };
            // The first piece moves over to the second.
            let moved = if k > 0 {
                meet(p[k - 1], p[k], p[m]).filter(|q| dot(sub(*q, p[k - 1]), sub(p[k], p[k - 1])) > 0.0)
            } else {
                free.0.then(|| add(p[0], shift))
            };
            if let Some(q) = moved.filter(|q| dot(sub(p[m + 1], *q), u) > 0.0) {
                let mut new = p[..k].to_vec();
                new.push(q);
                new.extend_from_slice(&p[m + 1..]);
                if fits(&new) {
                    return Some(new);
                }
            }
            // Or the second over to the first.
            let moved = if m + 2 <= n {
                meet(p[m + 2], p[m + 1], p[k]).filter(|q| dot(sub(p[m + 2], *q), sub(p[m + 2], p[m + 1])) > 0.0)
            } else {
                free.1.then(|| sub(p[n], shift))
            };
            if let Some(q) = moved.filter(|q| dot(sub(*q, p[k]), u) > 0.0) {
                let mut new = p[..=k].to_vec();
                new.push(q);
                new.extend_from_slice(&p[m + 2..]);
                if fits(&new) {
                    return Some(new);
                }
            }
        }
    }
    // What is left nearly in line, between points that cannot move, becomes one
    // piece a few degrees off. A mitred corner is not nearly in line.
    for i in 0..n {
        for j in (i + 2..=n).rev() {
            if !near(i, j) {
                continue;
            }
            let way = unit(sub(p[j], p[i]));
            let along = |s: usize| dot(unit(sub(p[s + 1], p[s])), way) > 5f64.to_radians().cos();
            if along(i) && along(j - 1) {
                let new = joined(i, j);
                if fits(&new) {
                    return Some(new);
                }
            }
        }
    }
    None
}

fn tidy(list: &mut Vec<Node>, chosen: &HashSet<u64>, around: &Around, done: &mut Optimized) {
    close_gaps(list, chosen, around, done);
    overlaps(list, chosen, around, done);
    for (mut points, members) in runs(list, around) {
        if !(chosen.is_empty() || members.iter().any(|m| chosen.contains(m))) {
            continue;
        }
        let Some(first) = list.iter().find(|w| w.id == members[0]).cloned() else { continue };
        let (width, layer) = (first.f("width"), first.i("layer"));
        let loose = |q: Pt| ends_at(list, q, layer).len() == 1 && !held(list, around, q, layers_of(&first));
        let free = (loose(points[0]), loose(points[points.len() - 1]));
        let mut changed = false;
        while points.len() > 2 {
            let Some(next) = simpler(&points, free, width, layer, around) else { break };
            points = next;
            changed = true;
        }
        if !changed {
            continue;
        }
        // The first pieces of the run are kept, with their settings and names.
        let keep = &members[..points.len() - 1];
        for (id, pair) in keep.iter().zip(points.windows(2)) {
            if let Some(w) = list.iter_mut().find(|w| w.id == *id) {
                set_end(w, false, pair[0]);
                set_end(w, true, pair[1]);
            }
        }
        list.retain(|w| !members[keep.len()..].contains(&w.id));
        done.removed += members.len() - keep.len();
    }
}

/// Copper drawn outside any signal: joined up, but never given another shape.
fn drawn(reach: f64) -> Around<'static> {
    Around { reach, pins: vec![], pads: vec![], clear: Box::new(|_, _, _, _| true), reshape: false }
}

/// Tidies the board or the sheet shown. `ids` limits it to the lines chosen;
/// when empty everything is taken.
pub fn lines(p: &mut Project, view: View, sheet: usize, reach: f64, ids: &[u64]) -> Result<Optimized, String> {
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        let chosen: HashSet<u64> = ids.iter().copied().collect();
        let mut done = Optimized::default();
        if view == View::Brd {
            let rules = Rules::of(Some(body));
            let holes = board::holes(body);
            let edges: Vec<Shape> = board::drawings(body).into_iter().filter(|d| d.layer == 20).map(|d| d.shape).collect();
            let count = body.list("signals").len();
            let mut copper: Vec<Copper> = board::copper(body, &rules);
            for i in 0..count {
                let signal = &body.list("signals")[i];
                if !(chosen.is_empty() || signal.children.iter().any(|c| chosen.contains(&c.id))) {
                    continue;
                }
                let name = signal.s("name").to_string();
                let mut list = signal.children.clone();
                let own = |c: &&Copper| c.signal.as_deref() == Some(name.as_str()) && matches!(c.kind, Kind::Pad | Kind::Smd | Kind::Via);
                let before = (done.removed, done.closed);
                {
                    let around = Around {
                        reach,
                        pins: copper.iter().filter(own).flat_map(|c| c.anchors.iter().map(|a| (*a, c.layers))).collect(),
                        pads: copper.iter().filter(own).map(|c| (c.shape.clone(), c.layers)).collect(),
                        clear: Box::new(|a, b, width, layer| {
                            let t = Shape::capsule(a, b, width);
                            let bit = layer_bit(layer as u16);
                            copper
                                .iter()
                                .filter(|c| c.layers & bit != 0 && c.signal.as_deref() != Some(name.as_str()))
                                .all(|c| t.gap(&c.shape) >= crate::extra::needed(&rules, body, &name, c) - 1e-4)
                                && holes.iter().all(|(at, d)| t.gap(&Shape::disc(*at, *d)) >= rules.len("mdDrill") - 1e-4)
                                && edges.iter().all(|e| t.gap(e) >= rules.len("mdCopperDimension") - 1e-4)
                        }),
                        reshape: true,
                    };
                    tidy(&mut list, &chosen, &around, &mut done);
                }
                if before != (done.removed, done.closed) {
                    if let Some(s) = body.child_mut("signals").and_then(|s| s.children.get_mut(i)) {
                        s.children = list;
                    }
                    // Later signals keep clear of where these lines are now.
                    copper = board::copper(body, &rules);
                }
            }
            if let Some(plain) = body.child_mut("plain") {
                tidy(&mut plain.children, &chosen, &drawn(reach), &mut done);
            }
        } else {
            let pins: Vec<Pt> = body.list("sheets").get(sheet).map(|sh| sheet_pins(body, sh).iter().map(|p| p.at).collect()).unwrap_or_default();
            let closed = done.closed;
            let sh = body.child_mut("sheets").and_then(|s| s.children.get_mut(sheet)).ok_or("No such sheet")?;
            if let Some(nets) = sh.child_mut("nets") {
                for segment in nets.children.iter_mut().flat_map(|n| &mut n.children) {
                    let around = Around {
                        reach,
                        pins: pins.iter().map(|p| (*p, ALL_LAYERS)).collect(),
                        pads: vec![],
                        // A line moved over a pin would look connected to it.
                        clear: Box::new(|a, b, _, _| pins.iter().all(|q| same(*q, a) || same(*q, b) || seg_point(a, b, *q) > 0.01)),
                        reshape: true,
                    };
                    tidy(&mut segment.children, &chosen, &around, &mut done);
                }
            }
            if done.closed > closed {
                crate::nets::rebuild(body, sheet);
            }
        }
        Ok(done)
    })
}
