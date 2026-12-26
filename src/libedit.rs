//! The library editor: symbols and footprints are drawn like sheets; devices
//! tie them together.

use crate::edit::{transform, Project, Xf};
use crate::geom::*;
use crate::model::*;
use crate::xml::{num, Node};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Runs one undoable change to the library being edited.
pub fn change<T>(p: &mut Project, f: impl FnOnce(&mut Project) -> Result<T, String>) -> Result<T, String> {
    let snap = p.lib.clone();
    match f(p) {
        Ok(v) => {
            p.lib_undo.push(snap);
            if p.lib_undo.len() > 100 {
                p.lib_undo.remove(0);
            }
            p.lib_redo.clear();
            p.lib_dirty = true;
            Ok(v)
        }
        Err(e) => {
            p.lib = snap;
            Err(e)
        }
    }
}

pub fn body(p: &mut Project) -> Result<&mut Node, String> {
    Ok(p.lib.as_mut().ok_or("No library is open")?.body_mut())
}

/// The symbol or footprint currently open for drawing.
pub fn canvas(p: &mut Project) -> Result<&mut Node, String> {
    let (container, name) = p.target.clone();
    body(p)?
        .child_mut(&container)
        .and_then(|c| c.children.iter_mut().find(|c| c.s("name") == name))
        .ok_or_else(|| "Pick a symbol or footprint first".into())
}

fn middle(n: &Node, ids: &HashSet<u64>) -> Pt {
    let picked: Vec<&Node> = n.children.iter().filter(|c| ids.contains(&c.id)).collect();
    if let [one] = picked.as_slice() {
        if one.get("x").is_some() {
            return (one.f("x"), one.f("y"));
        }
    }
    (0.0, 0.0)
}

pub fn apply(p: &mut Project, ids: &[u64], kind: &str, dx: f64, dy: f64) -> Result<(), String> {
    let set: HashSet<u64> = ids.iter().copied().collect();
    change(p, |p| {
        let node = canvas(p)?;
        let c = middle(node, &set);
        let xf = match kind {
            "move" => Xf::Move(dx, dy),
            "rotate" => Xf::Rotate(c),
            "mirror" => Xf::Mirror(c),
            _ => return Err("Unknown change".into()),
        };
        for n in node.children.iter_mut().filter(|n| set.contains(&n.id)) {
            transform(n, &xf, false);
        }
        Ok(())
    })
}

pub fn delete(p: &mut Project, ids: &[u64]) -> Result<(), String> {
    change(p, |p| {
        canvas(p)?.children.retain(|c| !ids.contains(&c.id));
        Ok(())
    })
}

/// The next free pin or pad name: numbers count up, other names get a number.
fn free_name(node: &Node, tags: &[&str], like: &str) -> String {
    let taken: Vec<&str> = node.children.iter().filter(|c| tags.contains(&c.tag.as_str())).map(|c| c.s("name")).collect();
    let stem = like.trim_end_matches(|c: char| c.is_ascii_digit());
    next_name(stem, taken.into_iter())
}

pub fn duplicate(p: &mut Project, ids: &[u64], dx: f64, dy: f64) -> Result<Vec<u64>, String> {
    change(p, |p| {
        let node = canvas(p)?;
        let mut made = vec![];
        for id in ids {
            let Some(mut c) = node.children.iter().find(|c| c.id == *id).cloned() else { continue };
            c.renew_ids();
            match c.tag.as_str() {
                "pin" => {
                    let name = free_name(node, &["pin"], c.s("name"));
                    c.set("name", name);
                }
                "pad" | "smd" => {
                    let name = free_name(node, &["pad", "smd"], c.s("name"));
                    c.set("name", name);
                }
                _ => {}
            }
            transform(&mut c, &Xf::Move(dx, dy), false);
            made.push(c.id);
            node.children.push(c);
        }
        Ok(made)
    })
}

/// The chosen objects of the open drawing, for the clipboard.
pub fn copy(p: &mut Project, ids: &[u64]) -> Result<Vec<Node>, String> {
    let nodes: Vec<Node> = canvas(p)?.children.iter().filter(|c| ids.contains(&c.id)).cloned().collect();
    if nodes.is_empty() {
        return Err("Select something to copy first".into());
    }
    Ok(nodes)
}

pub fn paste(p: &mut Project, nodes: &[Node], dx: f64, dy: f64) -> Result<Vec<u64>, String> {
    if nodes.is_empty() {
        return Err("Nothing has been copied yet".into());
    }
    change(p, |p| {
        let package = p.target.0 == "packages";
        let node = canvas(p)?;
        let mut made = vec![];
        for c in nodes {
            if (c.tag == "pin" && package) || (matches!(c.tag.as_str(), "pad" | "smd" | "hole") && !package) {
                return Err("Pins go in symbols and pads go in footprints".into());
            }
            let mut c = c.clone();
            c.renew_ids();
            if matches!(c.tag.as_str(), "pin" | "pad" | "smd") {
                let group: &[&str] = if c.tag == "pin" { &["pin"] } else { &["pad", "smd"] };
                if node.children.iter().any(|x| group.contains(&x.tag.as_str()) && x.s("name") == c.s("name")) {
                    let name = free_name(node, group, c.s("name"));
                    c.set("name", name);
                }
            }
            transform(&mut c, &Xf::Move(dx, dy), false);
            made.push(c.id);
            node.children.push(c);
        }
        Ok(made)
    })
}

pub fn wires(p: &mut Project, pts: &[Pt], width: f64, layer: u16) -> Result<(), String> {
    change(p, |p| {
        let node = canvas(p)?;
        for s in pts.windows(2) {
            if !same(s[0], s[1]) {
                node.children.push(wire(s[0], s[1], width, layer));
            }
        }
        Ok(())
    })
}

/// Adds a pin, pad or drawing object to the open symbol or footprint.
pub fn place(p: &mut Project, what: &str, pts: &[Pt], text: &str, layer: u16, width: f64, extra: &Value) -> Result<u64, String> {
    let at = *pts.first().ok_or("No position")?;
    change(p, |p| {
        let is_package = p.target.0 == "packages";
        let node = canvas(p)?;
        let opt = |k: &str| extra[k].as_str().unwrap_or("").to_string();
        let n = |k: &str, d: f64| extra[k].as_f64().filter(|v| *v > 0.0).unwrap_or(d);
        let new = match what {
            "pin" => {
                let name = if text.is_empty() {
                    free_name(node, &["pin"], "P$")
                } else if node.children.iter().any(|c| c.tag == "pin" && c.s("name") == text) {
                    return Err(format!("There is already a pin called {text}. Name repeats {text}@2."));
                } else {
                    text.to_string()
                };
                let mut pin = Node::new("pin").with("name", name).withf("x", at.0).withf("y", at.1);
                for k in ["length", "direction", "function", "visible", "rot"] {
                    let v = opt(k);
                    if !v.is_empty() && v != "R0" {
                        pin.set(k, v);
                    }
                }
                pin
            }
            "pad" => {
                let name = if text.is_empty() { free_name(node, &["pad", "smd"], "") } else { text.to_string() };
                let drill = n("drill", 0.8);
                let mut pad = Node::new("pad").with("name", name).withf("x", at.0).withf("y", at.1).withf("drill", drill);
                if extra["diameter"].as_f64().is_some_and(|d| d > 0.0) {
                    pad.setf("diameter", n("diameter", 0.0));
                }
                let shape = opt("shape");
                if !shape.is_empty() && shape != "round" {
                    pad.set("shape", shape);
                }
                pad
            }
            "smd" => {
                let name = if text.is_empty() { free_name(node, &["pad", "smd"], "") } else { text.to_string() };
                let mut smd = Node::new("smd")
                    .with("name", name)
                    .withf("x", at.0)
                    .withf("y", at.1)
                    .withf("dx", n("dx", 1.5))
                    .withf("dy", n("dy", 1.0))
                    .with("layer", if layer == 16 { 16 } else { 1 });
                if let Some(r) = extra["roundness"].as_f64().filter(|r| *r > 0.0) {
                    smd.setf("roundness", r.min(100.0));
                }
                smd
            }
            "text" => {
                let mut t = Node::new("text").withf("x", at.0).withf("y", at.1).with("size", if is_package { "1.27" } else { "1.778" }).with("layer", layer);
                t.text = text.to_string();
                t
            }
            "circle" => {
                let r = dist(at, *pts.get(1).ok_or("No radius")?);
                Node::new("circle").withf("x", at.0).withf("y", at.1).withf("radius", r).withf("width", width).with("layer", layer)
            }
            "rect" => {
                let b = *pts.get(1).ok_or("No size")?;
                Node::new("rectangle")
                    .withf("x1", at.0.min(b.0))
                    .withf("y1", at.1.min(b.1))
                    .withf("x2", at.0.max(b.0))
                    .withf("y2", at.1.max(b.1))
                    .with("layer", layer)
            }
            "arc" => crate::tools::arc_node(pts, width, layer)?,
            "hole" => Node::new("hole").withf("x", at.0).withf("y", at.1).withf("drill", if width > 0.0 { width } else { 3.2 }),
            "polygon" => {
                if pts.len() < 3 {
                    return Err("A polygon needs at least three corners".into());
                }
                let mut poly = Node::new("polygon").withf("width", width.max(0.1)).with("layer", layer);
                for q in pts {
                    poly.children.push(Node::new("vertex").withf("x", q.0).withf("y", q.1));
                }
                poly
            }
            _ => return Err("That can't be drawn in a library".into()),
        };
        let id = new.id;
        node.children.push(new);
        Ok(id)
    })
}

pub fn set(p: &mut Project, id: u64, k: &str, v: &str) -> Result<(), String> {
    change(p, |p| {
        let node = canvas(p)?;
        let v = v.trim();
        let number = || v.parse::<f64>().map_err(|_| format!("\"{v}\" is not a number"));
        if k == "name" {
            let tag = node.children.iter().find(|c| c.id == id).map(|c| c.tag.clone()).ok_or("That object is gone")?;
            let group: &[&str] = if tag == "pin" { &["pin"] } else { &["pad", "smd"] };
            if v.is_empty() || node.children.iter().any(|c| c.id != id && group.contains(&c.tag.as_str()) && c.s("name") == v) {
                return Err(format!("The name \"{v}\" is empty or already used"));
            }
        }
        let n = node.children.iter_mut().find(|c| c.id == id).ok_or("That object is gone")?;
        match k {
            "text" => n.text = v.to_string(),
            "x" | "y" | "width" | "size" | "drill" | "diameter" | "radius" | "ratio" | "dx" | "dy" | "roundness" | "curve" | "swaplevel" | "isolate" => {
                let x = number()?;
                if x < 0.0 && !matches!(k, "x" | "y" | "curve") {
                    return Err("This can't be negative".into());
                }
                n.set(k, num(x));
            }
            "rot" => n.set("rot", Rot::parse(v).text()),
            _ => n.set(k, v),
        }
        Ok(())
    })
}

/// Names of the things in a library, with what each device still lacks.
pub fn overview(lib: &Node) -> Value {
    let names = |c: &str| lib.list(c).iter().map(|n| n.s("name").to_string()).collect::<Vec<_>>();
    let devices: Vec<Value> = lib
        .list("devicesets")
        .iter()
        .map(|d| {
            json!({
                "name": d.s("name"),
                "gates": d.list("gates").len(),
                "packages": d.list("devices").iter().map(|x| x.s("package")).filter(|x| !x.is_empty()).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({"devicesets": devices, "symbols": names("symbols"), "packages": names("packages")})
}

fn check_name(name: &str) -> Result<String, String> {
    let n = name.trim().replace(' ', "_").to_uppercase();
    if n.is_empty() {
        Err("Give it a name".into())
    } else {
        Ok(n)
    }
}

pub fn add(p: &mut Project, kind: &str, name: &str) -> Result<String, String> {
    let name = check_name(name)?;
    change(p, |p| {
        let lib = body(p)?;
        if lib.named(kind, &name).is_some() {
            return Err(format!("{name} already exists"));
        }
        let node = match kind {
            "symbols" => Node::new("symbol").with("name", &name),
            "packages" => Node::new("package").with("name", &name),
            "devicesets" => {
                let mut d = Node::new("deviceset").with("name", &name);
                d.ensure("gates");
                let mut dev = Node::new("device").with("name", "");
                dev.ensure("technologies").children.push(Node::new("technology").with("name", ""));
                d.ensure("devices").children.push(dev);
                d
            }
            _ => return Err("Unknown kind".into()),
        };
        lib.ensure(kind).children.push(node);
        Ok(name.clone())
    })
}

pub fn remove(p: &mut Project, kind: &str, name: &str) -> Result<(), String> {
    change(p, |p| {
        let lib = body(p)?;
        let user = lib.list("devicesets").iter().find(|d| match kind {
            "symbols" => d.list("gates").iter().any(|g| g.s("symbol") == name),
            "packages" => d.list("devices").iter().any(|x| x.s("package") == name),
            _ => false,
        });
        if let Some(u) = user {
            return Err(format!("{name} is used by the device {}", u.s("name")));
        }
        if let Some(c) = lib.child_mut(kind) {
            c.children.retain(|n| n.s("name") != name);
        }
        Ok(())
    })
}

pub fn rename(p: &mut Project, kind: &str, from: &str, to: &str) -> Result<String, String> {
    let to = check_name(to)?;
    change(p, |p| {
        let lib = body(p)?;
        if lib.named(kind, &to).is_some() {
            return Err(format!("{to} already exists"));
        }
        if let Some(c) = lib.child_mut(kind) {
            for n in c.children.iter_mut().filter(|n| n.s("name") == from) {
                n.set("name", &to);
            }
        }
        if let Some(sets) = lib.child_mut("devicesets") {
            for d in &mut sets.children {
                if kind == "symbols" {
                    for g in d.ensure("gates").children.iter_mut().filter(|g| g.s("symbol") == from) {
                        g.set("symbol", &to);
                    }
                } else if kind == "packages" {
                    for x in d.ensure("devices").children.iter_mut().filter(|x| x.s("package") == from) {
                        x.set("package", &to);
                    }
                }
            }
        }
        if p.target.0 == kind && p.target.1 == from {
            p.target.1 = to.clone();
        }
        Ok(to.clone())
    })
}

fn pin_names(lib: &Node, symbol: &str) -> Vec<String> {
    lib.named("symbols", symbol)
        .map(|s| s.children.iter().filter(|c| c.tag == "pin").map(|c| c.s("name").to_string()).collect())
        .unwrap_or_default()
}

fn pad_names(lib: &Node, package: &str) -> Vec<String> {
    lib.named("packages", package)
        .map(|s| s.children.iter().filter(|c| matches!(c.tag.as_str(), "pad" | "smd")).map(|c| c.s("name").to_string()).collect())
        .unwrap_or_default()
}

pub fn device_get(lib: &Node, name: &str) -> Result<Value, String> {
    let d = lib.named("devicesets", name).ok_or("No such device")?;
    let gates: Vec<Value> = d
        .list("gates")
        .iter()
        .map(|g| {
            json!({"name": g.s("name"), "symbol": g.s("symbol"), "addlevel": g.get("addlevel").unwrap_or("next"),
                   "swaplevel": g.i("swaplevel"), "pins": pin_names(lib, g.s("symbol"))})
        })
        .collect();
    let devices: Vec<Value> = d
        .list("devices")
        .iter()
        .map(|x| {
            let connects: serde_json::Map<String, Value> = x
                .list("connects")
                .iter()
                .map(|c| (format!("{} {}", c.s("gate"), c.s("pin")), json!(c.s("pad"))))
                .collect();
            let techs: Vec<&str> = x.list("technologies").iter().map(|t| t.s("name")).collect();
            json!({"name": x.s("name"), "package": x.s("package"), "pads": pad_names(lib, x.s("package")),
                   "connects": connects, "technologies": techs.join(" ")})
        })
        .collect();
    let description = d.child("description").map(|c| c.text.clone()).unwrap_or_default();
    Ok(json!({
        "name": name, "prefix": d.s("prefix"), "uservalue": d.s("uservalue") == "yes", "description": description,
        "gates": gates, "devices": devices,
        "symbols": lib.list("symbols").iter().map(|n| json!({"name": n.s("name"), "pins": pin_names(lib, n.s("name"))})).collect::<Vec<_>>(),
        "packages": lib.list("packages").iter().map(|n| json!({"name": n.s("name"), "pads": pad_names(lib, n.s("name"))})).collect::<Vec<_>>(),
    }))
}

/// Replaces a device's gates, variants and pin-to-pad connections.
pub fn device_set(p: &mut Project, name: &str, spec: &Value) -> Result<(), String> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    change(p, |p| {
        let lib = body(p)?;
        let old = lib.named("devicesets", name).ok_or("No such device")?.clone();
        let mut d = old.clone();
        d.children.clear();
        let prefix = text(&spec["prefix"]);
        d.set("prefix", prefix);
        d.set("uservalue", if spec["uservalue"].as_bool().unwrap_or(false) { "yes" } else { "no" });
        let description = text(&spec["description"]);
        if !description.is_empty() {
            let mut n = Node::new("description");
            n.text = description;
            d.children.push(n);
        }
        let mut gates = Node::new("gates");
        let mut seen = HashSet::new();
        let mut x = 0.0;
        for g in list(&spec["gates"]) {
            let (gname, symbol) = (text(&g["name"]), text(&g["symbol"]));
            if gname.is_empty() || !seen.insert(gname.clone()) {
                return Err("Each gate needs its own name".into());
            }
            if lib.named("symbols", &symbol).is_none() {
                return Err(format!("Gate {gname} needs a symbol"));
            }
            let at = old.named("gates", &gname).map(|o| (o.f("x"), o.f("y"))).unwrap_or((x, 0.0));
            x = at.0 + 25.4;
            let mut n = Node::new("gate").with("name", &gname).with("symbol", &symbol).withf("x", at.0).withf("y", at.1);
            let level = text(&g["addlevel"]);
            if !level.is_empty() && level != "next" {
                n.set("addlevel", level);
            }
            if let Some(s) = g["swaplevel"].as_i64().filter(|s| *s > 0) {
                n.set("swaplevel", s);
            }
            gates.children.push(n);
        }
        let mut devices = Node::new("devices");
        let mut seen = HashSet::new();
        for v in list(&spec["devices"]) {
            let (dname, package) = (text(&v["name"]), text(&v["package"]));
            if !seen.insert(dname.clone()) {
                return Err("Each variant needs its own name".into());
            }
            let mut n = Node::new("device").with("name", &dname);
            if !package.is_empty() {
                n.set("package", &package);
                let pads: HashSet<String> = pad_names(lib, &package).into_iter().collect();
                let mut used = HashSet::new();
                let mut connects = Node::new("connects");
                for g in &gates.children {
                    for pin in pin_names(lib, g.s("symbol")) {
                        let pad = text(&v["connects"][format!("{} {pin}", g.s("name"))]);
                        if pad.is_empty() {
                            continue;
                        }
                        for one in pad.split_whitespace() {
                            if !pads.contains(one) {
                                return Err(format!("{package} has no pad {one}"));
                            }
                            if !used.insert(one.to_string()) {
                                return Err(format!("Pad {one} of {package} is connected twice"));
                            }
                        }
                        connects.children.push(Node::new("connect").with("gate", g.s("name")).with("pin", &pin).with("pad", &pad));
                    }
                }
                n.children.push(connects);
            }
            let mut techs = Node::new("technologies");
            let names = text(&v["technologies"]);
            let names: Vec<&str> = if names.trim().is_empty() { vec![""] } else { names.split_whitespace().collect() };
            for t in names {
                techs.children.push(Node::new("technology").with("name", t));
            }
            n.children.push(techs);
            devices.children.push(n);
        }
        if devices.children.is_empty() {
            return Err("A device needs at least one variant".into());
        }
        d.children.push(gates);
        d.children.push(devices);
        if let Some(sets) = lib.child_mut("devicesets") {
            if let Some(slot) = sets.children.iter_mut().find(|n| n.s("name") == name) {
                *slot = d;
            }
        }
        Ok(())
    })
}

/// Copies a device with its symbols and footprints from another library.
pub fn copy_from(p: &mut Project, source: &Node, deviceset: &str) -> Result<(), String> {
    change(p, |p| {
        let lib = body(p)?;
        let ds = source.named("devicesets", deviceset).ok_or("That part is not in the library")?;
        let put = |lib: &mut Node, container: &str, item: &Node| {
            let c = lib.ensure(container);
            if !c.children.iter().any(|x| x.s("name") == item.s("name")) {
                c.children.push(item.clone());
            }
        };
        if lib.named("devicesets", deviceset).is_some() {
            return Err(format!("{deviceset} is already in this library"));
        }
        for g in ds.list("gates") {
            if let Some(s) = source.named("symbols", g.s("symbol")) {
                put(lib, "symbols", s);
            }
        }
        for d in ds.list("devices") {
            if let Some(s) = source.named("packages", d.s("package")) {
                put(lib, "packages", s);
            }
        }
        put(lib, "devicesets", ds);
        Ok(())
    })
}
