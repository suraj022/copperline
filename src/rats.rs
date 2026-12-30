//! Ratsnest: the shortest straight "still to route" lines of every signal.

use crate::board::{self, Copper, Kind};
use crate::geom::*;
use crate::model::*;
use crate::pour::{self, Indexed, Pour};
use std::collections::HashMap;

/// Groups of a signal's copper that are already connected, as indices into
/// `copper`.
pub fn clusters(copper: &[Copper], members: &[usize], pours: &[&Pour]) -> Vec<Vec<usize>> {
    let mut root: Vec<usize> = (0..members.len()).collect();
    fn find(r: &mut [usize], mut i: usize) -> usize {
        while r[i] != i {
            r[i] = r[r[i]];
            i = r[i];
        }
        i
    }
    let boxes: Vec<_> = members.iter().map(|&i| copper[i].shape.bbox()).collect();
    for a in 0..members.len() {
        for b in a + 1..members.len() {
            let (x, y) = (&copper[members[a]], &copper[members[b]]);
            let (p, q) = (boxes[a], boxes[b]);
            if x.layers & y.layers == 0 || p.0 > q.2 || q.0 > p.2 || p.1 > q.3 || q.1 > p.3 {
                continue;
            }
            if x.shape.gap(&y.shape) <= 1e-4 {
                let (i, j) = (find(&mut root, a), find(&mut root, b));
                root[i] = j;
            }
        }
    }
    // Each separate piece of poured copper joins what it really touches, areas
    // that overlap counting as one.
    let layers: std::collections::BTreeSet<u16> = pours.iter().map(|p| p.layer).collect();
    for layer in layers {
        let bit = board::layer_bit(layer);
        let on: Vec<&Pour> = pours.iter().copied().filter(|p| p.layer == layer).collect();
        for piece in pour::merged(&on) {
            let index = Indexed::new(&piece);
            let mut first = None;
            for a in 0..members.len() {
                let c = &copper[members[a]];
                if c.layers & bit != 0 && index.touches(&c.shape) {
                    match first {
                        None => first = Some(a),
                        Some(f) => {
                            let (i, j) = (find(&mut root, a), find(&mut root, f));
                            root[i] = j;
                        }
                    }
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for a in 0..members.len() {
        let r = find(&mut root, a);
        groups.entry(r).or_default().push(members[a]);
    }
    let mut out: Vec<Vec<usize>> = groups.into_values().collect();
    out.sort_by_key(|g| g[0]);
    out
}

/// The closest pair of connection points between two groups.
fn closest(copper: &[Copper], a: &[usize], b: &[usize]) -> (f64, Pt, Pt) {
    let mut best = (f64::MAX, (0.0, 0.0), (0.0, 0.0));
    for &i in a {
        for &j in b {
            for &p in &copper[i].anchors {
                for &q in &copper[j].anchors {
                    let d = dist(p, q);
                    if d < best.0 {
                        best = (d, p, q);
                    }
                }
            }
        }
    }
    best
}

/// Minimum spanning tree over one signal's groups (Prim).
pub fn spanning(copper: &[Copper], groups: &[Vec<usize>]) -> Vec<(Pt, Pt, usize, usize)> {
    let n = groups.len();
    if n < 2 {
        return vec![];
    }
    let mut done = vec![false; n];
    let mut best: Vec<(f64, Pt, Pt, usize)> = vec![(f64::MAX, (0.0, 0.0), (0.0, 0.0), 0); n];
    let mut out = vec![];
    let mut last = 0;
    done[0] = true;
    for _ in 1..n {
        for j in 0..n {
            if !done[j] {
                let c = closest(copper, &groups[last], &groups[j]);
                if c.0 < best[j].0 {
                    best[j] = (c.0, c.1, c.2, last);
                }
            }
        }
        let Some(next) = (0..n).filter(|&j| !done[j]).min_by(|&a, &b| best[a].0.total_cmp(&best[b].0)) else { break };
        done[next] = true;
        out.push((best[next].1, best[next].2, best[next].3, next));
        last = next;
    }
    out
}

pub fn by_signal(copper: &[Copper]) -> HashMap<&str, Vec<usize>> {
    let mut m: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, c) in copper.iter().enumerate() {
        if let Some(s) = &c.signal {
            m.entry(s.as_str()).or_default().push(i);
        }
    }
    m
}

/// Replaces every airwire on the board and returns how many there are.
pub fn ratsnest(brd: &mut crate::xml::Node) -> usize {
    ratsnest_using(brd, &pour::all(brd))
}

/// The same, taking the polygons' copper as given.
pub fn ratsnest_using(brd: &mut crate::xml::Node, pours: &[Pour]) -> usize {
    if brd.list("signals").is_empty() {
        return 0;
    }
    let rules = Rules::of(Some(brd));
    let copper = board::copper(brd, &rules);
    let members = by_signal(&copper);
    let mut air: HashMap<String, Vec<(Pt, Pt)>> = HashMap::new();
    for (name, m) in &members {
        let p: Vec<&Pour> = pours.iter().filter(|p| p.signal == *name).collect();
        let groups = clusters(&copper, m, &p);
        let lines: Vec<(Pt, Pt)> = spanning(&copper, &groups).into_iter().map(|x| (x.0, x.1)).collect();
        air.insert(name.to_string(), lines);
    }
    let mut total = 0;
    if let Some(ss) = brd.child_mut("signals") {
        for s in &mut ss.children {
            let want = air.get(s.s("name")).map(Vec::as_slice).unwrap_or(&[]);
            total += want.len();
            // Leave the list alone when nothing changed, so ids stay put.
            let have: Vec<_> = s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 19).map(ends).collect();
            let unchanged = have.len() == want.len() && have.iter().zip(want).all(|(a, b)| same(a.0, b.0) && same(a.1, b.1));
            if unchanged {
                continue;
            }
            s.children.retain(|c| !(c.tag == "wire" && c.i("layer") == 19));
            for (a, b) in want {
                s.children.push(wire(*a, *b, 0.0, 19).with("extent", "1-16"));
            }
        }
    }
    total
}

/// What it takes to move a signal's airwire while it is being routed: where its
/// separately connected pieces can be reached, which piece `start` is on, and
/// the airwires drawn for it now.
pub struct Reach {
    pub groups: Vec<Vec<Pt>>,
    pub from: usize,
    pub airwires: Vec<u64>,
}

pub fn reach(brd: &crate::xml::Node, signal: &str, pours: &[Pour], start: Pt, layer: u16) -> Reach {
    let rules = Rules::of(Some(brd));
    let copper = board::copper(brd, &rules);
    let members = by_signal(&copper);
    let own: Vec<&Pour> = pours.iter().filter(|p| p.signal == signal).collect();
    let pieces = members.get(signal).map(|m| clusters(&copper, m, &own)).unwrap_or_default();
    let bit = board::layer_bit(layer);
    // The piece whose copper on this layer is nearest to where the route began.
    let off = |g: &Vec<usize>| {
        g.iter()
            .map(|&i| copper[i].shape.point_dist(start).max(0.0) + if copper[i].layers & bit == 0 { 1e-3 } else { 0.0 })
            .fold(f64::MAX, f64::min)
    };
    let from = (0..pieces.len()).min_by(|&a, &b| off(&pieces[a]).total_cmp(&off(&pieces[b]))).unwrap_or(0);
    let groups = pieces.iter().map(|g| g.iter().flat_map(|&i| copper[i].anchors.iter().copied()).collect()).collect();
    let airwires = brd
        .named("signals", signal)
        .map(|s| s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 19).map(|c| c.id).collect())
        .unwrap_or_default();
    Reach { groups, from, airwires }
}

pub fn pads_of(copper: &[Copper], g: &[usize]) -> Vec<String> {
    g.iter().filter(|&&i| matches!(copper[i].kind, Kind::Pad | Kind::Smd)).map(|&i| copper[i].label.clone()).collect()
}
