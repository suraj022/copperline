//! Factory files: Gerber (RS-274X), Excellon drills, parts list and placement.

use crate::board::{self, Copper, Kind};
use crate::geom::*;
use crate::model::*;
use crate::pour;
use crate::scene::{self, Prim, Scene};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};

pub(crate) struct Gerber {
    body: String,
    apertures: Vec<i64>,
    current: usize,
}

fn coord(v: f64) -> i64 {
    (v * 10_000.0).round() as i64
}

impl Gerber {
    pub(crate) fn new() -> Gerber {
        Gerber { body: String::new(), apertures: vec![], current: usize::MAX }
    }
    fn aperture(&mut self, d: f64) {
        let k = coord(d.max(0.05));
        let i = match self.apertures.iter().position(|a| *a == k) {
            Some(i) => i,
            None => {
                self.apertures.push(k);
                self.apertures.len() - 1
            }
        };
        if i != self.current {
            self.current = i;
            let _ = writeln!(self.body, "D{}*", i + 10);
        }
    }
    fn polarity(&mut self, dark: bool) {
        self.body.push_str(if dark { "%LPD*%\n" } else { "%LPC*%\n" });
    }
    fn region(&mut self, pts: &[Pt]) {
        if pts.len() < 3 {
            return;
        }
        self.body.push_str("G36*\n");
        let _ = writeln!(self.body, "X{}Y{}D02*", coord(pts[0].0), coord(pts[0].1));
        for p in pts.iter().skip(1).chain(pts.first()) {
            let _ = writeln!(self.body, "X{}Y{}D01*", coord(p.0), coord(p.1));
        }
        self.body.push_str("G37*\n");
    }
    fn path(&mut self, pts: &[Pt], w: f64) {
        if pts.is_empty() {
            return;
        }
        self.aperture(w);
        let _ = writeln!(self.body, "X{}Y{}D02*", coord(pts[0].0), coord(pts[0].1));
        for p in &pts[1..] {
            let _ = writeln!(self.body, "X{}Y{}D01*", coord(p.0), coord(p.1));
        }
    }
    fn flash(&mut self, p: Pt, d: f64) {
        self.aperture(d);
        let _ = writeln!(self.body, "X{}Y{}D03*", coord(p.0), coord(p.1));
    }
    fn shape(&mut self, s: &Shape) {
        match s.pts.len() {
            0 => {}
            1 => self.flash(s.pts[0], 2.0 * s.r),
            2 => {
                if same(s.pts[0], s.pts[1]) {
                    self.flash(s.pts[0], 2.0 * s.r)
                } else {
                    self.path(&s.pts, 2.0 * s.r)
                }
            }
            _ => {
                self.region(&s.pts);
                if s.r > 0.001 {
                    let mut ring = s.pts.clone();
                    ring.push(s.pts[0]);
                    self.path(&ring, 2.0 * s.r);
                }
            }
        }
    }
    pub(crate) fn finish(self, function: &str) -> String {
        let mut out = format!(
            "%TF.GenerationSoftware,Copperline,0.1*%\n%TF.FileFunction,{function}*%\n%FSLAX34Y34*%\n%MOMM*%\nG01*\n%LPD*%\n"
        );
        for (i, a) in self.apertures.iter().enumerate() {
            let _ = writeln!(out, "%ADD{}C,{:.4}*%", i + 10, *a as f64 / 10_000.0);
        }
        out.push_str(&self.body);
        out.push_str("M02*\n");
        out
    }
}

fn points(flat: &[f64]) -> Vec<Pt> {
    flat.chunks_exact(2).map(|c| (c[0], c[1])).collect()
}

fn draw_prim(g: &mut Gerber, p: &Prim) {
    let pts = points(&p.p);
    match p.k {
        "p" => g.shape(&Shape { pts, r: p.w / 2.0 }),
        "l" | "t" => g.path(&pts, p.w.max(0.1)),
        _ => {}
    }
}

pub(crate) struct Board {
    rules: Rules,
    copper: Vec<Copper>,
    prims: Vec<Prim>,
}

impl Board {
    pub(crate) fn of(doc: &Doc) -> Board {
        let brd = doc.body();
        let rules = Rules::of(Some(brd));
        Board { copper: board::copper(brd, &rules), prims: scene::board_scene(doc, &[]).prims, rules }
    }

    fn copper_file(&self, brd: &crate::xml::Node, layer: u16, function: &str) -> String {
        let mut g = Gerber::new();
        self.copper_into(&mut g, brd, layer);
        g.finish(function)
    }

    /// Everything that is copper on one layer: poured areas, pads, vias, traces.
    pub(crate) fn copper_into(&self, g: &mut Gerber, brd: &crate::xml::Node, layer: u16) {
        let bit = board::layer_bit(layer);
        // Poured copper first, as one: each piece, then its holes cleared.
        let pours = pour::with(brd, &self.rules, &self.copper);
        let on_layer: Vec<&pour::Pour> = pours.iter().filter(|p| p.layer == layer && !p.empty).collect();
        for piece in pour::merged(&on_layer) {
            g.polarity(true);
            g.region(&piece[0]);
            if piece.len() > 1 {
                g.polarity(false);
                for hole in &piece[1..] {
                    g.region(hole);
                }
            }
        }
        g.polarity(true);
        for c in self.copper.iter().filter(|c| c.layers & bit != 0) {
            g.shape(&c.shape);
        }
    }

    /// Solder mask openings (`paste` false) or solder paste stencil: the
    /// shapes that follow from pads, and the drawing layer to add to them.
    fn openings(&self, brd: &crate::xml::Node, top: bool, paste: bool) -> (Vec<Shape>, u16) {
        let mut out = vec![];
        let layer = if top { 1 } else { 16 };
        for e in brd.list("elements") {
            let Some(pkg) = board::package(brd, e) else { continue };
            let place = place_of(e);
            for c in &pkg.children {
                if c.tag == "pad" && !paste && c.s("stop") != "no" {
                    let mut s = board::pad_shape(c, &place, &self.rules);
                    s.r += self.rules.stop_frame(self.rules.pad_diameter(c));
                    out.push(s);
                } else if c.tag == "smd" {
                    let l = c.i("layer") as u16;
                    let l = if place.rot.mirror { board::flip_layer(l) } else { l };
                    if l != layer {
                        continue;
                    }
                    if paste && c.s("cream") != "no" {
                        out.push(board::smd_shape(c, &place, -self.rules.len("mlMinCreamFrame"), &self.rules));
                    } else if !paste && c.s("stop") != "no" {
                        out.push(board::smd_shape(c, &place, self.rules.stop_frame(c.f("dx").min(c.f("dy"))), &self.rules));
                    }
                }
            }
        }
        if !paste {
            for c in self.copper.iter().filter(|c| c.kind == Kind::Via && c.layers & board::layer_bit(layer) != 0) {
                let via = brd.find(c.obj);
                if via.is_some_and(|v| v.f("drill") > self.rules.len("mlViaStopLimit")) {
                    let mut s = c.shape.clone();
                    s.r += self.rules.stop_frame(self.rules.len("mlMinStopFrame"));
                    out.push(s);
                }
            }
        }
        // Openings or paste drawn by hand on the stop and cream layers.
        let drawn = match (top, paste) {
            (true, false) => 29,
            (false, false) => 30,
            (true, true) => 31,
            (false, true) => 32,
        };
        (out, drawn)
    }

    fn mask_file(&self, brd: &crate::xml::Node, top: bool, paste: bool, function: &str) -> String {
        let mut g = Gerber::new();
        self.openings_into(&mut g, brd, top, paste);
        g.finish(function)
    }

    pub(crate) fn openings_into(&self, g: &mut Gerber, brd: &crate::xml::Node, top: bool, paste: bool) {
        g.polarity(true);
        let (shapes, drawn) = self.openings(brd, top, paste);
        for s in &shapes {
            g.shape(s);
        }
        self.drawn_into(g, &[drawn]);
    }

    /// What is drawn on these layers, as it is.
    pub(crate) fn drawn_into(&self, g: &mut Gerber, layers: &[u16]) {
        for p in self.prims.iter().filter(|p| layers.contains(&p.l)) {
            draw_prim(g, p);
        }
    }

    fn layers_file(&self, layers: &[u16], function: &str) -> String {
        let mut g = Gerber::new();
        self.drawn_into(&mut g, layers);
        g.finish(function)
    }
}

/// Every drilled hole: diameter, place and the copper layers it goes through.
fn drills(brd: &crate::xml::Node) -> Vec<(f64, Pt, (u16, u16))> {
    drills_of(brd, true, true, true)
}

pub(crate) fn drills_of(brd: &crate::xml::Node, plated: bool, unplated: bool, vias: bool) -> Vec<(f64, Pt, (u16, u16))> {
    let mut out = vec![];
    let through = (1, 16);
    let mut add = |d: f64, p: Pt, span: (u16, u16)| {
        if d > 0.0 {
            out.push((d, p, span))
        }
    };
    for e in brd.list("elements") {
        if let Some(pkg) = board::package(brd, e) {
            let place = place_of(e);
            for c in pkg.children.iter().filter(|c| (c.tag == "pad" && plated) || (c.tag == "hole" && unplated)) {
                add(c.f("drill"), place.pt((c.f("x"), c.f("y"))), through);
            }
        }
    }
    for s in brd.list("signals") {
        for v in s.children.iter().filter(|c| c.tag == "via" && vias) {
            add(v.f("drill"), (v.f("x"), v.f("y")), board::via_span(v));
        }
    }
    for h in brd.list("plain").iter().filter(|h| h.tag == "hole" && unplated) {
        add(h.f("drill"), (h.f("x"), h.f("y")), through);
    }
    out
}

/// One Excellon file for each pair of layers that is drilled between, through
/// holes first.
pub fn drill_files(brd: &crate::xml::Node) -> Vec<(String, String)> {
    excellon(drills(brd)).into_iter().map(|((from, to), text)| (format!("drill_{from}_{to}.xln"), text)).collect()
}

/// The text of the drill file of each layer span; through holes always have one.
pub(crate) fn excellon(found: Vec<(f64, Pt, (u16, u16))>) -> Vec<((u16, u16), String)> {
    let mut spans: BTreeMap<(u16, u16), BTreeMap<i64, Vec<Pt>>> = BTreeMap::new();
    spans.entry((1, 16)).or_default();
    for (d, p, span) in found {
        spans.entry(span).or_default().entry((d * 1000.0).round() as i64).or_default().push(p);
    }
    spans
        .into_iter()
        .map(|((from, to), holes)| {
            let mut out = format!("M48\n;Drill file from Copperline, metric, layers {from} to {to}\nMETRIC,TZ,000.000\n");
            for (i, d) in holes.keys().enumerate() {
                let _ = writeln!(out, "T{:02}C{:.3}", i + 1, *d as f64 / 1000.0);
            }
            out.push_str("%\nG90\nG05\n");
            for (i, list) in holes.values().enumerate() {
                let _ = writeln!(out, "T{:02}", i + 1);
                for p in list {
                    let _ = writeln!(out, "X{:.3}Y{:.3}", p.0, p.1);
                }
            }
            out.push_str("T0\nM30\n");
            ((from, to), out)
        })
        .collect()
}

fn csv(v: &str) -> String {
    if v.contains([',', '"', '\n']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_string()
    }
}

/// Parts grouped by value and package.
pub fn bom(brd: &crate::xml::Node) -> String {
    let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for e in brd.list("elements").iter().filter(|e| e.s("populate") != "no") {
        groups.entry((e.s("value").into(), e.s("package").into())).or_default().push(e.s("name").into());
    }
    let mut out = String::from("Quantity,Value,Package,Parts\n");
    for ((value, package), parts) in groups {
        let _ = writeln!(out, "{},{},{},{}", parts.len(), csv(&value), csv(&package), csv(&parts.join(" ")));
    }
    out
}

pub fn placement(brd: &crate::xml::Node, back: bool) -> String {
    let mut out = String::from("Name,X (mm),Y (mm),Angle,Value,Package\n");
    for e in brd.list("elements") {
        let r = Rot::parse(e.s("rot"));
        if r.mirror == back {
            let _ = writeln!(out, "{},{:.3},{:.3},{},{},{}", csv(e.s("name")), e.f("x"), e.f("y"), r.angle, csv(e.s("value")), csv(e.s("package")));
        }
    }
    out
}

/// The areas enclosed by the outline lines. Boards on a panel may share an
/// edge, and lines may meet or overlap part way, so the lines are treated as a
/// flat network and each enclosed face of it is returned.
pub fn faces(lines: &[Vec<Pt>]) -> Vec<Vec<Pt>> {
    // Ends closer than 0.01 mm are one point.
    let mut at: Vec<Pt> = vec![];
    let mut seen: HashMap<(i64, i64), usize> = HashMap::new();
    let mut node = |p: Pt, at: &mut Vec<Pt>| {
        let (x, y) = ((p.0 * 100.0).round() as i64, (p.1 * 100.0).round() as i64);
        let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, y + j))).find_map(|k| seen.get(&k).copied().filter(|&n| dist(at[n], p) < 0.01));
        near.unwrap_or_else(|| {
            at.push(p);
            seen.insert((x, y), at.len() - 1);
            at.len() - 1
        })
    };
    let segments: Vec<(usize, usize)> = lines
        .iter()
        .flat_map(|l| l.windows(2))
        .map(|s| (node(s[0], &mut at), node(s[1], &mut at)))
        .filter(|s| s.0 != s.1)
        .collect();
    // Each line is split wherever another one ends on it.
    let mut next: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); at.len()];
    for (a, b) in segments {
        let (p, q) = (at[a], at[b]);
        let along = |n: usize| (at[n].0 - p.0) * (q.0 - p.0) + (at[n].1 - p.1) * (q.1 - p.1);
        let mut on: Vec<usize> = (0..at.len()).filter(|&n| n == a || n == b || seg_point(p, q, at[n]) < 0.01).collect();
        on.sort_by(|&m, &n| along(m).total_cmp(&along(n)));
        for w in on.windows(2) {
            next[w[0]].insert(w[1]);
            next[w[1]].insert(w[0]);
        }
    }
    // Loose ends enclose nothing.
    while let Some(n) = (0..next.len()).find(|&n| next[n].len() == 1) {
        let other = next[n].pop_first().unwrap_or(n);
        next[other].remove(&n);
    }
    let angle = |from: usize, to: usize| (at[to].1 - at[from].1).atan2(at[to].0 - at[from].0);
    let mut used = HashSet::new();
    let mut out = vec![];
    for start in 0..next.len() {
        for &second in &next[start] {
            let (mut u, mut v) = (start, second);
            let mut face = vec![at[u]];
            while used.insert((u, v)) {
                face.push(at[v]);
                // Turn as sharply as possible, which walks round one face.
                let back = angle(v, u);
                let turn = |w: usize| {
                    let d = (back - angle(v, w)).rem_euclid(std::f64::consts::TAU);
                    if d < 1e-9 { std::f64::consts::TAU } else { d }
                };
                let Some(&w) = next[v].iter().min_by(|&&a, &&b| turn(a).total_cmp(&turn(b))) else { break };
                (u, v) = (v, w);
            }
            // Counter-clockwise walks are insides; the other way is the outside.
            let area: f64 = face.windows(2).map(|s| s[0].0 * s[1].1 - s[1].0 * s[0].1).sum();
            if face.len() > 3 && area > 1e-6 {
                out.push(face);
            }
        }
    }
    out
}

/// Whether a line is just the ring drawn round a drilled hole.
fn hole_ring(pts: &[Pt], holes: &[(f64, Pt)]) -> bool {
    holes.iter().any(|(d, c)| pts.iter().all(|p| (dist(*p, *c) - d / 2.0).abs() < 1e-3))
}

/// The areas the outline layer encloses, and whether there are any.
fn outline_of(brd: &crate::xml::Node, prims: &[Prim], layer: u16) -> (Vec<Vec<Pt>>, bool) {
    let holes: Vec<(f64, Pt)> = drills(brd).into_iter().filter(|h| h.2 == (1, 16)).map(|h| (h.0, h.1)).collect();
    let edge: Vec<Vec<Pt>> = prims
        .iter()
        .filter(|p| p.l == layer && p.k != "t" && p.k != "h")
        .map(|p| {
            let mut pts = points(&p.p);
            if p.k == "p" {
                pts.push(pts[0]);
            }
            pts
        })
        .filter(|p| p.len() > 1 && !hole_ring(p, &holes))
        .collect();
    let found = faces(&edge);
    let closed = !found.is_empty();
    (found, closed)
}

pub fn outline(doc: &Doc) -> (Vec<Vec<Pt>>, bool) {
    outline_of(doc.body(), &scene::board_scene(doc, &[]).prims, 20)
}

/// The areas that closed lines on the milling layer cut out of the board.
pub fn milled(doc: &Doc) -> Vec<Vec<Pt>> {
    outline_of(doc.body(), &scene::board_scene(doc, &[]).prims, 46).0
}

/// The board as it will come back from the factory, built from the same
/// shapes as the factory files.
pub fn preview(doc: &Doc) -> Value {
    let brd = doc.body();
    let rules = Rules::of(Some(brd));
    let b = Board { copper: board::copper(brd, &rules), prims: scene::board_scene(doc, &[]).prims, rules };
    let pours = pour::with(brd, &b.rules, &b.copper);
    let side = |top: bool| {
        let layer = if top { 1 } else { 16 };
        let bit = board::layer_bit(layer);
        // Poured areas alone, so each is cut out on its own.
        let areas: Vec<Prim> = pours.iter().filter(|p| p.layer == layer && !p.empty).map(scene::pour_prim).collect();
        let mut copper = Scene::default();
        for c in b.copper.iter().filter(|c| c.layers & bit != 0) {
            copper.shape(layer, c.obj, &c.shape);
        }
        let (shapes, drawn) = b.openings(brd, top, false);
        let mut mask = Scene::default();
        for s in &shapes {
            mask.shape(drawn, 0, s);
        }
        mask.prims.extend(b.prims.iter().filter(|p| p.l == drawn).cloned());
        let legend = if top { [21, 25] } else { [22, 26] };
        let silk: Vec<&Prim> = b.prims.iter().filter(|p| legend.contains(&p.l)).collect();
        json!({"pours": areas, "copper": copper.prims, "mask": mask.prims, "silk": silk})
    };
    let holes: Vec<(f64, Pt)> = drills(brd).into_iter().filter(|h| h.2 == (1, 16)).map(|h| (h.0, h.1)).collect();
    let (mut outline, closed) = outline_of(brd, &b.prims, 20);

    // The overall size; without a closed outline, that of everything drawn.
    let mut size = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let all: Vec<Pt> = if closed { outline.concat() } else { b.prims.iter().flat_map(|p| points(&p.p)).collect() };
    for p in all {
        size = (size.0.min(p.0), size.1.min(p.1), size.2.max(p.0), size.3.max(p.1));
    }
    if size.0 > size.2 {
        size = (0.0, 0.0, 10.0, 10.0);
    }
    if !closed {
        let (x0, y0, x1, y1) = size;
        outline = vec![vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]];
    }
    let flat = |l: &Vec<Pt>| l.iter().flat_map(|p| [p.0, p.1]).collect::<Vec<f64>>();
    let colors: serde_json::Map<String, Value> = brd
        .list("mfgpreviewcolors")
        .iter()
        .map(|c| (c.s("name").to_string(), json!(c.s("color"))))
        .collect();
    json!({
        "outline": outline.iter().map(flat).collect::<Vec<_>>(),
        "closed": closed,
        "bounds": [size.0, size.1, size.2, size.3],
        "milling": b.prims.iter().filter(|p| p.l == 46).collect::<Vec<_>>(),
        "holes": holes.iter().map(|(d, p)| [p.0, p.1, *d]).collect::<Vec<_>>(),
        "top": side(true),
        "bottom": side(false),
        "colors": colors,
    })
}

/// The copper on the two outer faces, top first: each face's pieces under the
/// solder mask, then its bare ones, all within `material`.
pub fn copper_faces(doc: &Doc, material: &[pour::Ring]) -> [(Vec<pour::Piece>, Vec<pour::Piece>); 2] {
    let brd = doc.body();
    let rules = Rules::of(Some(brd));
    let b = Board { copper: board::copper(brd, &rules), prims: scene::board_scene(doc, &[]).prims, rules };
    let pours = pour::with(brd, &b.rules, &b.copper);
    [true, false].map(|top| {
        let layer = if top { 1 } else { 16 };
        // Hatched pours stay out: thousands of tiny holes make the file too big to open.
        let on_layer: Vec<&pour::Pour> = pours.iter().filter(|p| p.layer == layer && !p.empty && brd.find(p.id).is_none_or(|poly| poly.s("pour") != "hatch")).collect();
        let copper: Vec<Shape> = b.copper.iter().filter(|c| c.layers & board::layer_bit(layer) != 0).map(|c| c.shape.clone()).collect();
        let (mut openings, drawn) = b.openings(brd, top, false);
        // Openings drawn by hand: areas, and lines of their own width.
        for p in b.prims.iter().filter(|p| p.l == drawn) {
            let pts = points(&p.p);
            match p.k {
                "p" => openings.push(Shape { pts, r: p.w / 2.0 }),
                "l" | "t" => openings.extend(pts.windows(2).map(|s| Shape::capsule(s[0], s[1], p.w.max(0.1)))),
                _ => {}
            }
        }
        pour::faced(&on_layer, &copper, material, &openings)
    })
}

/// Writes the whole manufacturing set and returns the files made.
pub fn export(doc: &Doc, folder: &Path, name: &str) -> Result<Vec<PathBuf>, String> {
    export_some(doc, folder, name, &[])
}

/// Which choice of the export dialog a file belongs to.
fn group(path: &str) -> &'static str {
    let file = path.rsplit('/').next().unwrap_or(path);
    [("copper", "copper"), ("profile", "profile"), ("soldermask", "mask"), ("solderpaste", "paste"), ("silkscreen", "silk"), ("drill", "drill")]
        .iter()
        .find(|g| file.starts_with(g.0))
        .map_or("assembly", |g| g.1)
}

/// The chosen parts of the manufacturing set; all of it when nothing is named.
pub fn export_some(doc: &Doc, folder: &Path, name: &str, want: &[&str]) -> Result<Vec<PathBuf>, String> {
    let base = folder.join(format!("{name}_manufacturing"));
    let mut made = vec![];
    for (rel, text) in file_set(doc, want) {
        let path = base.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        made.push(path);
    }
    Ok(made)
}

/// The same files as one zip to send to a board maker. Gerber and drill files
/// lie at its top level, where upload pages look for them. Returns how many
/// files went in.
pub fn export_zip(doc: &Doc, path: &Path, want: &[&str]) -> Result<usize, String> {
    let files: Vec<(String, String)> = file_set(doc, want)
        .into_iter()
        .map(|(rel, text)| match rel.strip_prefix("GerberFiles/").or_else(|| rel.strip_prefix("DrillFiles/")) {
            Some(top) => (top.to_string(), text),
            None => (rel, text),
        })
        .collect();
    zip_files(path, &files)?;
    Ok(files.len())
}

pub(crate) fn zip_files(path: &Path, files: &[(String, String)]) -> Result<(), String> {
    use std::io::Write as _;
    let fail = |e: &dyn std::fmt::Display| format!("Could not write the zip: {e}");
    // Made in memory first, so a failure leaves no half-written zip behind.
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (entry, text) in files {
        zip.start_file(entry.as_str(), zip::write::SimpleFileOptions::default()).map_err(|e| fail(&e))?;
        zip.write_all(text.as_bytes()).map_err(|e| fail(&e))?;
    }
    let bytes = zip.finish().map_err(|e| fail(&e))?.into_inner();
    std::fs::write(path, bytes).map_err(|e| fail(&e))?;
    Ok(())
}

/// Each manufacturing file as its place in the set and its text.
fn file_set(doc: &Doc, want: &[&str]) -> Vec<(String, String)> {
    let brd = doc.body();
    let rules = Rules::of(Some(brd));
    let b = Board { copper: board::copper(brd, &rules), prims: scene::board_scene(doc, &[]).prims, rules };
    // One file for every copper layer, numbered from the top as fabs expect.
    let mut files: Vec<(String, String)> = board::copper_layers(brd)
        .into_iter()
        .enumerate()
        .map(|(i, layer)| {
            let n = i + 1;
            let (file, function) = match layer {
                1 => ("copper_top".to_string(), "Copper,L1,Top".to_string()),
                16 => ("copper_bottom".to_string(), format!("Copper,L{n},Bot")),
                l => (format!("copper_inner_{l}"), format!("Copper,L{n},Inr")),
            };
            (format!("GerberFiles/{file}.gbr"), b.copper_file(brd, layer, &function))
        })
        .collect();
    files.extend([
        ("GerberFiles/profile.gbr".to_string(), b.layers_file(&[20, 46], "Profile,NP")),
        ("GerberFiles/soldermask_top.gbr".to_string(), b.mask_file(brd, true, false, "Soldermask,Top")),
        ("GerberFiles/soldermask_bottom.gbr".to_string(), b.mask_file(brd, false, false, "Soldermask,Bot")),
        ("GerberFiles/solderpaste_top.gbr".to_string(), b.mask_file(brd, true, true, "Paste,Top")),
        ("GerberFiles/solderpaste_bottom.gbr".to_string(), b.mask_file(brd, false, true, "Paste,Bot")),
        ("GerberFiles/silkscreen_top.gbr".to_string(), b.layers_file(&[21, 25], "Legend,Top")),
        ("GerberFiles/silkscreen_bottom.gbr".to_string(), b.layers_file(&[22, 26], "Legend,Bot")),
        ("Assembly/bill_of_materials.csv".to_string(), bom(brd)),
        ("Assembly/pick_and_place_front.csv".to_string(), placement(brd, false)),
        ("Assembly/pick_and_place_back.csv".to_string(), placement(brd, true)),
    ]);
    files.extend(drill_files(brd).into_iter().map(|(file, text)| (format!("DrillFiles/{file}"), text)));
    files.retain(|f| want.is_empty() || want.contains(&group(&f.0)));
    files
}
