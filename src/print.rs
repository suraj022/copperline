//! Printing to PDF, and the text lists: netlist, parts, pins and net script.

use crate::app::COLOURS;
use crate::board;
use crate::edit::Project;
use crate::geom::*;
use crate::model::*;
use crate::scene::{self, Prim, Scene};
use crate::tools::natural;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

pub struct Options {
    pub mono: bool,
    /// 0 fits the page; otherwise the real size times this.
    pub scale: f64,
    pub mirror: bool,
}

const PT: f64 = 72.0 / 25.4;
const PAGE: (f64, f64) = (297.0, 210.0);
const MARGIN: f64 = 8.0;

fn rgb(layer: u16, layers: &HashMap<u16, usize>, mono: bool) -> (f64, f64, f64) {
    if mono {
        return (0.0, 0.0, 0.0);
    }
    let hex = layers.get(&layer).and_then(|c| COLOURS.get(*c)).copied().unwrap_or("#000000");
    let v = u32::from_str_radix(&hex[1..], 16).unwrap_or(0);
    let c = ((v >> 16) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0);
    // Pale screen colours are darkened so they show on paper.
    let light = 0.3 * c.0 + 0.6 * c.1 + 0.1 * c.2;
    if light > 0.6 {
        (c.0 * 0.6, c.1 * 0.6, c.2 * 0.6)
    } else {
        c
    }
}

struct Sheet {
    out: String,
    scale: f64,
    offset: Pt,
    mirror: bool,
}

impl Sheet {
    fn pt(&self, x: f64, y: f64) -> (f64, f64) {
        let x = if self.mirror { -x } else { x };
        ((x * self.scale + self.offset.0) * PT, (y * self.scale + self.offset.1) * PT)
    }
    fn path(&mut self, flat: &[f64], closed: bool) {
        for (i, c) in flat.chunks_exact(2).enumerate() {
            let p = self.pt(c[0], c[1]);
            let _ = writeln!(self.out, "{:.2} {:.2} {}", p.0, p.1, if i == 0 { "m" } else { "l" });
        }
        if closed {
            self.out.push_str("h\n");
        }
    }
    fn width(&mut self, w: f64) {
        let _ = writeln!(self.out, "{:.3} w", (w * self.scale).max(0.1) * PT);
    }
    fn colour(&mut self, c: (f64, f64, f64)) {
        let _ = writeln!(self.out, "{:.3} {:.3} {:.3} RG {:.3} {:.3} {:.3} rg", c.0, c.1, c.2, c.0, c.1, c.2);
    }

    fn draw(&mut self, pr: &Prim, colour: (f64, f64, f64)) {
        self.colour(colour);
        match pr.k {
            "e" => {}
            "p" => {
                self.width(pr.w);
                self.path(&pr.p, true);
                self.out.push_str("B\n");
            }
            "h" => {
                // A hole is white paper showing through.
                self.colour((1.0, 1.0, 1.0));
                self.width(pr.w);
                let (x, y) = (pr.p[0], pr.p[1]);
                self.path(&[x, y, x + 1e-4, y], false);
                self.out.push_str("S\n");
            }
            "g" => {
                // Outer rings and holes wind opposite ways, so one fill does it.
                for ring in &pr.rings {
                    self.path(ring, true);
                }
                self.out.push_str("f\n");
            }
            _ => {
                self.width(pr.w);
                self.path(&pr.p, false);
                self.out.push_str("S\n");
            }
        }
    }
}

fn page(sc: &Scene, layers: &HashMap<u16, usize>, hidden: &[u64], opts: &Options) -> String {
    let shown: Vec<&Prim> = sc.prims.iter().filter(|p| !hidden.contains(&(p.l as u64)) && p.l != 19 && p.l != 93).collect();
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for pr in &shown {
        for c in pr.p.chunks_exact(2) {
            let x = if opts.mirror { -c[0] } else { c[0] };
            b = (b.0.min(x), b.1.min(c[1]), b.2.max(x), b.3.max(c[1]));
        }
    }
    if b.0 > b.2 {
        b = (0.0, 0.0, 1.0, 1.0);
    }
    let (w, h) = ((b.2 - b.0).max(1.0), (b.3 - b.1).max(1.0));
    let scale = if opts.scale > 0.0 { opts.scale } else { ((PAGE.0 - 2.0 * MARGIN) / w).min((PAGE.1 - 2.0 * MARGIN) / h) };
    let offset = ((PAGE.0 - w * scale) / 2.0 - b.0 * scale, (PAGE.1 - h * scale) / 2.0 - b.1 * scale);
    let mut sheet = Sheet { out: "1 J 1 j\n".into(), scale, offset, mirror: opts.mirror };
    for pr in shown {
        sheet.draw(pr, rgb(pr.l, layers, opts.mono));
    }
    sheet.out
}

/// One landscape A4 page per schematic sheet, or one for the board.
pub fn pdf(doc: &Doc, is_board: bool, name: &str, hidden: &[u64], opts: &Options) -> Result<Vec<u8>, String> {
    let layers: HashMap<u16, usize> = doc.layers().iter().map(|l| (l.i("number") as u16, l.i("color") as usize)).collect();
    let mut hidden = hidden.to_vec();
    hidden.extend(doc.layers().iter().filter(|l| l.s("visible") == "no").map(|l| l.i("number") as u64));
    let pages: Vec<String> = if is_board {
        // Printing calculates every polygon, as the original's output does.
        vec![page(&scene::board_scene(doc, &crate::pour::all(doc.body())), &layers, &hidden, opts)]
    } else {
        let count = doc.body().list("sheets").len();
        (0..count).map(|i| page(&scene::schematic(doc, i, name), &layers, &hidden, opts)).collect()
    };
    if pages.is_empty() {
        return Err("There is nothing to print".into());
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    let mut object = |out: &mut Vec<u8>, body: String| {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", offsets.len()).into_bytes());
    };
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    object(&mut out, "<< /Type /Catalog /Pages 2 0 R >>".into());
    object(&mut out, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()));
    for (i, content) in pages.iter().enumerate() {
        object(
            &mut out,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Contents {} 0 R >>", PAGE.0 * PT, PAGE.1 * PT, 4 + 2 * i),
        );
        object(&mut out, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len() + 1));
    }
    let xref = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for o in &offsets {
        let _ = writeln!(tail, "{o:010} 00000 n ");
    }
    let _ = write!(tail, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1);
    out.extend(tail.into_bytes());
    Ok(out)
}

struct Contact {
    part: String,
    pad: String,
    pin: String,
    net: String,
}

/// Every pin (from the schematic) or pad (from a board alone) with its net.
fn contacts(p: &Project) -> Vec<Contact> {
    let mut out = vec![];
    if let Some(sch) = &p.sch {
        let body = sch.body();
        let mut nets: HashMap<(String, String, String), String> = HashMap::new();
        for sh in body.list("sheets") {
            for n in sh.list("nets") {
                for r in n.children.iter().flat_map(|s| &s.children).filter(|c| c.tag == "pinref") {
                    nets.insert((r.s("part").into(), r.s("gate").into(), r.s("pin").into()), n.s("name").into());
                }
            }
        }
        for part in body.list("parts") {
            let Some(info) = PartInfo::of(body, part) else { continue };
            for gate in info.deviceset.list("gates") {
                let Some(sym) = info.symbol(gate.s("name")) else { continue };
                for pin in sym.children.iter().filter(|c| c.tag == "pin") {
                    let k = (part.s("name").to_string(), gate.s("name").to_string(), pin.s("name").to_string());
                    out.push(Contact {
                        part: k.0.clone(),
                        pad: info.pads(gate.s("name"), pin.s("name")).join(" "),
                        pin: pin.s("name").into(),
                        net: nets.get(&k).cloned().unwrap_or_default(),
                    });
                }
            }
        }
    } else if let Some(brd) = &p.brd {
        let body = brd.body();
        let mut nets: HashMap<(String, String), String> = HashMap::new();
        for s in body.list("signals") {
            for c in s.children.iter().filter(|c| c.tag == "contactref") {
                nets.insert((c.s("element").into(), c.s("pad").into()), s.s("name").into());
            }
        }
        for e in body.list("elements") {
            let Some(k) = board::package(body, e) else { continue };
            for c in k.children.iter().filter(|c| matches!(c.tag.as_str(), "pad" | "smd")) {
                out.push(Contact {
                    part: e.s("name").into(),
                    pad: c.s("name").into(),
                    pin: c.s("name").into(),
                    net: nets.get(&(e.s("name").into(), c.s("name").into())).cloned().unwrap_or_default(),
                });
            }
        }
    }
    out.sort_by_cached_key(|c| (natural(&c.part), natural(&c.pad), c.pin.clone()));
    out
}

fn by_net(contacts: &[Contact]) -> BTreeMap<(String, u64, String), Vec<&Contact>> {
    let mut out: BTreeMap<_, Vec<&Contact>> = BTreeMap::new();
    for c in contacts.iter().filter(|c| !c.net.is_empty()) {
        out.entry(natural(&c.net)).or_default().push(c);
    }
    out
}

/// kind: "netlist", "partlist", "pinlist" or "netscript".
pub fn list(p: &Project, kind: &str) -> Result<String, String> {
    if p.sch.is_none() && p.brd.is_none() {
        return Err("Nothing is open".into());
    }
    let all = contacts(p);
    let mut out = String::new();
    match kind {
        "netlist" => {
            let _ = writeln!(out, "{:<16} {:<12} {:<12} Pin", "Net", "Part", "Pad");
            for list in by_net(&all).values() {
                out.push('\n');
                for c in list {
                    let _ = writeln!(out, "{:<16} {:<12} {:<12} {}", c.net, c.part, c.pad, c.pin);
                }
            }
        }
        "pinlist" => {
            let _ = writeln!(out, "{:<12} {:<12} {:<14} Net", "Part", "Pad", "Pin");
            for c in &all {
                let net = if c.net.is_empty() { "*** not connected ***" } else { &c.net };
                let _ = writeln!(out, "{:<12} {:<12} {:<14} {net}", c.part, c.pad, c.pin);
            }
        }
        "netscript" => {
            for list in by_net(&all).values() {
                let _ = write!(out, "SIGNAL '{}'", list[0].net);
                for c in list.iter().filter(|c| !c.pad.is_empty()) {
                    for pad in c.pad.split_whitespace() {
                        let _ = write!(out, " '{}' '{pad}'", c.part);
                    }
                }
                out.push_str(";\n");
            }
        }
        "partlist" => {
            let mut rows: Vec<[String; 4]> = vec![];
            if let Some(sch) = &p.sch {
                let body = sch.body();
                for part in body.list("parts") {
                    let Some(info) = PartInfo::of(body, part) else { continue };
                    rows.push([part.s("name").into(), info.value(), info.package_name().into(), part.s("library").into()]);
                }
            } else if let Some(brd) = &p.brd {
                for e in brd.body().list("elements") {
                    rows.push([e.s("name").into(), e.s("value").into(), e.s("package").into(), e.s("library").into()]);
                }
            }
            rows.sort_by_cached_key(|r| natural(&r[0]));
            let _ = writeln!(out, "{:<10} {:<20} {:<20} Library", "Part", "Value", "Footprint");
            for r in rows {
                let _ = writeln!(out, "{:<10} {:<20} {:<20} {}", r[0], r[1], r[2], r[3]);
            }
        }
        _ => return Err("Unknown list".into()),
    }
    Ok(out)
}
