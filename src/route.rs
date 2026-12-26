//! A basic two-layer grid router (A*). It routes one airwire at a time,
//! shortest first, and never moves copper that is already there.

use crate::board::{self, Copper, Kind};
use crate::geom::*;
use crate::model::*;
use crate::pour;
use crate::rats;
use crate::xml::Node;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Copy)]
pub struct Options {
    pub width: f64,
    pub drill: f64,
    pub grid: f64,
    /// Connect just the one airwire nearest this point.
    pub only: Option<Pt>,
}

struct Grid {
    x0: f64,
    y0: f64,
    step: f64,
    nx: usize,
    ny: usize,
}

impl Grid {
    fn point(&self, c: usize) -> Pt {
        (self.x0 + (c % self.nx) as f64 * self.step, self.y0 + (c / self.nx) as f64 * self.step)
    }
    fn each_near(&self, s: &Shape, grow: f64, mut f: impl FnMut(usize)) {
        let b = s.bbox();
        let lo = |v: f64, o: f64| (((v - o) / self.step).ceil().max(0.0)) as usize;
        let hi = |v: f64, o: f64, n: usize| ((v - o) / self.step).floor().min(n as f64 - 1.0);
        let (ax, ay) = (lo(b.0 - grow, self.x0), lo(b.1 - grow, self.y0));
        let (bx, by) = (hi(b.2 + grow, self.x0, self.nx), hi(b.3 + grow, self.y0, self.ny));
        if bx < 0.0 || by < 0.0 {
            return;
        }
        for y in ay..=by as usize {
            for x in ax..=bx as usize {
                let p = (self.x0 + x as f64 * self.step, self.y0 + y as f64 * self.step);
                if s.point_dist(p) <= grow {
                    f(y * self.nx + x);
                }
            }
        }
    }
}

const DIRS: [(i64, i64); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

struct Found {
    segments: Vec<(Pt, Pt, u16)>,
    vias: Vec<Pt>,
}

#[allow(clippy::too_many_arguments)]
fn search(
    brd: &Node,
    rules: &Rules,
    copper: &[Copper],
    edges: &[Shape],
    grid: &Grid,
    signal: &str,
    from: &[usize],
    to: &[usize],
    opt: Options,
    layers: &[u16],
) -> Option<Found> {
    let n = grid.nx * grid.ny;
    let nl = layers.len();
    let via_d = (opt.drill + 2.0 * (opt.drill * rules.num("rvViaOuter")).clamp(rules.len("rlMinViaOuter"), rules.len("rlMaxViaOuter"))).max(0.0);
    let mut blocked = vec![false; n * nl];
    let mut no_via = vec![false; n];
    for c in copper {
        let own = c.signal.as_deref() == Some(signal);
        let clear = rules.len("mdWireWire").max(rules.len("mdWirePad")).max(board::class_clearance(brd, Some(signal), c.signal.as_deref()));
        for (li, l) in layers.iter().enumerate() {
            if c.layers & board::layer_bit(*l) == 0 {
                continue;
            }
            if !own {
                grid.each_near(&c.shape, clear + opt.width / 2.0 + 0.001, |i| blocked[li * n + i] = true);
            }
        }
        // No via on top of pads, or too close to anything else.
        let via_gap = if own { 0.0 } else { clear };
        if !own || matches!(c.kind, Kind::Pad | Kind::Smd) {
            grid.each_near(&c.shape, via_gap + via_d / 2.0 + 0.001, |i| no_via[i] = true);
        }
    }
    for e in edges {
        let d = rules.len("mdCopperDimension");
        grid.each_near(e, d + opt.width / 2.0, |i| {
            for li in 0..nl {
                blocked[li * n + i] = true;
            }
        });
        grid.each_near(e, d + via_d / 2.0, |i| no_via[i] = true);
    }
    let mut goal = vec![false; n * nl];
    let mut starts = vec![];
    let mark = |cluster: &[usize], out: &mut dyn FnMut(usize)| {
        for &ci in cluster {
            let c = &copper[ci];
            for (li, l) in layers.iter().enumerate() {
                if c.layers & board::layer_bit(*l) == 0 {
                    continue;
                }
                let mut any = false;
                // Cells well inside this copper are places to start or arrive.
                grid.each_near(&c.shape, 0.0, |i| {
                    any = true;
                    out(li * n + i)
                });
                if !any {
                    for a in &c.anchors {
                        let x = ((a.0 - grid.x0) / grid.step).round() as i64;
                        let y = ((a.1 - grid.y0) / grid.step).round() as i64;
                        if x >= 0 && y >= 0 && (x as usize) < grid.nx && (y as usize) < grid.ny {
                            out(li * n + y as usize * grid.nx + x as usize);
                        }
                    }
                }
            }
        }
    };
    let mut tbox = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    mark(to, &mut |s| {
        goal[s] = true;
        let p = grid.point(s % n);
        tbox = (tbox.0.min(p.0), tbox.1.min(p.1), tbox.2.max(p.0), tbox.3.max(p.1));
    });
    mark(from, &mut |s| starts.push(s));
    if starts.is_empty() || tbox.0 > tbox.2 {
        return None;
    }
    // Costs in tenths of a grid step.
    let h = |s: usize| {
        let p = grid.point(s % n);
        let dx = ((tbox.0 - p.0).max(p.0 - tbox.2).max(0.0) / grid.step) as u32;
        let dy = ((tbox.1 - p.1).max(p.1 - tbox.3).max(0.0) / grid.step) as u32;
        10 * dx.max(dy) + 4 * dx.min(dy)
    };
    let mut best = vec![u32::MAX; n * nl];
    let mut prev = vec![u32::MAX; n * nl];
    let mut dir = vec![8u8; n * nl];
    let mut heap = BinaryHeap::new();
    for s in starts {
        best[s] = 0;
        heap.push(Reverse((h(s), 0u32, s)));
    }
    let via_cost = 80;
    let mut end = None;
    while let Some(Reverse((_, g, s))) = heap.pop() {
        if g > best[s] {
            continue;
        }
        if goal[s] {
            end = Some(s);
            break;
        }
        let (li, c) = (s / n, s % n);
        let (x, y) = ((c % grid.nx) as i64, (c / grid.nx) as i64);
        let came = dir[s];
        let mut step = |t: usize, cost: u32, d: u8, heap: &mut BinaryHeap<Reverse<(u32, u32, usize)>>| {
            let ng = g + cost;
            if ng < best[t] {
                best[t] = ng;
                prev[t] = s as u32;
                dir[t] = d;
                heap.push(Reverse((ng + h(t), ng, t)));
            }
        };
        for (d, (dx, dy)) in DIRS.iter().enumerate() {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= grid.nx as i64 || ny >= grid.ny as i64 {
                continue;
            }
            let t = li * n + ny as usize * grid.nx + nx as usize;
            if blocked[t] && !goal[t] {
                continue;
            }
            let mut cost = if d % 2 == 0 { 10 } else { 14 };
            if came != 8 && came != d as u8 {
                cost += 3;
            }
            // Top prefers across, bottom prefers up and down.
            if nl > 1 && ((li == 0 && *dx == 0) || (li == 1 && *dy == 0)) {
                cost += 3;
            }
            step(t, cost, d as u8, &mut heap);
        }
        if nl > 1 && !no_via[c] {
            let t = (1 - li) * n + c;
            if !blocked[t] {
                step(t, via_cost, 8, &mut heap);
            }
        }
    }
    let mut s = end?;
    let mut path = vec![s];
    while prev[s] != u32::MAX {
        s = prev[s] as usize;
        path.push(s);
    }
    path.reverse();
    // Keep only corners and layer changes.
    let mut pts: Vec<(Pt, usize)> = vec![];
    for (i, &s) in path.iter().enumerate() {
        let p = grid.point(s % n);
        let l = s / n;
        let keep = i == 0 || i + 1 == path.len() || {
            let (a, b) = (path[i - 1], path[i + 1]);
            let (pa, pb) = (grid.point(a % n), grid.point(b % n));
            a / n != l || b / n != l || ((p.0 - pa.0) * (pb.1 - p.1) - (p.1 - pa.1) * (pb.0 - p.0)).abs() > 1e-9
        };
        if keep {
            pts.push((p, l));
        }
    }
    // Reach the pad centres at both ends.
    let snap = |cluster: &[usize], p: Pt, l: usize| {
        cluster
            .iter()
            .map(|&i| &copper[i])
            .filter(|c| matches!(c.kind, Kind::Pad | Kind::Smd | Kind::Via) && c.layers & board::layer_bit(layers[l]) != 0 && c.shape.point_dist(p) <= 1e-6)
            .map(|c| c.anchors[0])
            .next()
    };
    if let Some(a) = snap(from, pts[0].0, pts[0].1) {
        pts.insert(0, (a, pts[0].1));
    }
    let last = *pts.last()?;
    if let Some(a) = snap(to, last.0, last.1) {
        pts.push((a, last.1));
    }
    let mut found = Found { segments: vec![], vias: vec![] };
    for w in pts.windows(2) {
        if w[0].1 != w[1].1 {
            found.vias.push(w[0].0);
        } else if !same(w[0].0, w[1].0) {
            found.segments.push((w[0].0, w[1].0, layers[w[0].1]));
        }
    }
    Some(found)
}

// ---------- finding a way by hand ----------

/// What a track of one signal, on one layer, has to keep clear of.
pub struct World {
    obstacles: Vec<(Shape, f64)>,
    width: f64,
}

impl World {
    pub fn new(brd: &Node, signal: &str, layer: u16, width: f64) -> World {
        let rules = Rules::of(Some(brd));
        let bit = board::layer_bit(layer);
        let copper = board::copper(brd, &rules);
        let standing = crate::check::standing_signals(&copper);
        let mut obstacles: Vec<(Shape, f64)> = copper
            .iter()
            .zip(&standing)
            .filter(|(c, own)| c.layers & bit != 0 && own.as_deref() != Some(signal))
            .map(|(c, _)| (c.shape.clone(), crate::extra::needed(&rules, brd, signal, c)))
            .collect();
        obstacles.extend(board::holes(brd).into_iter().map(|(at, d)| (Shape::disc(at, d), rules.len("mdDrill"))));
        obstacles.extend(board::drawings(brd).into_iter().filter(|d| d.layer == 20).map(|d| (d.shape, rules.len("mdCopperDimension"))));
        World { obstacles, width }
    }

    pub fn clear(&self, a: Pt, b: Pt) -> bool {
        let t = Shape::capsule(a, b, self.width);
        self.obstacles.iter().all(|(s, gap)| t.gap(s) >= gap - 1e-4)
    }

    /// A way from one point to another in 45 degree steps that keeps clear of
    /// everything, if there is one nearby.
    pub fn around(&self, from: Pt, to: Pt) -> Option<Vec<Pt>> {
        // Look a fair way round, but not over the whole of a large board.
        let room = (dist(from, to) * 0.5).clamp(8.0, 30.0);
        let lo = (from.0.min(to.0) - room, from.1.min(to.1) - room);
        let hi = (from.0.max(to.0) + room, from.1.max(to.1) + room);
        let mut step = (self.width / 2.0).clamp(0.127, 0.5);
        while ((hi.0 - lo.0) / step) * ((hi.1 - lo.1) / step) > 160_000.0 {
            step *= 1.3;
        }
        // The grid passes through the start.
        let grid = Grid {
            x0: from.0 - ((from.0 - lo.0) / step).floor() * step,
            y0: from.1 - ((from.1 - lo.1) / step).floor() * step,
            step,
            nx: ((hi.0 - lo.0) / step) as usize + 2,
            ny: ((hi.1 - lo.1) / step) as usize + 2,
        };
        let n = grid.nx * grid.ny;
        let mut blocked = vec![false; n];
        for (s, gap) in &self.obstacles {
            grid.each_near(s, gap + self.width / 2.0, |i| blocked[i] = true);
        }
        let cell = |p: Pt| {
            let x = ((p.0 - grid.x0) / step).round() as usize;
            let y = ((p.1 - grid.y0) / step).round() as usize;
            (y < grid.ny && x < grid.nx).then(|| y * grid.nx + x)
        };
        let (start, goal) = (cell(from)?, cell(to)?);
        let (gx, gy) = ((goal % grid.nx) as i64, (goal / grid.nx) as i64);
        let h = |c: usize| {
            let dx = ((c % grid.nx) as i64 - gx).unsigned_abs() as u32;
            let dy = ((c / grid.nx) as i64 - gy).unsigned_abs() as u32;
            10 * dx.max(dy) + 4 * dx.min(dy)
        };
        let mut best = vec![u32::MAX; n];
        let mut prev = vec![usize::MAX; n];
        let mut dir = vec![8u8; n];
        let mut heap = BinaryHeap::from([Reverse((h(start), 0u32, start))]);
        best[start] = 0;
        while let Some(Reverse((_, g, c))) = heap.pop() {
            if c == goal {
                break;
            }
            if g > best[c] {
                continue;
            }
            let (x, y) = ((c % grid.nx) as i64, (c / grid.nx) as i64);
            for (d, (dx, dy)) in DIRS.iter().enumerate() {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= grid.nx as i64 || ny >= grid.ny as i64 {
                    continue;
                }
                let t = ny as usize * grid.nx + nx as usize;
                if blocked[t] && t != goal {
                    continue;
                }
                let turn = if dir[c] != 8 && dir[c] != d as u8 { 6 } else { 0 };
                let ng = g + if d % 2 == 0 { 10 } else { 14 } + turn;
                if ng < best[t] {
                    best[t] = ng;
                    prev[t] = c;
                    dir[t] = d as u8;
                    heap.push(Reverse((ng + h(t), ng, t)));
                }
            }
        }
        if prev[goal] == usize::MAX {
            return None;
        }
        let mut cells = vec![goal];
        let mut c = goal;
        while c != start {
            c = prev[c];
            cells.push(c);
        }
        cells.reverse();
        let mut pts: Vec<Pt> = cells.iter().map(|&c| grid.point(c)).collect();
        pts[0] = from;
        // Arrive exactly, which may take one last bend.
        pts.pop()?;
        let last = *pts.last()?;
        pts.extend(crate::drag::connect(last, to, sub(to, last), false).into_iter().skip(1));
        // Pull it tight: the furthest point reachable with one bend.
        let mut out = vec![pts[0]];
        let mut i = 0;
        while i + 1 < pts.len() {
            let mut next = (i + 1, vec![pts[i + 1]]);
            for j in (i + 1..pts.len()).rev() {
                let hint = out.len().checked_sub(2).map(|k| sub(pts[i], out[k])).unwrap_or(sub(pts[j], pts[i]));
                let one = crate::drag::connect(pts[i], pts[j], hint, false);
                if one.windows(2).all(|s| self.clear(s[0], s[1])) {
                    next = (j, one[1..].to_vec());
                    break;
                }
            }
            out.extend(next.1);
            i = next.0;
        }
        // Runs that carry straight on become one.
        let mut k = 1;
        while k + 1 < out.len() {
            let (u, v) = (sub(out[k], out[k - 1]), sub(out[k + 1], out[k]));
            if dist(out[k], out[k - 1]) < 1e-3 || ((u.0 * v.1 - u.1 * v.0).abs() < 1e-6 && u.0 * v.0 + u.1 * v.1 > 0.0) {
                out.remove(k);
            } else {
                k += 1;
            }
        }
        out.windows(2).all(|s| self.clear(s[0], s[1])).then_some(out)
    }
}

/// Routes what it can and returns (routed, still open).
pub fn autoroute(brd: &mut Node, opt: Options) -> (usize, usize) {
    let rules = Rules::of(Some(brd));
    let edges: Vec<Shape> = brd
        .list("plain")
        .iter()
        .filter(|w| w.tag == "wire" && w.i("layer") == 20)
        .flat_map(|w| {
            let (a, b) = ends(w);
            arc_points(a, b, w.f("curve")).windows(2).map(|s| Shape::capsule(s[0], s[1], 0.0)).collect::<Vec<_>>()
        })
        .collect();
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let start = board::copper(brd, &rules);
    for s in edges.iter().chain(start.iter().map(|c| &c.shape)) {
        let x = s.bbox();
        b = (b.0.min(x.0), b.1.min(x.1), b.2.max(x.2), b.3.max(x.3));
    }
    if b.0 > b.2 {
        return (0, 0);
    }
    if edges.is_empty() {
        b = (b.0 - 5.0, b.1 - 5.0, b.2 + 5.0, b.3 + 5.0);
    }
    let mut step = opt.grid.max(0.1);
    while ((b.2 - b.0) / step) * ((b.3 - b.1) / step) > 1_500_000.0 {
        step *= 1.5;
    }
    let grid = Grid {
        x0: (b.0 / step).floor() * step,
        y0: (b.1 / step).floor() * step,
        step,
        nx: ((b.2 - b.0) / step) as usize + 3,
        ny: ((b.3 - b.1) / step) as usize + 3,
    };
    let layers: &[u16] = if rules.two_layers() { &[1, 16] } else { &[1] };

    // All open connections, shortest first.
    let mut todo: Vec<(f64, String, Pt, Pt)> = vec![];
    for s in brd.list("signals") {
        for w in s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 19) {
            let (p, q) = ends(w);
            todo.push((dist(p, q), s.s("name").to_string(), p, q));
        }
    }
    todo.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(at) = opt.only {
        let nearest = todo.iter().enumerate().min_by(|a, b| seg_point(a.1 .2, a.1 .3, at).total_cmp(&seg_point(b.1 .2, b.1 .3, at))).map(|x| x.0);
        todo = nearest.map(|i| vec![todo.swap_remove(i)]).unwrap_or_default();
    }
    let (mut done, mut failed) = (0, 0);
    let began = std::time::Instant::now();
    for (_, name, p, q) in todo {
        if began.elapsed().as_secs() > 90 {
            failed += 1;
            continue;
        }
        let copper = board::copper(brd, &rules);
        let pours = pour::with(brd, &rules, &copper);
        let members = rats::by_signal(&copper).remove(name.as_str()).unwrap_or_default();
        let own: Vec<_> = pours.iter().filter(|x| x.signal == name).collect();
        let groups = rats::clusters(&copper, &members, &own);
        let group_at = |p: Pt| groups.iter().position(|g| g.iter().any(|&i| copper[i].anchors.iter().any(|a| same(*a, p))));
        let (Some(a), Some(c)) = (group_at(p), group_at(q)) else { continue };
        if a == c {
            continue;
        }
        match search(brd, &rules, &copper, &edges, &grid, &name, &groups[a], &groups[c], opt, layers) {
            Some(f) => {
                if let Some(s) = brd.child_mut("signals").and_then(|s| s.children.iter_mut().find(|s| s.s("name") == name)) {
                    for (a, b, l) in f.segments {
                        s.children.push(wire(a, b, opt.width, l));
                    }
                    for v in f.vias {
                        s.children.push(Node::new("via").withf("x", v.0).withf("y", v.1).with("extent", "1-16").withf("drill", opt.drill));
                    }
                }
                done += 1;
            }
            None => failed += 1,
        }
    }
    (done, failed)
}
