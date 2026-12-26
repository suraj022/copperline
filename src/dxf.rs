//! DXF drawings, for exchanging outlines with mechanical design programs.
//! Lines, circles, arcs and polylines are read; everything is written as lines
//! and circles, in millimetres.

use crate::geom::*;
use crate::model::wire;
use crate::scene::Prim;
use crate::xml::Node;
use std::collections::HashSet;
use std::fmt::Write;

pub fn write(prims: &[Prim], layers: &[Node], hidden: &HashSet<u64>) -> String {
    let name = |l: u16| {
        layers
            .iter()
            .find(|x| x.i("number") as u16 == l)
            .map(|x| x.s("name").to_string())
            .unwrap_or_else(|| format!("L{l}"))
    };
    let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let off: HashSet<u64> = layers.iter().filter(|l| l.s("visible") == "no").map(|l| l.i("number") as u64).collect();
    for p in prims {
        if hidden.contains(&(p.l as u64)) || off.contains(&(p.l as u64)) || p.l == 19 {
            continue;
        }
        let layer = name(p.l);
        let pts: Vec<Pt> = p.p.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        match p.k {
            "h" => {
                let _ = write!(out, "0\nCIRCLE\n8\n{layer}\n10\n{}\n20\n{}\n40\n{}\n", pts[0].0, pts[0].1, p.w / 2.0);
            }
            "g" => {}
            _ => {
                let mut pts = pts;
                if p.k == "p" {
                    pts.push(pts[0]);
                }
                for s in pts.windows(2).filter(|s| !same(s[0], s[1])) {
                    let _ = write!(out, "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", s[0].0, s[0].1, s[1].0, s[1].1);
                }
            }
        }
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

/// The drawing's shapes as lines on one layer.
pub fn read(text: &str, layer: u16, width: f64) -> Result<Vec<Node>, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let pairs: Vec<(i32, &str)> = lines.chunks_exact(2).filter_map(|c| Some((c[0].parse().ok()?, c[1]))).collect();
    // Millimetres unless the header says inches.
    let scale = pairs
        .iter()
        .position(|p| p.1 == "$INSUNITS")
        .and_then(|i| pairs.get(i + 1))
        .map_or(1.0, |p| match p.1 {
            "1" => 25.4,
            "2" => 304.8,
            "5" => 10.0,
            "6" => 1000.0,
            _ => 1.0,
        });
    let start = pairs.iter().position(|p| p.1 == "ENTITIES").ok_or("That is not a DXF drawing")?;
    let mut entities: Vec<(&str, Vec<(i32, &str)>)> = vec![];
    for &(code, value) in &pairs[start + 1..] {
        if code == 0 {
            if value == "ENDSEC" {
                break;
            }
            entities.push((value, vec![]));
        } else if let Some(e) = entities.last_mut() {
            e.1.push((code, value));
        }
    }
    let mut out = vec![];
    let get = |e: &[(i32, &str)], code: i32| e.iter().find(|p| p.0 == code).and_then(|p| p.1.parse::<f64>().ok()).unwrap_or(0.0);
    let line = |out: &mut Vec<Node>, a: Pt, b: Pt, curve: f64| {
        if !same(a, b) {
            let mut w = wire((a.0 * scale, a.1 * scale), (b.0 * scale, b.1 * scale), width, layer);
            if curve.abs() > 1e-6 {
                w.set("curve", crate::xml::num(curve));
            }
            out.push(w);
        }
    };
    // A polyline's corners with the bulge of the side that follows each.
    let run = |out: &mut Vec<Node>, pts: &[(Pt, f64)], closed: bool| {
        let n = pts.len();
        for i in 0..n.saturating_sub(if closed { 0 } else { 1 }) {
            // A bulge is the tangent of a quarter of the arc's angle.
            line(out, pts[i].0, pts[(i + 1) % n].0, 4.0 * pts[i].1.atan().to_degrees());
        }
    };
    let mut poly: Option<(Vec<(Pt, f64)>, bool)> = None;
    for (kind, e) in &entities {
        match *kind {
            "LINE" => line(&mut out, (get(e, 10), get(e, 20)), (get(e, 11), get(e, 21)), 0.0),
            "CIRCLE" => {
                let n = Node::new("circle")
                    .withf("x", get(e, 10) * scale)
                    .withf("y", get(e, 20) * scale)
                    .withf("radius", get(e, 40) * scale)
                    .withf("width", width)
                    .with("layer", layer);
                out.push(n);
            }
            "ARC" => {
                let (c, r) = ((get(e, 10), get(e, 20)), get(e, 40));
                let (from, to) = (get(e, 50), get(e, 51));
                let sweep = (to - from).rem_euclid(360.0);
                let at = |deg: f64| (c.0 + r * deg.to_radians().cos(), c.1 + r * deg.to_radians().sin());
                // Two halves, so that even nearly full circles stay true.
                line(&mut out, at(from), at(from + sweep / 2.0), sweep / 2.0);
                line(&mut out, at(from + sweep / 2.0), at(from + sweep), sweep / 2.0);
            }
            "LWPOLYLINE" => {
                let mut pts: Vec<(Pt, f64)> = vec![];
                for &(code, value) in e {
                    let v = value.parse::<f64>().unwrap_or(0.0);
                    match code {
                        10 => pts.push(((v, 0.0), 0.0)),
                        20 => {
                            if let Some(p) = pts.last_mut() {
                                p.0 .1 = v;
                            }
                        }
                        42 => {
                            if let Some(p) = pts.last_mut() {
                                p.1 = v;
                            }
                        }
                        _ => {}
                    }
                }
                run(&mut out, &pts, get(e, 70) as i64 & 1 != 0);
            }
            "POLYLINE" => poly = Some((vec![], get(e, 70) as i64 & 1 != 0)),
            "VERTEX" => {
                if let Some(p) = &mut poly {
                    p.0.push(((get(e, 10), get(e, 20)), get(e, 42)));
                }
            }
            "SEQEND" => {
                if let Some((pts, closed)) = poly.take() {
                    run(&mut out, &pts, closed);
                }
            }
            _ => {}
        }
    }
    if out.is_empty() {
        return Err("No lines, circles or arcs were found in that drawing".into());
    }
    Ok(out)
}
