//! Taking hold of a piece of trace or a polygon and dragging it, and the other
//! edits that work on corners.

use crate::board;
use crate::edit::{self, Project, View};
use crate::geom::*;
use crate::model::*;
use crate::nets;
use crate::tools;
use crate::xml::Node;
use crate::{libedit, route};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Wires keep the angles they were drawn at.
    Keep,
    /// What is dragged follows the pointer and its neighbours stretch.
    Free,
    /// What is dragged comes loose.
    Off,
}

impl Mode {
    pub fn parse(s: &str) -> Mode {
        match s {
            "free" => Mode::Free,
            "off" => Mode::Off,
            _ => Mode::Keep,
        }
    }
}

pub struct Drag {
    pub ids: Vec<u64>,
    /// Where the pointer took hold, as it was and snapped to the grid, and
    /// where it let go.
    pub at: Pt,
    pub from: Pt,
    pub to: Pt,
    /// How near counts as taking hold of a corner.
    pub tol: f64,
    pub mode: Mode,
    /// Bend the wire or polygon side into an arc.
    pub arc: bool,
    /// Take the whole polygon, not one side or corner.
    pub whole: bool,
}

fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}
fn at(p: Pt) -> Pt {
    (round(p.0), round(p.1))
}
fn unit(v: Pt) -> Pt {
    let l = v.0.hypot(v.1);
    if l < 1e-9 {
        (0.0, 0.0)
    } else {
        (v.0 / l, v.1 / l)
    }
}
fn dot(a: Pt, b: Pt) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn scaled(v: Pt, s: f64) -> Pt {
    (v.0 * s, v.1 * s)
}

/// The way from one point to another in one or two straight runs at multiples
/// of 45 degrees (90 when `ortho`), leaving as near `hint` as it can.
pub fn connect(from: Pt, to: Pt, hint: Pt, ortho: bool) -> Vec<Pt> {
    let (dx, dy) = sub(to, from);
    if dx.abs() < 1e-3 || dy.abs() < 1e-3 || (!ortho && (dx.abs() - dy.abs()).abs() < 1e-3) {
        return vec![from, to];
    }
    let corners = if ortho {
        [(to.0, from.1), (from.0, to.1)]
    } else {
        let m = dx.abs().min(dy.abs());
        let (sx, sy) = (m * dx.signum(), m * dy.signum());
        // Straight first, or slanted first.
        [(to.0 - sx, to.1 - sy), (from.0 + sx, from.1 + sy)]
    };
    let hint = unit(hint);
    let score = |m: Pt| dot(unit(sub(m, from)), hint);
    let corner = if score(corners[1]) > score(corners[0]) + 1e-9 { corners[1] } else { corners[0] };
    vec![from, at(corner), to]
}

/// The same for a schematic net: a step half way along, so the wire still meets
/// its pin head on. A corner is never put on one of the `taken` points, where
/// it would join something else.
pub fn step_to(from: Pt, to: Pt, hint: Pt, taken: &HashSet<(i64, i64)>) -> Vec<Pt> {
    let (dx, dy) = sub(to, from);
    if dx.abs() < 1e-3 || dy.abs() < 1e-3 {
        return vec![from, to];
    }
    // Half way, on the finest schematic grid.
    let mid = |a: f64, b: f64| ((a + b) / 2.0 / 0.635).round() * 0.635;
    let across = hint.0.abs() >= hint.1.abs();
    let z = |across: bool| {
        if across {
            let x = mid(from.0, to.0);
            vec![from, at((x, from.1)), at((x, to.1)), to]
        } else {
            let y = mid(from.1, to.1);
            vec![from, at((from.0, y)), at((to.0, y)), to]
        }
    };
    let ways = [z(across), vec![from, (to.0, from.1), to], vec![from, (from.0, to.1), to], z(!across)];
    let free = |w: &Vec<Pt>| w[1..w.len() - 1].iter().all(|p| !taken.contains(&key(*p)));
    let mut way = ways.iter().find(|w| free(w)).unwrap_or(&ways[0]).clone();
    way.dedup_by(|a, b| same(*a, *b));
    way
}

// ---------- wires ----------

/// Which end of a wire a point is, if either.
fn end_at(w: &Node, p: Pt) -> Option<usize> {
    let (a, b) = ends(w);
    if same(a, p) {
        Some(0)
    } else if same(b, p) {
        Some(1)
    } else {
        None
    }
}
fn set_end(w: &mut Node, end: usize, p: Pt) {
    let p = at(p);
    let (x, y) = if end == 0 { ("x1", "y1") } else { ("x2", "y2") };
    w.setf(x, p.0);
    w.setf(y, p.1);
}
/// The wires of the same layer that meet at a point.
fn meeting(list: &[Node], layer: i64, p: Pt, skip: &[u64]) -> Vec<usize> {
    list.iter()
        .enumerate()
        .filter(|(_, w)| w.tag == "wire" && w.i("layer") == layer && !skip.contains(&w.id) && end_at(w, p).is_some())
        .map(|x| x.0)
        .collect()
}
/// A wire that carries on where another one is.
fn like(w: &Node, a: Pt, b: Pt) -> Node {
    let mut n = wire(at(a), at(b), w.f("width"), w.i("layer") as u16);
    for k in ["cap", "style"] {
        if let Some(v) = w.get(k) {
            n.set(k, v.to_string());
        }
    }
    n
}

struct End {
    /// Neighbours the move used up.
    gone: Vec<u64>,
    /// A neighbour and the end of it that follows.
    follow: Option<(u64, usize)>,
    to: Pt,
    /// Where a new piece starts, when the end itself has to stay.
    stub: Option<Pt>,
}

/// What happens at one end of a wire that is slid sideways by `t`.
#[allow(clippy::too_many_arguments)]
fn slide_end(list: &[Node], w: &Node, start: Pt, inward: Pt, n: Pt, t: f64, slant: bool, pinned: &dyn Fn(Pt) -> bool) -> End {
    let origin = ends(w).0;
    let layer = w.i("layer");
    let mut gone: Vec<u64> = vec![];
    let mut q = start;
    loop {
        let mut skip = gone.clone();
        skip.push(w.id);
        let near = if pinned(q) { vec![] } else { meeting(list, layer, q, &skip) };
        if let [i] = near.as_slice() {
            let next = &list[*i];
            let (a, b) = ends(next);
            let end = end_at(next, q).unwrap_or(0);
            let far = if end == 0 { b } else { a };
            let d = unit(sub(q, far));
            let across = dot(d, n);
            if next.f("curve") == 0.0 && across.abs() > 1e-6 {
                let along = (t - dot(sub(far, origin), n)) / across;
                if along > 1e-3 {
                    return End { gone, follow: Some((next.id, end)), to: add(far, scaled(d, along)), stub: None };
                }
                gone.push(next.id);
                q = far;
                continue;
            }
        }
        // The end stays; a new piece reaches out from it.
        let h = t - dot(sub(q, origin), n);
        if h.abs() < 1e-3 {
            return End { gone, follow: None, to: q, stub: None };
        }
        let mut to = add(q, scaled(n, h));
        if slant {
            to = add(to, scaled(inward, h.abs()));
        }
        return End { gone, follow: None, to, stub: Some(q) };
    }
}

/// Slides a straight wire sideways by `t`, its neighbours keeping their
/// angles. False when that would turn the wire inside out.
fn slide(list: &mut Vec<Node>, id: u64, t: f64, ortho: bool, pinned: &dyn Fn(Pt) -> bool) -> bool {
    let Some(w) = list.iter().find(|w| w.id == id).cloned() else { return false };
    let (a, b) = ends(&w);
    let u = unit(sub(b, a));
    let n = (-u.1, u.0);
    for slant in [!ortho, false] {
        let first = slide_end(list, &w, a, u, n, t, slant, pinned);
        let second = slide_end(list, &w, b, scaled(u, -1.0), n, t, slant, pinned);
        if dot(sub(second.to, first.to), u) < -1e-6 {
            continue;
        }
        let both: Vec<u64> = first.gone.iter().chain(&second.gone).copied().collect();
        // The same neighbour used up from one side and followed from the other.
        if [&first, &second].iter().any(|e| e.follow.is_some_and(|f| both.contains(&f.0))) {
            return false;
        }
        for e in [&first, &second] {
            if let Some((other, end)) = e.follow {
                if let Some(o) = list.iter_mut().find(|o| o.id == other) {
                    set_end(o, end, e.to);
                }
            }
        }
        if let Some(mine) = list.iter_mut().find(|x| x.id == id) {
            set_end(mine, 0, first.to);
            set_end(mine, 1, second.to);
        }
        list.retain(|x| !both.contains(&x.id));
        for e in [first, second] {
            if let Some(from) = e.stub {
                list.push(like(&w, from, e.to));
            }
        }
        list.retain(|x| x.tag != "wire" || x.i("layer") == 19 || dist(ends(x).0, ends(x).1) > 1e-3);
        return true;
    }
    false
}

/// Moves the point where wires meet, laying each of them again at 45 degree
/// steps (or straight there when angles are free).
fn drag_corner(list: &mut Vec<Node>, id: u64, p: Pt, to: Pt, mode: Mode, ortho: bool) {
    let Some(w) = list.iter().find(|w| w.id == id).cloned() else { return };
    let layer = w.i("layer");
    let touching = if mode == Mode::Off { list.iter().position(|x| x.id == id).into_iter().collect() } else { meeting(list, layer, p, &[]) };
    let mut extra = vec![];
    for i in touching {
        let x = &mut list[i];
        let Some(end) = end_at(x, p) else { continue };
        let (a, b) = ends(x);
        let far = if end == 0 { b } else { a };
        if mode != Mode::Keep || x.f("curve") != 0.0 {
            set_end(x, end, to);
            continue;
        }
        let path = connect(far, to, sub(p, far), ortho);
        set_end(x, 1 - end, far);
        set_end(x, end, path[1]);
        if let Some(&last) = path.get(2) {
            extra.push(like(x, path[1], last));
        }
    }
    if mode != Mode::Off {
        for j in list.iter_mut().filter(|j| j.tag == "junction" && same((j.f("x"), j.f("y")), p)) {
            j.setf("x", to.0);
            j.setf("y", to.1);
        }
    }
    list.append(&mut extra);
    list.retain(|x| x.tag != "wire" || x.i("layer") == 19 || dist(ends(x).0, ends(x).1) > 1e-3);
}

/// The sweep in degrees of the arc from `a` to `b` through `q`.
fn curve_through(a: Pt, b: Pt, q: Pt) -> f64 {
    tools::arc_node(&[a, b, q], 0.0, 1).map(|n| n.f("curve")).unwrap_or(0.0)
}

fn drag_wire(list: &mut Vec<Node>, id: u64, d: &Drag, ortho: bool, pins: &[Pt]) -> Result<(), String> {
    let w = list.iter().find(|w| w.id == id).cloned().ok_or("That wire is gone")?;
    let (a, b) = ends(&w);
    let by = sub(d.to, d.from);
    if d.arc {
        if let Some(x) = list.iter_mut().find(|x| x.id == id) {
            let curve = curve_through(a, b, d.to);
            x.attrs.retain(|k| k.0 != "curve");
            if curve.abs() > 0.5 {
                x.setf("curve", curve);
            }
        }
        return Ok(());
    }
    let pinned = |q: Pt| pins.iter().any(|p| same(*p, q));
    let near = d.tol.min(dist(a, b) / 3.0);
    let end = [a, b].into_iter().filter(|p| dist(*p, d.at) <= near).min_by(|x, y| dist(*x, d.at).total_cmp(&dist(*y, d.at)));
    // An end on a pad stays there, so taking hold there slides the wire.
    if let Some(p) = end.filter(|p| !pinned(*p) || d.mode == Mode::Off) {
        let mut to = at(add(p, by));
        if d.mode == Mode::Keep {
            to = flatten(list, &w, p, to, reach(&w, d), ortho);
        }
        drag_corner(list, id, p, to, d.mode, ortho);
        return Ok(());
    }
    if d.mode == Mode::Keep && w.f("curve") == 0.0 && dist(a, b) > 1e-6 {
        let u = unit(sub(b, a));
        let t = settle(list, &w, (-u.1, u.0), dot(by, (-u.1, u.0)), reach(&w, d), &pinned);
        if t.abs() < 1e-4 {
            return Ok(());
        }
        let mut tried = list.clone();
        if !slide(&mut tried, id, t, ortho, &pinned) {
            // Stop where the shape would fold over.
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..24 {
                let mid = (low + high) / 2.0;
                if slide(&mut list.clone(), id, t * mid, ortho, &pinned) {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            tried = list.clone();
            if low < 1e-3 || !slide(&mut tried, id, t * low, ortho, &pinned) {
                return Ok(());
            }
        }
        *list = tried;
        return Ok(());
    }
    // Free: the wire goes with the pointer.
    let layer = w.i("layer");
    for x in list.iter_mut() {
        if x.id == id {
            set_end(x, 0, add(a, by));
            set_end(x, 1, add(b, by));
        } else if d.mode != Mode::Off && x.tag == "wire" && x.i("layer") == layer {
            for p in [a, b] {
                if let Some(e) = end_at(x, p) {
                    set_end(x, e, add(p, by));
                }
            }
        }
    }
    Ok(())
}

// ---------- lines brought together ----------

/// How close two runs of a trace must be brought to become one: within the
/// trace's own width, or what the pointer can tell apart, whichever is more.
fn reach(w: &Node, d: &Drag) -> f64 {
    w.f("width").max(d.tol.min(0.5))
}

/// Where a slide of `t` should come to rest: in line with a parallel run of the
/// same trace, or with the pad or via it leads to, when brought nearly there.
fn settle(list: &[Node], w: &Node, n: Pt, t: f64, reach: f64, pinned: &dyn Fn(Pt) -> bool) -> f64 {
    let (a, b) = ends(w);
    let u = unit(sub(b, a));
    let layer = w.i("layer");
    let mut seen = vec![w.id];
    let mut front = vec![a, b];
    let mut lines = vec![];
    // A few pieces out from each end is as far as a jog goes.
    for _ in 0..3 {
        let mut next = vec![];
        for q in front {
            if pinned(q) {
                lines.push(dot(sub(q, a), n));
                continue;
            }
            for i in meeting(list, layer, q, &seen) {
                let x = &list[i];
                let (c, e) = ends(x);
                seen.push(x.id);
                next.push(if same(c, q) { e } else { c });
                let v = unit(sub(e, c));
                if x.f("curve") == 0.0 && (u.0 * v.1 - u.1 * v.0).abs() <= 1e-6 {
                    lines.push(dot(sub(c, a), n));
                }
            }
        }
        front = next;
    }
    lines.extend(front.into_iter().filter(|q| pinned(*q)).map(|q| dot(sub(q, a), n)));
    // Only when heading for it, and more than half way there.
    lines
        .into_iter()
        .filter(|line| line.abs() > 1e-3 && line * t > 0.0 && (line - t).abs() <= reach.min(line.abs() / 2.0))
        .min_by(|x, y| (x - t).abs().total_cmp(&(y - t).abs()))
        .unwrap_or(t)
}

/// A dragged corner that is nearly on the straight line between its two
/// neighbours goes onto it, when that line is one a trace may run along.
fn flatten(list: &[Node], w: &Node, p: Pt, to: Pt, reach: f64, ortho: bool) -> Pt {
    let near = meeting(list, w.i("layer"), p, &[]);
    let [i, j] = near.as_slice() else { return to };
    let far = |w: &Node| if same(ends(w).0, p) { ends(w).1 } else { ends(w).0 };
    let (a, b) = (far(&list[*i]), far(&list[*j]));
    let (dx, dy) = sub(b, a);
    let straight = dx.abs() < 1e-3 || dy.abs() < 1e-3 || (!ortho && (dx.abs() - dy.abs()).abs() < 1e-3);
    if !straight || dist(a, b) < 1e-3 {
        return to;
    }
    let u = unit((dx, dy));
    let along = dot(sub(to, a), u);
    let on = add(a, scaled(u, along));
    if dist(on, to) <= reach && along > 0.0 && along < dist(a, b) {
        at(on)
    } else {
        to
    }
}

/// Makes one wire of two that carry straight on from each other, where nothing
/// else joins between them and one of the two is among `touched`. The wire
/// `keep`, when given, is the one that stays.
fn join_straight(list: &mut Vec<Node>, touched: &HashSet<u64>, keep: Option<u64>, pins: &[Pt]) {
    let plain = |w: &Node| w.tag == "wire" && w.i("layer") != 19 && w.f("curve") == 0.0;
    let mut touched = touched.clone();
    loop {
        let mut found = None;
        'search: for (i, w) in list.iter().enumerate().filter(|(_, w)| plain(w)) {
            let (a, b) = ends(w);
            for (p, far) in [(a, b), (b, a)] {
                if pins.iter().any(|q| same(*q, p)) || list.iter().any(|j| j.tag == "junction" && same((j.f("x"), j.f("y")), p)) {
                    continue;
                }
                let others = meeting(list, w.i("layer"), p, &[w.id]);
                let [j] = others.as_slice() else { continue };
                let x = &list[*j];
                let alike = plain(x) && (x.f("width") - w.f("width")).abs() < 1e-6 && x.get("style") == w.get("style") && x.get("cap") == w.get("cap");
                if !alike || !(touched.contains(&w.id) || touched.contains(&x.id)) {
                    continue;
                }
                let other = if same(ends(x).0, p) { ends(x).1 } else { ends(x).0 };
                let (u, v) = (unit(sub(far, p)), unit(sub(other, p)));
                // Opposite ways out of the shared point, in one straight line.
                if dot(u, v) < 0.0 && (u.0 * v.1 - u.1 * v.0).abs() < 1e-4 {
                    found = Some(if Some(x.id) == keep { (*j, i, other, far) } else { (i, *j, far, other) });
                    break 'search;
                }
            }
        }
        let Some((stay, go, from, to)) = found else { return };
        set_end(&mut list[stay], 0, from);
        set_end(&mut list[stay], 1, to);
        touched.insert(list[stay].id);
        list.remove(go);
    }
}

/// Joins up the straight runs of one signal around the wires just laid.
pub fn join_signal(body: &mut Node, signal: &str, touched: &HashSet<u64>) {
    let Some(id) = body.named("signals", signal).map(|s| s.id) else { return };
    let pins = pins_for(body, View::Brd, 0, id);
    if let Some(s) = body.find_mut(id) {
        join_straight(&mut s.children, touched, None, &pins);
    }
}

// ---------- polygons ----------

fn corners(poly: &Node) -> Vec<(Pt, f64)> {
    poly.children.iter().filter(|c| c.tag == "vertex").map(|v| ((v.f("x"), v.f("y")), v.f("curve"))).collect()
}

fn set_corners(poly: &mut Node, ring: &[(Pt, f64)]) {
    poly.children.retain(|c| c.tag != "vertex");
    for &(p, curve) in ring {
        let p = at(p);
        let mut v = Node::new("vertex").withf("x", p.0).withf("y", p.1);
        if curve != 0.0 {
            v.setf("curve", curve);
        }
        poly.children.push(v);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grip {
    Corner(usize),
    Side(usize),
}

/// The corner or side of a polygon at a point, corners first.
fn grip(ring: &[(Pt, f64)], p: Pt, tol: f64) -> Option<Grip> {
    let n = ring.len();
    let corner = (0..n).min_by(|&i, &j| dist(ring[i].0, p).total_cmp(&dist(ring[j].0, p)))?;
    if dist(ring[corner].0, p) <= tol {
        return Some(Grip::Corner(corner));
    }
    let side = |i: usize| {
        let pts = arc_points(ring[i].0, ring[(i + 1) % n].0, ring[i].1);
        pts.windows(2).map(|s| seg_point(s[0], s[1], p)).fold(f64::MAX, f64::min)
    };
    let best = (0..n).min_by(|&i, &j| side(i).total_cmp(&side(j)))?;
    (side(best) <= tol).then_some(Grip::Side(best))
}

/// Slides one side of a polygon sideways by `t`, the sides next to it keeping
/// their angles. None when that would turn it inside out.
fn slide_side(ring: &[(Pt, f64)], side: usize, t: f64) -> Option<Vec<(Pt, f64)>> {
    let mut ring = ring.to_vec();
    // Put the side being moved first, to keep the counting simple.
    ring.rotate_left(side);
    let (a, b) = (ring[0].0, ring[1 % ring.len()].0);
    let u = unit(sub(b, a));
    let n = (-u.1, u.0);
    // Where the side starts.
    let first = loop {
        let prev = ring[ring.len() - 1];
        let d = unit(sub(ring[0].0, prev.0));
        let across = dot(d, n);
        if prev.1 == 0.0 && across.abs() > 1e-6 {
            let along = (t - dot(sub(prev.0, a), n)) / across;
            if along > 1e-3 {
                ring[0].0 = add(prev.0, scaled(d, along));
                break 0;
            }
            if ring.len() > 3 {
                let gone = ring.remove(0);
                ring.rotate_right(1);
                ring[0].1 = gone.1;
                continue;
            }
            return None;
        }
        // The neighbour cannot follow: add a step.
        let from = ring[0];
        ring[0] = (from.0, 0.0);
        ring.insert(1, (add(from.0, scaled(n, t - dot(sub(from.0, a), n))), from.1));
        break 1;
    };
    // Where it ends.
    loop {
        let len = ring.len();
        let j = first + 1;
        let next = (j + 1) % len;
        let d = unit(sub(ring[j % len].0, ring[next].0));
        let across = dot(d, n);
        if ring[j % len].1 == 0.0 && across.abs() > 1e-6 {
            let along = (t - dot(sub(ring[next].0, a), n)) / across;
            if along > 1e-3 {
                ring[j % len].0 = add(ring[next].0, scaled(d, along));
                break;
            }
            // The next side is used up: carry on with the one after it.
            if len > 3 && next != first {
                ring.remove(j % len);
                continue;
            }
            return None;
        }
        let to = ring[j % len];
        ring.insert(j, (add(to.0, scaled(n, t - dot(sub(to.0, a), n))), 0.0));
        break;
    }
    let moved = sub(ring[(first + 1) % ring.len()].0, ring[first].0);
    if dot(moved, u) < -1e-6 {
        return None;
    }
    // Back to counting from where it did.
    let turn = side % ring.len();
    ring.rotate_right(turn);
    Some(ring)
}

fn drag_polygon(poly: &mut Node, d: &Drag) {
    let ring = corners(poly);
    let by = sub(d.to, d.from);
    let mut ring2 = ring.clone();
    match grip(&ring, d.at, d.tol) {
        None => ring2.iter_mut().for_each(|v| v.0 = add(v.0, by)),
        Some(Grip::Corner(i)) => ring2[i].0 = add(ring[i].0, by),
        Some(Grip::Side(i)) => {
            let j = (i + 1) % ring.len();
            let (a, b) = (ring[i].0, ring[j].0);
            if d.arc {
                let curve = curve_through(a, b, d.to);
                ring2[i].1 = if curve.abs() > 0.5 { curve } else { 0.0 };
            } else if d.mode == Mode::Keep && ring[i].1 == 0.0 && dist(a, b) > 1e-6 {
                let u = unit(sub(b, a));
                let t = dot(by, (-u.1, u.0));
                if t.abs() < 1e-4 {
                    return;
                }
                ring2 = slide_side(&ring, i, t).unwrap_or_else(|| {
                    // Stop where the shape would fold over.
                    let (mut low, mut high, mut best) = (0.0, 1.0, ring.clone());
                    for _ in 0..24 {
                        let mid = (low + high) / 2.0;
                        match slide_side(&ring, i, t * mid) {
                            Some(r) => (low, best) = (mid, r),
                            None => high = mid,
                        }
                    }
                    best
                });
            } else {
                ring2[i].0 = add(a, by);
                ring2[j].0 = add(b, by);
            }
        }
    }
    // Corners brought together become one.
    let mut i = 0;
    while ring2.len() > 3 && i < ring2.len() {
        if dist(ring2[i].0, ring2[(i + 1) % ring2.len()].0) < 1e-3 {
            ring2.remove(i);
        } else {
            i += 1;
        }
    }
    set_corners(poly, &ring2);
}

// ---------- dragging ----------

/// The points wires of a list may not leave: pads, pins and vias.
fn pins_for(body: &Node, view: View, sheet: usize, parent: u64) -> Vec<Pt> {
    let mut out = vec![];
    match view {
        View::Brd => {
            let Some(signal) = body.find(parent).filter(|s| s.tag == "signal") else { return out };
            let rules = Rules::of(Some(body));
            for c in board::copper(body, &rules) {
                if c.signal.as_deref() == Some(signal.s("name")) && matches!(c.kind, board::Kind::Pad | board::Kind::Smd) {
                    out.extend(c.anchors.iter().copied());
                }
            }
            out.extend(signal.children.iter().filter(|c| c.tag == "via").map(|v| (v.f("x"), v.f("y"))));
        }
        View::Sch => {
            if let Some(sh) = body.list("sheets").get(sheet) {
                out.extend(sheet_pins(body, sh).iter().map(|p| p.at));
                out.extend(sheet_ports(body, sh).iter().map(|p| p.3));
            }
        }
        View::Lib => {}
    }
    out
}

/// The single wire or polygon a drag has hold of.
fn held(body: &Node, d: &Drag) -> Option<(u64, bool)> {
    let [id] = d.ids.as_slice() else { return None };
    if d.whole {
        return None;
    }
    let n = body.find(*id)?;
    match n.tag.as_str() {
        "wire" if n.i("layer") != 19 => Some((*id, false)),
        "polygon" => Some((*id, true)),
        _ => None,
    }
}

fn run(body: &mut Node, view: View, sheet: usize, d: &Drag) -> Result<(), String> {
    let Some((id, polygon)) = held(body, d) else {
        return edit::shift(body, view, sheet, &d.ids, "move", sub(d.to, d.from), d.mode);
    };
    if polygon {
        if let Some(p) = body.find_mut(id) {
            drag_polygon(p, d);
        }
        return Ok(());
    }
    let parent = body.parent_of(id).map(|p| p.id).ok_or("That wire is gone")?;
    let pins = pins_for(body, view, sheet, parent);
    let list = &mut body.find_mut(parent).ok_or("That wire is gone")?.children;
    let before: HashMap<u64, (Pt, Pt)> = list.iter().filter(|w| w.tag == "wire").map(|w| (w.id, ends(w))).collect();
    drag_wire(list, id, d, view == View::Sch, &pins)?;
    let moved: HashSet<u64> = list.iter().filter(|w| w.tag == "wire" && before.get(&w.id) != Some(&ends(w))).map(|w| w.id).collect();
    // A drag that changed nothing, or only bent a wire, joins nothing.
    if !moved.is_empty() {
        join_straight(list, &moved, Some(id), &pins);
    }
    Ok(())
}

/// The open drawing: for the library editor, the symbol or footprint on show.
fn drawing<'a>(p: &'a mut Project, view: View) -> Result<&'a mut Node, String> {
    if view == View::Lib {
        libedit::canvas(p)
    } else {
        Ok(p.doc_mut(view)?.body_mut())
    }
}

/// Changes a drawing as one undo step.
fn edit_drawing(p: &mut Project, view: View, sheet: usize, f: impl FnOnce(&mut Node) -> Result<(), String>) -> Result<(), String> {
    if view == View::Lib {
        return libedit::change(p, |p| f(libedit::canvas(p)?));
    }
    p.change(|p| {
        let body = p.doc_mut(view)?.body_mut();
        f(body)?;
        if view == View::Sch {
            nets::rebuild(body, sheet);
        }
        Ok(())
    })
}

pub fn commit(p: &mut Project, view: View, sheet: usize, d: &Drag) -> Result<(), String> {
    if view == View::Lib && held(drawing(p, view)?, d).is_none() {
        let by = sub(d.to, d.from);
        return libedit::apply(p, &d.ids, "move", by.0, by.1);
    }
    edit_drawing(p, view, sheet, |body| run(body, view, sheet, d))
}

/// Every wire and polygon of a drawing, to see what a change did.
fn shapes(n: &Node, out: &mut HashMap<u64, Value>) {
    for c in &n.children {
        match c.tag.as_str() {
            "wire" if c.i("layer") != 19 => {
                let (a, b) = ends(c);
                let pts: Vec<f64> = arc_points(a, b, c.f("curve")).iter().flat_map(|p| [p.0, p.1]).collect();
                out.insert(c.id, json!({"p": pts, "w": c.f("width"), "l": c.i("layer")}));
            }
            "polygon" => {
                let mut pts = board::outline(c, &Place::default());
                if let Some(&first) = pts.first() {
                    pts.push(first);
                }
                let pts: Vec<f64> = pts.iter().flat_map(|p| [p.0, p.1]).collect();
                out.insert(c.id, json!({"p": pts, "w": 0.0, "l": c.i("layer"), "corners": corners(c).iter().map(|v| [v.0 .0, v.0 .1]).collect::<Vec<_>>()}));
            }
            "libraries" | "parts" => {}
            _ => shapes(c, out),
        }
    }
}

/// What a drag would leave behind, without making the change: the wires and
/// polygons that would differ, and whether the drag has hold of one of them.
pub fn preview(p: &mut Project, view: View, sheet: usize, d: &Drag) -> Result<Value, String> {
    let body = drawing(p, view)?;
    let grip = held(body, d).is_some();
    let mut before = HashMap::new();
    shapes(body, &mut before);
    let kept = body.clone();
    let done = run(body, view, sheet, d);
    let mut after = HashMap::new();
    shapes(body, &mut after);
    *body = kept;
    done?;
    let changed: Vec<Value> = after.iter().filter(|(id, s)| before.get(id) != Some(s)).map(|x| x.1.clone()).collect();
    Ok(json!({"grip": grip, "shapes": changed}))
}

// ---------- corners ----------

/// Puts a new corner into the side of a polygon or into a wire, where `to` is.
pub fn add_corner(p: &mut Project, view: View, sheet: usize, id: u64, near: Pt, to: Pt) -> Result<(), String> {
    let polygon = drawing(p, view)?.find(id).is_some_and(|n| n.tag == "polygon");
    if !polygon {
        return tools::split(p, view, sheet, id, to);
    }
    edit_drawing(p, view, sheet, |body| {
        let poly = body.find_mut(id).ok_or("That area is gone")?;
        let mut ring = corners(poly);
        let n = ring.len();
        let far = |i: usize| seg_point(ring[i].0, ring[(i + 1) % n].0, near);
        let side = (0..n).min_by(|&i, &j| far(i).total_cmp(&far(j))).ok_or("That area has no sides")?;
        ring[side].1 = 0.0;
        ring.insert(side + 1, (to, 0.0));
        set_corners(poly, &ring);
        Ok(())
    })
}

/// Takes away the corner of a polygon at `near`; a polygon with only three, or
/// one clicked away from its corners, goes altogether.
pub fn delete_corner(p: &mut Project, view: View, sheet: usize, id: u64, near: Pt, tol: f64) -> Result<bool, String> {
    let ring = drawing(p, view)?.find(id).map(corners).ok_or("That area is gone")?;
    let corner = match grip(&ring, near, tol) {
        Some(Grip::Corner(i)) if ring.len() > 3 => i,
        _ => {
            edit::delete(p, view, sheet, &[id])?;
            return Ok(false);
        }
    };
    edit_drawing(p, view, sheet, |body| {
        let poly = body.find_mut(id).ok_or("That area is gone")?;
        let mut ring = ring.clone();
        let before = (corner + ring.len() - 1) % ring.len();
        ring[before].1 = 0.0;
        ring.remove(corner);
        set_corners(poly, &ring);
        Ok(())
    })?;
    Ok(true)
}

/// Gives a board polygon to another signal, making it when there is none.
pub fn set_signal(p: &mut Project, id: u64, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A copper area needs a signal".into());
    }
    edit_drawing(p, View::Brd, 0, |body| {
        let poly = body.find(id).filter(|n| n.tag == "polygon").cloned().ok_or("That area is gone")?;
        body.remove(id);
        let signals = body.ensure("signals");
        match signals.children.iter_mut().find(|s| s.s("name").eq_ignore_ascii_case(name)) {
            Some(s) => s.children.push(poly),
            None => {
                let mut s = Node::new("signal").with("name", name);
                s.children.push(poly);
                signals.children.push(s);
            }
        }
        // A signal left with nothing on it goes.
        signals.children.retain(|s| !s.children.is_empty());
        Ok(())
    })
}

// ---------- routing helpers ----------

/// The other end of the airwire a route is heading for.
pub fn route_target(body: &Node, signal: &str, start: Pt, last: Pt) -> Option<Pt> {
    let s = body.named("signals", signal)?;
    let air: Vec<(Pt, Pt)> = s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 19).map(ends).collect();
    let from_start = air.iter().find_map(|&(a, b)| if same(a, start) { Some(b) } else if same(b, start) { Some(a) } else { None });
    from_start.or_else(|| {
        air.iter()
            .flat_map(|&(a, b)| [a, b])
            .filter(|p| !same(*p, start) && !same(*p, last))
            .min_by(|x, y| dist(*x, last).total_cmp(&dist(*y, last)))
    })
}

/// Splits the wire of a signal that runs through a point on a layer.
fn split_at(list: &mut Vec<Node>, p: Pt, layer: u16) {
    let hit = list.iter().position(|w| {
        let (a, b) = ends(w);
        w.tag == "wire" && w.i("layer") == layer as i64 && w.f("curve") == 0.0 && !same(a, p) && !same(b, p) && seg_point(a, b, p) < 0.002
    });
    if let Some(i) = hit {
        let second = like(&list[i], p, ends(&list[i]).1);
        set_end(&mut list[i], 1, p);
        list.push(second);
    }
}

/// Takes out the older way between the two ends of a new route, when it is a
/// plain run with nothing hanging on it.
pub fn remove_loop(body: &mut Node, signal: &str, from: (Pt, u16), to: (Pt, u16), new: &HashSet<u64>) {
    let rules = Rules::of(Some(body));
    let pads: HashSet<(i64, i64)> = board::copper(body, &rules)
        .iter()
        .filter(|c| c.signal.as_deref() == Some(signal) && matches!(c.kind, board::Kind::Pad | board::Kind::Smd))
        .flat_map(|c| c.anchors.iter().map(|a| key(*a)))
        .collect();
    let Some(s) = body.child_mut("signals").and_then(|ss| ss.children.iter_mut().find(|s| s.s("name") == signal)) else { return };
    let list = &mut s.children;
    split_at(list, from.0, from.1);
    split_at(list, to.0, to.1);
    let vias: HashSet<(i64, i64)> = list.iter().filter(|c| c.tag == "via").map(|v| key((v.f("x"), v.f("y")))).collect();
    // A place joins every layer where a via or a pad is.
    type Spot = ((i64, i64), i64);
    let spot = |p: Pt, l: i64| -> Spot {
        let k = key(p);
        (k, if vias.contains(&k) || pads.contains(&k) { 0 } else { l })
    };
    let routed = |w: &Node| w.tag == "wire" && (1..=16).contains(&w.i("layer"));
    let mut graph: HashMap<Spot, Vec<(u64, Spot)>> = HashMap::new();
    let mut degree: HashMap<Spot, usize> = HashMap::new();
    for w in list.iter().filter(|w| routed(w)) {
        let (a, b) = ends(w);
        let (a, b) = (spot(a, w.i("layer")), spot(b, w.i("layer")));
        *degree.entry(a).or_default() += 1;
        *degree.entry(b).or_default() += 1;
        if !new.contains(&w.id) {
            graph.entry(a).or_default().push((w.id, b));
            graph.entry(b).or_default().push((w.id, a));
        }
    }
    let (start, goal) = (spot(from.0, from.1 as i64), spot(to.0, to.1 as i64));
    let mut came: HashMap<Spot, (u64, Spot)> = HashMap::new();
    let mut queue = std::collections::VecDeque::from([start]);
    while let Some(here) = queue.pop_front() {
        for &(w, next) in graph.get(&here).into_iter().flatten() {
            if next != start && !came.contains_key(&next) {
                came.insert(next, (w, here));
                queue.push_back(next);
            }
        }
    }
    let mut here = goal;
    let mut path = vec![];
    let mut inner = vec![];
    while here != start {
        let Some(&(w, previous)) = came.get(&here) else { return };
        path.push(w);
        here = previous;
        if here != start {
            inner.push(here);
        }
    }
    // Branches and pads on the way mean the old run is still needed.
    if inner.iter().any(|p| degree.get(p) != Some(&2) || pads.contains(&p.0)) {
        return;
    }
    let inner: HashSet<(i64, i64)> = inner.iter().map(|p| p.0).collect();
    list.retain(|c| !(path.contains(&c.id) || c.tag == "via" && inner.contains(&key((c.f("x"), c.f("y"))))));
}

/// The way a piece of route takes to `to`: the bend asked for when it keeps
/// clear of other copper, otherwise (with `walk`) a way around.
pub struct Step {
    pub pts: Vec<Pt>,
    pub clear: bool,
}

pub fn route_path(body: &Node, signal: &str, from: Pt, to: Pt, layer: u16, width: f64, style: u8, walk: bool) -> Step {
    let bend = |style: u8| -> Vec<Pt> {
        let (dx, dy) = sub(to, from);
        if dx.abs() < 1e-6 || dy.abs() < 1e-6 || style == 3 {
            return vec![from, to];
        }
        let d = dx.abs().min(dy.abs());
        let corner = match style {
            0 => (to.0, from.1),
            2 => (from.0, to.1),
            // The slanted run first, so the corner is near where it starts.
            4 => (from.0 + d * dx.signum(), from.1 + d * dy.signum()),
            _ if dx.abs() > dy.abs() => (to.0 - d * dx.signum(), from.1),
            _ => (from.0, to.1 - d * dy.signum()),
        };
        vec![from, at(corner), to]
    };
    let wanted = bend(style);
    if !walk {
        return Step { pts: wanted, clear: true };
    }
    let world = route::World::new(body, signal, layer, width);
    let fits = |pts: &[Pt]| pts.windows(2).all(|s| world.clear(s[0], s[1]));
    if fits(&wanted) {
        return Step { pts: wanted, clear: true };
    }
    // The other place for the slanted run.
    let other = if style == 1 { bend(4) } else { bend(1) };
    if style != 3 && fits(&other) {
        return Step { pts: other, clear: true };
    }
    match world.around(from, to) {
        Some(pts) => Step { pts, clear: true },
        None => Step { pts: wanted, clear: false },
    }
}
