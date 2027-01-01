//! Further editing tools: accepted checks, assembly variants, sheets, rows and
//! circles of copies, design blocks, pin breakout, single-connection routing,
//! trace tidying, matching settings and DXF.

use crate::app::App;
use crate::board::{self, layer_bit, Copper, Kind};
use crate::edit::{self, Project, View};
use crate::geom::*;
use crate::model::*;
use crate::xml::Node;
use crate::{autodesk, blocks, cam, dxf, fb, models3d, nets, rats, route, scene, step, three, tools, xml};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn text<'a>(a: &'a Value, k: &str) -> &'a str {
    a[k].as_str().unwrap_or("")
}
fn number(a: &Value, k: &str) -> f64 {
    a[k].as_f64().unwrap_or(0.0)
}
fn id_list(a: &Value) -> Vec<u64> {
    a["ids"].as_array().map(|x| x.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

pub fn call(app: &mut App, cmd: &str, a: &Value, v: View, sheet: usize) -> Result<Value, String> {
    let done = || Ok(Value::Null);
    match cmd {
        "approve" => {
            let on = a["on"].as_bool().unwrap_or(true);
            let many = a["hashes"].as_array().into_iter().flatten().filter_map(Value::as_str);
            for hash in many.chain(a["hash"].as_str()) {
                approve(&mut app.project, v, hash, on)?;
            }
            done()
        }
        "description" => {
            let d = app.project.doc(v)?.body().child("description").map(|d| d.text.clone()).unwrap_or_default();
            Ok(json!(d))
        }
        "set_description" => {
            let value = text(a, "text").to_string();
            app.project.change(|p| {
                p.doc_mut(v)?.body_mut().ensure("description").text = value;
                Ok(())
            })?;
            done()
        }
        "sheet_names" => Ok(json!(app
            .project
            .doc(View::Sch)?
            .body()
            .list("sheets")
            .iter()
            .map(|s| s.child("description").map(|d| d.text.clone()).unwrap_or_default())
            .collect::<Vec<_>>())),
        "sheet_rename" => {
            let name = text(a, "name").trim().to_string();
            app.project.change(|p| {
                let sh = sheet_at(p.doc_mut(View::Sch)?.body_mut(), sheet)?;
                sh.ensure("description").text = name;
                Ok(())
            })?;
            done()
        }
        "sheet_move" => {
            let to = a["to"].as_u64().unwrap_or(0) as usize;
            app.project.change(|p| {
                let sheets = p.doc_mut(View::Sch)?.body_mut().child_mut("sheets").ok_or("No sheets")?;
                if sheet >= sheets.children.len() || to >= sheets.children.len() {
                    return Err("There is no sheet there".into());
                }
                let s = sheets.children.remove(sheet);
                sheets.children.insert(to, s);
                Ok(())
            })?;
            done()
        }
        "array" => Ok(json!(array(&mut app.project, v, sheet, a)?)),
        "fb_check" => Ok(fb::report(&app.project)),
        "fb_fix" => {
            fb::fix(&mut app.project, text(a, "key"), text(a, "way"))?;
            done()
        }
        "fb_fix_all" => Ok(json!(fb::fix_all(&mut app.project, text(a, "way"))?)),
        "blocks" => {
            let mut names: Vec<String> = std::fs::read_dir(blocks(app))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".block").map(str::to_string))
                .collect();
            names.sort();
            Ok(json!(names))
        }
        "block_save" => {
            let block = blocks::gather(&app.project, v, sheet, &id_list(a))?;
            let path = block_path(app, text(a, "name"))?;
            std::fs::create_dir_all(blocks(app)).map_err(|e| e.to_string())?;
            std::fs::write(path, block.to_node().to_document()).map_err(|e| format!("Could not save the block: {e}"))?;
            Ok(json!({"sch": block.sch.is_some(), "brd": block.brd.is_some()}))
        }
        // What to show under the pointer before the block is put down.
        "block_load" => {
            let block = read_block(app, text(a, "name"))?;
            let prims = blocks::preview(&block, v)?;
            Ok(json!({"sch": block.sch.is_some(), "brd": block.brd.is_some(), "prims": prims}))
        }
        "block_place" => {
            let block = read_block(app, text(a, "name"))?;
            let at = (number(a, "x"), number(a, "y"));
            Ok(json!(blocks::place(&mut app.project, v, sheet, &block, at)?))
        }
        "block_delete" => {
            std::fs::remove_file(block_path(app, text(a, "name"))?).map_err(|e| e.to_string())?;
            done()
        }
        "breakout" => Ok(json!(breakout(&mut app.project, sheet, &id_list(a), text(a, "style"))?)),
        "pins_to_bus" => Ok(json!(pins_to_bus(&mut app.project, sheet, &id_list(a))?)),
        "route_one" => {
            let opt = route::Options {
                width: number(a, "width").max(0.1),
                drill: number(a, "drill").max(0.2),
                grid: number(a, "grid").max(0.1),
                only: Some((number(a, "x"), number(a, "y"))),
            };
            app.project.change(|p| {
                let body = p.doc_mut(View::Brd)?.body_mut();
                rats::ratsnest(body);
                match route::autoroute(body, opt) {
                    (0, 0) => Err("Nothing left to connect there".into()),
                    (0, _) => Err("No clear way was found; try a finer grid or a thinner track".into()),
                    _ => Ok(()),
                }
            })?;
            done()
        }
        "smooth" => Ok(json!(smooth(&mut app.project, &id_list(a))?)),
        "match" => Ok(json!(match_settings(&mut app.project, v, sheet, a["from"].as_u64().unwrap_or(0), &id_list(a))?)),
        "polygonize" => {
            polygonize(&mut app.project, v, sheet, &id_list(a), text(a, "signal"))?;
            done()
        }
        "board_3d" => {
            let store = app.models();
            Ok(three::model(app.project.doc(View::Brd)?, &store))
        }
        "model_step" => {
            let key = text(a, "key");
            if !key.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
                return Err("That is not a model".into());
            }
            let file = app.models().file(key);
            Ok(json!(std::fs::read_to_string(file).map_err(|e| format!("Could not read the model: {e}"))?))
        }
        "model_add" | "model_remove" | "model_reset" | "model_adjust" => {
            let cache = app.models().own;
            let brd = app.project.doc(View::Brd)?.body();
            let part = brd.named("elements", text(a, "part")).ok_or("There is no such part on the board")?;
            let footprint = models3d::footprint(part);
            let three = |k: &str| -> [f64; 3] { std::array::from_fn(|i| a[k][i].as_f64().unwrap_or(0.0)) };
            match cmd {
                "model_add" => models3d::add(&cache, &footprint, Path::new(text(a, "path")))?,
                "model_remove" => models3d::remove(&cache, &footprint)?,
                "model_reset" => models3d::reset(&cache, &footprint)?,
                _ => models3d::adjust(&cache, &footprint, three("offset"), three("rotate"))?,
            }
            done()
        }
        "models_status" => {
            let cache = app.data.join("models3d");
            let list = autodesk::wanted(app.project.doc(View::Brd)?.body());
            let have: Vec<_> = list.iter().filter(|p| p.0.file(&cache).exists()).collect();
            Ok(json!({
                "packages": list.len(),
                "parts": list.iter().map(|p| p.1).sum::<usize>(),
                "have": have.len(),
                "have_parts": have.iter().map(|p| p.1).sum::<usize>(),
            }))
        }
        "step_export" => {
            let store = app.models();
            let doc = app.project.doc(View::Brd)?;
            let mut solids = three::solids(doc);
            if !solids.iter().any(|s| s.kind == "board") {
                return Err("The board outline is not closed, so there is no board shape to export".into());
            }
            // Parts with a model use it instead of a block.
            let standing = three::standing(doc, &store);
            let mut texts: std::collections::HashMap<&str, Option<String>> = Default::default();
            for m in &standing {
                if !texts.contains_key(m.key.as_str()) {
                    let model = std::fs::read_to_string(&m.file).map_err(|e| format!("Could not read a 3D model: {e}"))?;
                    // One that cannot be merged leaves its parts as blocks.
                    texts.insert(&m.key, Some(model).filter(|t| step::usable(t)));
                }
            }
            let models: Vec<step::Placed> = standing
                .iter()
                .filter_map(|m| Some(step::Placed { name: m.name.clone(), key: m.key.clone(), text: texts[m.key.as_str()].as_deref()?, at: m.at, z: m.z, x: m.x }))
                .collect();
            solids.retain(|s| s.kind == "board" || !models.iter().any(|m| m.name == s.name));
            let blocks = solids.iter().filter(|s| s.kind != "board").count();
            solids.extend(three::copper(doc));
            let holes = solids.iter().filter(|s| s.kind == "board").map(|s| s.rings.len() - 1).sum::<usize>();
            std::fs::write(text(a, "path"), step::write(&app.name(), &solids, &models, &three::paint(doc))).map_err(|e| format!("Could not write the file: {e}"))?;
            Ok(json!({"parts": blocks + models.len(), "models": models.len(), "holes": holes, "unmerged": standing.len() - models.len()}))
        }
        "to_lines" => Ok(json!(to_lines(&mut app.project, v, a["id"].as_u64().unwrap_or(0))?)),
        "variants" => Ok(variants(app.project.doc(View::Sch)?.body())),
        "variant_add" | "variant_delete" | "variant_current" => {
            variant_change(&mut app.project, cmd, text(a, "name").trim())?;
            done()
        }
        "dxf_export" => {
            let doc = app.project.doc(v)?;
            let sc = match v {
                View::Brd => scene::board_scene(doc, &[]),
                _ => scene::schematic(doc, sheet, &app.name()),
            };
            let hidden: HashSet<u64> = a["hidden"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            std::fs::write(text(a, "path"), dxf::write(&sc.prims, &doc.layers(), &hidden)).map_err(|e| format!("Could not write the file: {e}"))?;
            done()
        }
        "dxf_import" => {
            let body = std::fs::read_to_string(text(a, "path")).map_err(|e| format!("Could not read the file: {e}"))?;
            let layer = a["layer"].as_u64().unwrap_or(20) as u16;
            let shapes = dxf::read(&body, layer, number(a, "width"))?;
            let count = shapes.len();
            app.project.change(|p| {
                let body = p.doc_mut(v)?.body_mut();
                match v {
                    View::Sch => sheet_at(body, sheet)?.ensure("plain").children.extend(shapes),
                    _ => body.ensure("plain").children.extend(shapes),
                }
                Ok(())
            })?;
            Ok(json!(count))
        }
        "export_some" => {
            let brd = app.project.doc(View::Brd)?;
            let want: Vec<&str> = a["groups"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let files = cam::export_some(brd, Path::new(text(a, "folder")), &app.name(), &want)?;
            Ok(json!(files.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()))
        }
        // A CAM job lying beside the board, the one of its own name first.
        "cam_found" => Ok(json!(app.project.brd.as_ref().and_then(|d| d.path.as_deref()).and_then(crate::camjob::beside))),
        "cam_job" => {
            let name = app.name();
            let brd = app.project.doc(View::Brd)?;
            let made = crate::camjob::run(brd, Path::new(text(a, "job")), &name)?;
            cam::zip_files(Path::new(text(a, "path")), &made.files)?;
            Ok(json!({"count": made.files.len(), "left_out": made.left_out}))
        }
        "export_zip" => {
            let brd = app.project.doc(View::Brd)?;
            let want: Vec<&str> = a["groups"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            Ok(json!(cam::export_zip(brd, Path::new(text(a, "path")), &want)?))
        }
        _ => Err(format!("Unknown request {cmd}")),
    }
}

fn sheet_at(sch: &mut Node, i: usize) -> Result<&mut Node, String> {
    sch.child_mut("sheets").and_then(|s| s.children.get_mut(i)).ok_or_else(|| "No such sheet".into())
}

// ---------- accepted check findings ----------

fn approve(p: &mut Project, v: View, hash: &str, on: bool) -> Result<(), String> {
    // Kept in the drawing it belongs to; not an edit of the design itself.
    let doc = p.doc_mut(v)?;
    let list = doc.body_mut().ensure("errors");
    list.children.retain(|c| c.s("hash") != hash);
    if on {
        list.children.push(Node::new("approved").with("hash", hash));
    }
    p.dirty = true;
    Ok(())
}

// ---------- rows and circles of copies ----------

fn position(body: &Node, id: u64) -> Option<Pt> {
    let n = body.find(id)?;
    if n.get("x").is_some() {
        Some((n.f("x"), n.f("y")))
    } else if n.get("x1").is_some() {
        Some((n.f("x1"), n.f("y1")))
    } else {
        n.children.iter().find(|c| c.tag == "vertex").map(|c| (c.f("x"), c.f("y")))
    }
}

/// Copies of the selection in a grid, or round a centre.
fn array(p: &mut Project, v: View, sheet: usize, a: &Value) -> Result<Vec<u64>, String> {
    let ids = id_list(a);
    let first = *ids.first().ok_or("Select what to copy first")?;
    let start = position(p.doc(v)?.body(), first).ok_or("That can't be copied in a pattern")?;
    let mut offsets = vec![];
    if text(a, "mode") == "circle" {
        let count = (number(a, "count") as usize).clamp(2, 360);
        let centre = (number(a, "cx"), number(a, "cy"));
        let step = if number(a, "step") == 0.0 { 360.0 / count as f64 } else { number(a, "step") };
        for i in 1..count {
            let at = add(centre, rotate(sub(start, centre), step * i as f64));
            offsets.push(sub(at, start));
        }
    } else {
        let (columns, rows) = ((number(a, "columns") as usize).clamp(1, 100), (number(a, "rows") as usize).clamp(1, 100));
        if columns * rows > 1000 {
            return Err("That is more than 1000 copies".into());
        }
        for j in 0..rows {
            for i in 0..columns {
                if i + j > 0 {
                    offsets.push((number(a, "dx") * i as f64, number(a, "dy") * j as f64));
                }
            }
        }
    }
    let run = |p: &mut Project| {
        let mut made = vec![];
        for (dx, dy) in offsets {
            made.extend(edit::duplicate(p, v, sheet, &ids, dx, dy)?);
        }
        Ok(made)
    };
    if v == View::Lib {
        let run = run;
        run(p)
    } else {
        tools::as_one(p, run)
    }
}

// ---------- design blocks ----------

fn blocks(app: &App) -> PathBuf {
    app.data.join("blocks")
}

fn block_path(app: &App, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) {
        return Err("Give the block a plain name".into());
    }
    Ok(blocks(app).join(format!("{name}.block")))
}

fn read_block(app: &App, name: &str) -> Result<blocks::Block, String> {
    let body = std::fs::read_to_string(block_path(app, name)?).map_err(|e| format!("Could not read the block: {e}"))?;
    Ok(blocks::Block::from_node(&xml::Node::parse(&body)?))
}

// ---------- pins to nets and busses ----------

/// Unconnected pins of the chosen parts: (part, gate, pin name, point, the
/// direction leading away from the symbol).
fn loose_pins(sch: &Node, sheet: usize, ids: &[u64]) -> Vec<(String, String, String, Pt, Pt)> {
    let Some(sh) = sch.list("sheets").get(sheet) else { return vec![] };
    let taken: HashSet<(&str, &str, &str)> = sh
        .list("nets")
        .iter()
        .flat_map(|n| &n.children)
        .flat_map(|s| &s.children)
        .filter(|c| c.tag == "pinref")
        .map(|c| (c.s("part"), c.s("gate"), c.s("pin")))
        .collect();
    let mut out = vec![];
    for pin in sheet_pins(sch, sh) {
        if !ids.contains(&pin.instance) || taken.contains(&(pin.part.as_str(), pin.gate.as_str(), pin.pin.s("name"))) {
            continue;
        }
        let Some(i) = sh.list("instances").iter().find(|i| i.id == pin.instance) else { continue };
        let own = place_of(i).then(pin.pin.f("x"), pin.pin.f("y"), Rot::parse(pin.pin.s("rot")));
        let away = sub(own.pt((-1.0, 0.0)), own.pt((0.0, 0.0)));
        let away = (away.0.round(), away.1.round());
        out.push((pin.part.clone(), pin.gate.clone(), pin.pin.s("name").to_string(), pin.at, away));
    }
    out
}

/// A short net from a pin, with its name written at the far end.
pub(crate) fn stub(name: &str, part: &str, gate: &str, pin: &str, from: Pt, to: Pt, away: Pt) -> Node {
    let mut seg = Node::new("segment");
    seg.children.push(Node::new("pinref").with("part", part).with("gate", gate).with("pin", pin));
    seg.children.push(wire(from, to, NET_WIDTH, 91));
    let rot = match (away.0 as i64, away.1 as i64) {
        (-1, _) => "R180",
        (0, 1) => "R90",
        (0, -1) => "R270",
        _ => "R0",
    };
    let mut label = Node::new("label").withf("x", to.0).withf("y", to.1).with("size", "1.778").with("layer", "95");
    if rot != "R0" {
        label.set("rot", rot);
    }
    seg.children.push(label);
    let mut net = Node::new("net").with("name", name).with("class", "0");
    net.children.push(seg);
    net
}

fn add_stubs(sch: &mut Node, sheet: usize, stubs: Vec<Node>) -> Result<(), String> {
    let ns = sheet_at(sch, sheet)?.ensure("nets");
    ns.children.extend(stubs);
    nets::merge_named(&mut ns.children);
    nets::rebuild(sch, sheet);
    Ok(())
}

/// Draws a named stub out of every unconnected pin.
fn breakout(p: &mut Project, sheet: usize, ids: &[u64], style: &str) -> Result<usize, String> {
    let pins = loose_pins(p.doc(View::Sch)?.body(), sheet, ids);
    if pins.is_empty() {
        return Err("Select a part that still has unconnected pins".into());
    }
    let count = pins.len();
    p.change(|p| {
        let sch = p.doc_mut(View::Sch)?.body_mut();
        let numbered = |sch: &Node| {
            sch.list("sheets")
                .iter()
                .flat_map(|s| s.list("nets"))
                .filter_map(|n| n.s("name").strip_prefix("N$")?.parse::<usize>().ok())
                .max()
                .unwrap_or(0)
        };
        let mut next = numbered(sch);
        let stubs = pins
            .iter()
            .map(|(part, gate, pin, at, away)| {
                let name = match style {
                    "unique" => format!("{part}_{gate}_{}", pin_label(pin)),
                    "auto" => {
                        next += 1;
                        format!("N${next}")
                    }
                    _ => pin_label(pin).to_string(),
                };
                stub(&name, part, gate, pin, *at, (at.0 + away.0 * 5.08, at.1 + away.1 * 5.08), *away)
            })
            .collect();
        add_stubs(sch, sheet, stubs)
    })?;
    Ok(count)
}

/// The signals a bus carries: "SPI:MOSI,MISO,D[0..3]".
pub fn bus_members(name: &str) -> Vec<String> {
    let list = name.split_once(':').map_or(name, |x| x.1);
    let mut out = vec![];
    for item in list.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        let range = item.split_once('[').and_then(|(base, rest)| {
            let (inner, tail) = rest.split_once(']')?;
            let (from, to) = inner.split_once("..")?;
            Some((base, from.trim().parse::<i32>().ok()?, to.trim().parse::<i32>().ok()?, tail))
        });
        match range {
            Some((base, from, to, tail)) if (from - to).abs() <= 512 => {
                let step = if to >= from { 1 } else { -1 };
                let mut i = from;
                loop {
                    out.push(format!("{base}{i}{tail}"));
                    if i == to {
                        break;
                    }
                    i += step;
                }
            }
            _ => out.push(item.to_string()),
        }
    }
    out
}

/// Runs a net from each unconnected pin to the bus ahead of it that carries a
/// signal of the pin's name.
fn pins_to_bus(p: &mut Project, sheet: usize, ids: &[u64]) -> Result<usize, String> {
    let sch = p.doc(View::Sch)?.body();
    let sh = sch.list("sheets").get(sheet).ok_or("No such sheet")?;
    let mut joins = vec![];
    for (part, gate, pin, at, away) in loose_pins(sch, sheet, ids) {
        let label = pin_label(&pin).to_string();
        let mut best: Option<(f64, Pt)> = None;
        for bus in sh.list("busses") {
            if !bus_members(bus.s("name")).iter().any(|m| *m == label) {
                continue;
            }
            for w in bus.children.iter().flat_map(|s| &s.children).filter(|c| c.tag == "wire") {
                let (a, b) = ends(w);
                // Only a bus lying straight across the pin's line of sight.
                let hit = if away.0 != 0.0 && (a.0 - b.0).abs() < 1e-6 && at.1 >= a.1.min(b.1) - 1e-6 && at.1 <= a.1.max(b.1) + 1e-6 {
                    Some((a.0, at.1))
                } else if away.1 != 0.0 && (a.1 - b.1).abs() < 1e-6 && at.0 >= a.0.min(b.0) - 1e-6 && at.0 <= a.0.max(b.0) + 1e-6 {
                    Some((at.0, a.1))
                } else {
                    None
                };
                let Some(hit) = hit else { continue };
                let ahead = (hit.0 - at.0) * away.0 + (hit.1 - at.1) * away.1;
                if ahead > 0.0 && best.is_none_or(|x| ahead < x.0) {
                    best = Some((ahead, hit));
                }
            }
        }
        if let Some((_, to)) = best {
            joins.push((label, part, gate, pin, at, to, away));
        }
    }
    if joins.is_empty() {
        return Err("No bus ahead of an unconnected pin carries a signal with its name".into());
    }
    let count = joins.len();
    p.change(|p| {
        let stubs = joins.iter().map(|(name, part, gate, pin, at, to, away)| stub(name, part, gate, pin, *at, *to, *away)).collect();
        add_stubs(p.doc_mut(View::Sch)?.body_mut(), sheet, stubs)
    })?;
    Ok(count)
}

// ---------- tidying traces ----------

/// How far copper of this signal must stay from another piece of copper.
pub fn needed(rules: &Rules, brd: &Node, signal: &str, other: &Copper) -> f64 {
    let base = match other.kind {
        Kind::Pad => rules.len("mdWirePad"),
        Kind::Via => rules.len("mdWireVia"),
        _ => rules.len("mdWireWire"),
    };
    base.max(board::class_clearance(brd, Some(signal), other.signal.as_deref()))
}

/// Straightens the traces the chosen wires belong to: between pads, vias and
/// junctions, detours are replaced by a direct run with one 45° bend wherever
/// that keeps every clearance.
fn smooth(p: &mut Project, ids: &[u64]) -> Result<usize, String> {
    let body = p.doc(View::Brd)?.body();
    let rules = Rules::of(Some(body));
    let signals: Vec<String> = body
        .list("signals")
        .iter()
        .filter(|s| s.children.iter().any(|c| ids.contains(&c.id)))
        .map(|s| s.s("name").to_string())
        .collect();
    if signals.is_empty() {
        return Err("Select a trace to tidy".into());
    }
    let mut work = body.clone();
    let mut saved = 0;
    for name in &signals {
        let copper = board::copper(&work, &rules);
        let holes = board::holes(&work);
        let edges: Vec<Shape> = board::drawings(&work).into_iter().filter(|d| d.layer == 20).map(|d| d.shape).collect();
        let Some(s) = work.named("signals", name) else { continue };
        let wires: Vec<Node> = s.children.iter().filter(|c| c.tag == "wire" && (1..=16).contains(&c.i("layer")) && c.f("curve") == 0.0).cloned().collect();
        // Where a chain has to stay put.
        let pinned: Vec<Pt> = copper.iter().filter(|c| c.signal.as_deref() == Some(name) && c.kind != Kind::Wire).flat_map(|c| c.anchors.clone()).collect();
        let at_end = |w: &Node, q: Pt| {
            let (a, b) = ends(w);
            same(a, q) || same(b, q)
        };
        let joint = |q: Pt, layer: i64, width: f64| {
            let here: Vec<&Node> = wires.iter().filter(|w| at_end(w, q)).collect();
            here.len() == 2 && here.iter().all(|w| w.i("layer") == layer && (w.f("width") - width).abs() < 1e-6) && !pinned.iter().any(|a| same(*a, q))
        };
        let mut used: HashSet<u64> = HashSet::new();
        let mut fresh: Vec<Node> = vec![];
        for start in &wires {
            if used.contains(&start.id) {
                continue;
            }
            let (layer, width) = (start.i("layer"), start.f("width"));
            used.insert(start.id);
            let (a, b) = ends(start);
            let mut chain = vec![a, b];
            let mut members = vec![start.id];
            for forward in [true, false] {
                loop {
                    let tip = if forward { chain[chain.len() - 1] } else { chain[0] };
                    if !joint(tip, layer, width) {
                        break;
                    }
                    let Some(next) = wires.iter().find(|w| !used.contains(&w.id) && at_end(w, tip)) else { break };
                    used.insert(next.id);
                    members.push(next.id);
                    let (a, b) = ends(next);
                    let far = if same(a, tip) { b } else { a };
                    if forward {
                        chain.push(far);
                    } else {
                        chain.insert(0, far);
                    }
                }
            }
            let clear = |a: Pt, b: Pt| {
                let t = Shape::capsule(a, b, width);
                let bit = layer_bit(layer as u16);
                copper
                    .iter()
                    .filter(|c| c.layers & bit != 0 && c.signal.as_deref() != Some(name))
                    .all(|c| t.gap(&c.shape) >= needed(&rules, &work, name, c) - 1e-4)
                    && holes.iter().all(|(at, d)| t.gap(&Shape::disc(*at, *d)) >= rules.len("mdDrill") - 1e-4)
                    && edges.iter().all(|e| t.gap(e) >= rules.len("mdCopperDimension") - 1e-4)
            };
            let length = |pts: &[Pt]| pts.windows(2).map(|s| dist(s[0], s[1])).sum::<f64>();
            let mut out = vec![chain[0]];
            let mut i = 0;
            while i + 1 < chain.len() {
                let mut step = (i + 1, vec![]);
                'far: for j in (i + 2..chain.len()).rev() {
                    let (from, to) = (chain[i], chain[j]);
                    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                    let slant = dx.abs().min(dy.abs());
                    // Slanted first or straight first.
                    for bend in [(from.0 + slant * dx.signum(), from.1 + slant * dy.signum()), (to.0 - slant * dx.signum(), to.1 - slant * dy.signum())] {
                        let mut path = vec![from, bend, to];
                        path.dedup_by(|a, b| same(*a, *b));
                        if length(&path) <= length(&chain[i..=j]) + 1e-6 && path.len() - 1 < j - i && path.windows(2).all(|s| clear(s[0], s[1])) {
                            step = (j, path[1..].to_vec());
                            break 'far;
                        }
                    }
                }
                if step.1.is_empty() {
                    step.1 = vec![chain[step.0]];
                }
                out.extend(step.1);
                i = step.0;
            }
            if out.len() < chain.len() {
                saved += chain.len() - out.len();
                fresh.extend(out.windows(2).map(|s| wire(s[0], s[1], width, layer as u16)));
            } else {
                // Unchanged: keep the wires as they are.
                for id in &members {
                    used.insert(*id);
                }
                continue;
            }
            if let Some(s) = work.child_mut("signals").and_then(|ss| ss.children.iter_mut().find(|s| s.s("name") == name)) {
                s.children.retain(|c| !members.contains(&c.id));
                s.children.append(&mut fresh);
            }
        }
    }
    if saved == 0 {
        return Err("These traces are already as direct as they can be".into());
    }
    p.change(|p| {
        *p.doc_mut(View::Brd)?.body_mut() = work;
        Ok(())
    })?;
    Ok(saved)
}

// ---------- matching settings ----------

/// Gives the chosen objects the look of another one: line width, layer,
/// lettering and hole sizes, wherever both have them.
fn match_settings(p: &mut Project, v: View, sheet: usize, from: u64, ids: &[u64]) -> Result<usize, String> {
    let source = p.doc(v)?.body().find(from).ok_or("Pick the object to copy settings from")?.clone();
    let keys = ["width", "layer", "size", "ratio", "font", "drill", "diameter", "shape", "isolate", "rank", "pour", "thermals", "orphans", "spacing"];
    let mut count = 0;
    let mut run = |p: &mut Project| {
        for &id in ids.iter().filter(|&&i| i != from) {
            let Some(target) = p.doc(v)?.body().find(id).cloned() else { continue };
            for k in keys {
                let Some(value) = source.get(k) else { continue };
                // Copper keeps its layer unless the source is the same kind of thing.
                if target.get(k).is_none() && !matches!(k, "ratio" | "font" | "diameter" | "shape") || k == "layer" && target.tag != source.tag {
                    continue;
                }
                if target.get(k) != Some(value) {
                    edit::set_property(p, v, sheet, id, k, value)?;
                    count += 1;
                }
            }
        }
        Ok(())
    };
    if v == View::Lib {
        run(p)?;
    } else {
        tools::as_one(p, run)?;
    }
    Ok(count)
}

// ---------- lines into areas ----------

/// Turns lines that close up into a polygon on their layer.
fn polygonize(p: &mut Project, v: View, sheet: usize, ids: &[u64], signal: &str) -> Result<(), String> {
    let body = p.doc(v)?.body();
    let wires: Vec<Node> = ids.iter().filter_map(|&i| body.find(i)).filter(|n| n.tag == "wire").cloned().collect();
    let layer = wires.first().ok_or("Select the lines that close up")?.i("layer") as u16;
    let lines: Vec<Vec<Pt>> = wires
        .iter()
        .map(|w| {
            let (a, b) = ends(w);
            arc_points(a, b, w.f("curve"))
        })
        .collect();
    let face = cam::faces(&lines).into_iter().next().ok_or("Those lines don't close up into an area")?;
    let width = wires[0].f("width").max(0.1524);
    let mut poly = Node::new("polygon").withf("width", width).with("layer", layer);
    for pt in &face[..face.len() - 1] {
        poly.children.push(Node::new("vertex").withf("x", pt.0).withf("y", pt.1));
    }
    let copper = v == View::Brd && layer_bit(layer) != 0;
    if copper && signal.trim().is_empty() {
        return Err("A copper area needs a signal name".into());
    }
    let signal = signal.trim().to_string();
    let gone: Vec<u64> = wires.iter().map(|w| w.id).collect();
    p.change(|p| {
        let body = p.doc_mut(v)?.body_mut();
        for id in &gone {
            remove_anywhere(body, *id);
        }
        if copper {
            let signals = body.ensure("signals");
            match signals.children.iter_mut().find(|s| s.s("name") == signal) {
                Some(s) => s.children.push(poly),
                None => {
                    let mut s = Node::new("signal").with("name", &signal);
                    s.children.push(poly);
                    signals.children.push(s);
                }
            }
        } else if v == View::Sch {
            sheet_at(body, sheet)?.ensure("plain").children.push(poly);
        } else {
            body.ensure("plain").children.push(poly);
        }
        Ok(())
    })
}

/// Turns a polygon back into the lines round it, beside the other drawings.
fn to_lines(p: &mut Project, v: View, id: u64) -> Result<usize, String> {
    let body = p.doc(v)?.body();
    let poly = body.find(id).filter(|n| n.tag == "polygon").ok_or("Pick an area first")?.clone();
    let corners: Vec<&Node> = poly.children.iter().filter(|c| c.tag == "vertex").collect();
    let layer = poly.i("layer") as u16;
    let lines: Vec<Node> = (0..corners.len())
        .map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            let mut w = wire((a.f("x"), a.f("y")), (b.f("x"), b.f("y")), poly.f("width"), layer);
            if a.f("curve") != 0.0 {
                w.set("curve", a.s("curve"));
            }
            w
        })
        .collect();
    let count = lines.len();
    // Lines from a signal polygon stay with that signal.
    let signal = body.list("signals").iter().find(|s| s.children.iter().any(|c| c.id == id)).map(|s| s.s("name").to_string());
    let parent = body.parent_of(id).map(|n| n.id).ok_or("That object is gone")?;
    p.change(|p| {
        let body = p.doc_mut(v)?.body_mut();
        let parent = match &signal {
            Some(name) => body.child_mut("signals").and_then(|s| s.children.iter_mut().find(|s| s.s("name") == name)),
            None => body.find_mut(parent),
        }
        .ok_or("That object is gone")?;
        parent.children.retain(|c| c.id != id);
        parent.children.extend(lines);
        Ok(())
    })?;
    Ok(count)
}

fn remove_anywhere(n: &mut Node, id: u64) -> bool {
    n.remove(id) || n.children.iter_mut().any(|c| remove_anywhere(c, id))
}

// ---------- assembly variants ----------

fn variants(sch: &Node) -> Value {
    let list = sch.list("variantdefs");
    json!({
        "names": list.iter().map(|v| v.s("name")).collect::<Vec<_>>(),
        "current": list.iter().find(|v| v.s("current") == "yes").map(|v| v.s("name")).unwrap_or(""),
    })
}

/// Marks each part on the board fitted or not, as the chosen variant says.
pub fn apply_variant(sch: &Node, brd: &mut Node) {
    let current = sch.list("variantdefs").iter().find(|v| v.s("current") == "yes").map(|v| v.s("name").to_string()).unwrap_or_default();
    let left_out: HashSet<&str> = sch
        .list("parts")
        .iter()
        .filter(|p| p.children.iter().any(|c| c.tag == "variant" && c.s("name") == current && c.s("populate") == "no"))
        .map(|p| p.s("name"))
        .collect();
    if let Some(es) = brd.child_mut("elements") {
        for e in &mut es.children {
            if left_out.contains(e.s("name")) {
                e.set("populate", "no");
            } else if e.get("populate").is_some() {
                e.attrs.retain(|a| a.0 != "populate");
            }
        }
    }
}

fn variant_change(p: &mut Project, cmd: &str, name: &str) -> Result<(), String> {
    p.change(|p| {
        let sch = p.doc_mut(View::Sch)?.body_mut();
        let defs = sch.ensure("variantdefs");
        match cmd {
            "variant_add" => {
                if name.is_empty() || defs.children.iter().any(|v| v.s("name") == name) {
                    return Err("Give the variant a new name".into());
                }
                defs.children.push(Node::new("variantdef").with("name", name));
            }
            "variant_delete" => {
                defs.children.retain(|v| v.s("name") != name);
                if let Some(parts) = sch.child_mut("parts") {
                    for part in &mut parts.children {
                        part.children.retain(|c| !(c.tag == "variant" && c.s("name") == name));
                    }
                }
            }
            _ => {
                for v in &mut defs.children {
                    if v.s("name") == name {
                        v.set("current", "yes");
                    } else {
                        v.attrs.retain(|a| a.0 != "current");
                    }
                }
            }
        }
        if let (Some(sch), Some(brd)) = (&p.sch, &mut p.brd) {
            apply_variant(sch.body(), brd.body_mut());
        }
        Ok(())
    })
}

/// Sets whether one part is fitted in the current variant.
pub fn set_fitted(p: &mut Project, part: &str, fitted: bool) -> Result<(), String> {
    p.change(|p| {
        let sch = p.doc_mut(View::Sch)?.body_mut();
        let current = sch
            .list("variantdefs")
            .iter()
            .find(|v| v.s("current") == "yes")
            .map(|v| v.s("name").to_string())
            .ok_or("Choose a current variant first")?;
        let node = sch.child_mut("parts").and_then(|x| x.children.iter_mut().find(|x| x.s("name") == part)).ok_or("No such part")?;
        node.children.retain(|c| !(c.tag == "variant" && c.s("name") == current));
        if !fitted {
            node.children.push(Node::new("variant").with("name", &current).with("populate", "no"));
        }
        if let (Some(sch), Some(brd)) = (&p.sch, &mut p.brd) {
            apply_variant(sch.body(), brd.body_mut());
        }
        Ok(())
    })
}
