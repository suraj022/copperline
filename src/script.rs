//! Typed commands and .scr files in the original's style: a command name,
//! names and options, then coordinates in brackets, ended by a semicolon.
//! Each command is carried out through the same requests the window makes.

use crate::app::App;
use crate::edit::View;
use crate::geom::*;
use crate::model::*;
use crate::xml::Node;
use serde_json::{json, Value};

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    /// 'quoted'
    Text(String),
    Point(f64, f64),
}

const COMMANDS: &[&str] = &[
    "ADD", "ARC", "ATTRIBUTE", "AUTO", "BOARD", "BUS", "CHANGE", "CIRCLE", "CLASS", "COPY", "DELETE", "DIMENSION",
    "DISPLAY", "EDIT", "FRAME", "GRID", "HOLE", "INVOKE", "JUNCTION", "LABEL", "LAYER", "LOCK", "MIRROR", "MITER", "MOVE", "NAME", "NET", "OPTIMIZE",
    "PAD", "PIN", "POLYGON", "RATSNEST", "RECT", "REDO", "RIPUP", "ROTATE", "ROUTE", "SET", "SHOW", "SIGNAL", "SMASH",
    "SMD", "SPLIT", "TEXT", "UNDO", "VALUE", "VIA", "WINDOW", "WIRE",
];

/// Splits a script into commands: (line number, name, arguments).
fn parse(text: &str) -> Result<Vec<(usize, String, Vec<Token>)>, String> {
    let mut out = vec![];
    let mut current: Vec<Token> = vec![];
    let mut started = 0;
    let mut finish = |current: &mut Vec<Token>, line: usize| -> Result<(), String> {
        if current.is_empty() {
            return Ok(());
        }
        let mut items = std::mem::take(current).into_iter();
        let Some(Token::Word(word)) = items.next() else { return Err(format!("Line {line}: a command name is missing")) };
        let upper = word.to_uppercase();
        let name = COMMANDS
            .iter()
            .find(|c| **c == upper)
            .or_else(|| COMMANDS.iter().find(|c| upper.len() >= 3 && c.starts_with(&upper)))
            .ok_or_else(|| format!("Line {line}: \"{word}\" is not a command this app knows"))?;
        out.push((line, name.to_string(), items.collect()));
        Ok(())
    };
    for (n, raw) in text.lines().enumerate() {
        let line = n + 1;
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        // A new line starts a new command unless it goes on with coordinates.
        if chars.iter().find(|c| !c.is_whitespace()).is_some_and(|c| *c != '(') {
            finish(&mut current, started)?;
        }
        if current.is_empty() {
            started = line;
        }
        while i < chars.len() {
            let c = chars[i];
            if c == '#' {
                break;
            } else if c == ';' {
                finish(&mut current, started)?;
                started = line;
                i += 1;
            } else if c.is_whitespace() {
                i += 1;
            } else if c == '\'' {
                let mut s = String::new();
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            s.push('\'');
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    s.push(chars[i]);
                    i += 1;
                }
                i += 1;
                current.push(Token::Text(s));
            } else if c == '(' {
                let close = chars[i..].iter().position(|c| *c == ')').ok_or_else(|| format!("Line {line}: a bracket is not closed"))? + i;
                let inside: String = chars[i + 1..close].iter().collect();
                let v: Vec<f64> = inside.split([' ', ',']).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
                let [x, y] = v.as_slice() else { return Err(format!("Line {line}: write coordinates as (x y)")) };
                current.push(Token::Point(*x, *y));
                i = close + 1;
            } else {
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() && !";('#".contains(chars[i]) {
                    i += 1;
                }
                current.push(Token::Word(chars[start..i].iter().collect()));
            }
        }
    }
    finish(&mut current, started)?;
    Ok(out)
}

/// "R90", "=MR180", "SR45" and so on: (absolute, rotation). A bare "R7" is
/// a part's name, so plain angles must be eighths of a turn.
fn orientation(s: &str) -> Option<(bool, Rot)> {
    let (absolute, body) = match s.strip_prefix('=') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let upper = body.to_uppercase();
    let number = upper.trim_start_matches(['S', 'M']).strip_prefix('R')?;
    let angle = number.parse::<f64>().ok()?;
    let marked = absolute || upper.starts_with(['S', 'M']);
    (marked || angle % 45.0 == 0.0 && angle < 360.0).then(|| (absolute, Rot::parse(&upper)))
}

fn unit_factor(unit: &str) -> f64 {
    match unit {
        "mil" => 0.0254,
        "inch" => 25.4,
        "mic" => 0.001,
        _ => 1.0,
    }
}

struct Run<'a> {
    app: &'a mut App,
    view: View,
    sheet: usize,
    unit: f64,
    unit_name: String,
    layer: Option<u16>,
    width: Option<f64>,
    size: f64,
}

impl Run<'_> {
    fn call(&mut self, cmd: &str, mut args: Value) -> Result<Value, String> {
        args["view"] = json!(match self.view {
            View::Sch => "sch",
            View::Brd => "brd",
            View::Lib => "lib",
        });
        args["sheet"] = json!(self.sheet);
        self.app.call(cmd, &args)
    }

    fn body(&self) -> Result<&Node, String> {
        Ok(self.app.project.doc(self.view)?.body())
    }

    fn default_layer(&self, what: &str) -> u16 {
        self.layer.unwrap_or(match (self.view, what) {
            (View::Sch, _) => 97,
            (View::Brd, "wire") => 21,
            (View::Brd, _) => 21,
            (View::Lib, _) if self.app.project.target.0 == "packages" => 21,
            (View::Lib, _) => 94,
        })
    }

    /// Objects at a point, most specific first.
    fn at(&mut self, p: Pt) -> Result<Vec<u64>, String> {
        self.call("scene", json!({}))?;
        let tol = (self.unit * 0.3).clamp(0.3, 1.0);
        let found: Vec<u64> = serde_json::from_value(self.call("pick", json!({"x": p.0, "y": p.1, "tol": tol}))?).unwrap_or_default();
        if found.is_empty() {
            return Err(format!("nothing at ({:.3} {:.3})", p.0 / self.unit, p.1 / self.unit));
        }
        Ok(found)
    }

    /// A part by name, or the objects under a point.
    fn target(&mut self, names: &[String], points: &[Pt]) -> Result<u64, String> {
        if let Some(name) = names.first() {
            if self.view == View::Lib {
                let c = self.app.project.target.clone();
                return self
                    .body()?
                    .named(&c.0, &c.1)
                    .and_then(|n| n.children.iter().find(|x| x.s("name").eq_ignore_ascii_case(name)))
                    .map(|x| x.id)
                    .ok_or_else(|| format!("there is no pin or pad called {name}"));
            }
            let found: Vec<u64> = serde_json::from_value(self.call("show", json!({"name": name}))?).unwrap_or_default();
            return found.first().copied().ok_or_else(|| format!("there is nothing called {name} here"));
        }
        let p = *points.first().ok_or("say which object, by name or (x y)")?;
        Ok(self.at(p)?[0])
    }

    fn position(&self, id: u64) -> Result<Pt, String> {
        let n = self.body()?.find(id).ok_or("that object is gone")?;
        Ok(if n.get("x").is_some() { (n.f("x"), n.f("y")) } else { (n.f("x1"), n.f("y1")) })
    }

    fn part(&mut self, spec: &str, name: Option<&str>, at: Pt, rot: &str) -> Result<(), String> {
        let (device, library) = spec.split_once('@').map(|(a, b)| (a, Some(b))).unwrap_or((spec, None));
        let want = device.to_uppercase();
        let found = {
            let idx = self.app.index.lock().unwrap();
            let mut found = None;
            for e in idx.0.iter().filter(|e| library.is_none_or(|l| e.lib_name.eq_ignore_ascii_case(l.trim_end_matches(".lbr")))) {
                let set = e.deviceset.to_uppercase().replace('*', "");
                for (variant, _) in &e.devices {
                    let v = variant.to_uppercase();
                    let full = if set.contains('?') { set.replace('?', &v) } else { format!("{set}{v}") };
                    if full == want {
                        found = Some((e.lib.clone(), e.deviceset.clone(), variant.clone()));
                        break;
                    }
                }
                if found.is_none() && set == want {
                    found = e.devices.first().map(|d| (e.lib.clone(), e.deviceset.clone(), d.0.clone()));
                }
                if found.is_some() {
                    break;
                }
            }
            found
        };
        let (lib, deviceset, variant) = found.ok_or_else(|| format!("no part called {spec} in the libraries"))?;
        let id = self.call("add_part", json!({"lib": lib, "deviceset": deviceset, "device": variant, "x": at.0, "y": at.1, "rot": rot}))?;
        if let Some(name) = name {
            self.call("set", json!({"id": id, "key": "name", "value": name}))?;
        }
        Ok(())
    }

    fn command(&mut self, name: &str, args: &[Token]) -> Result<(), String> {
        let u = self.unit;
        let points: Vec<Pt> = args.iter().filter_map(|t| if let Token::Point(x, y) = t { Some((x * u, y * u)) } else { None }).collect();
        let words: Vec<String> = args.iter().filter_map(|t| if let Token::Word(w) = t { Some(w.clone()) } else { None }).collect();
        let texts: Vec<String> = args.iter().filter_map(|t| if let Token::Text(w) = t { Some(w.clone()) } else { None }).collect();
        // Only some commands take a rotation; elsewhere R90 is a part's name.
        // ROTATE takes it first, the others last.
        let turn_at = match name {
            "ROTATE" => words.iter().position(|w| orientation(w).is_some()),
            "ADD" | "TEXT" | "PIN" | "PAD" | "SMD" => words.iter().rposition(|w| orientation(w).is_some()),
            _ => None,
        };
        let turn = turn_at.and_then(|i| orientation(&words[i]));
        let numbers: Vec<f64> = words.iter().filter_map(|w| w.parse().ok()).collect();
        let others: Vec<String> = words
            .iter()
            .enumerate()
            .filter(|(i, w)| Some(*i) != turn_at && w.parse::<f64>().is_err())
            .map(|(_, w)| w.clone())
            .collect();
        // Names may be quoted or bare; their order matters.
        let mut word = 0;
        let names: Vec<String> = args
            .iter()
            .filter_map(|t| match t {
                Token::Text(s) => Some(s.clone()),
                Token::Word(w) => {
                    word += 1;
                    (Some(word - 1) != turn_at && w.parse::<f64>().is_err()).then(|| w.clone())
                }
                Token::Point(..) => None,
            })
            .collect();
        let first = |v: &[Pt]| v.first().copied().ok_or_else(|| "coordinates (x y) are missing".to_string());

        match name {
            "SET" | "WINDOW" | "SHOW" => {}
            "GRID" => {
                for w in &words {
                    let w = w.to_lowercase();
                    if matches!(w.as_str(), "mm" | "mil" | "inch" | "mic") {
                        self.unit = unit_factor(&w);
                        self.unit_name = w;
                    }
                }
                if let Some(size) = numbers.first() {
                    let mm = size * self.unit;
                    self.call("grid", json!({"mm": mm}))?;
                }
            }
            "LAYER" => {
                let want = words.first().ok_or("which layer?")?;
                let n = self.layer_number(want)?;
                self.layer = Some(n);
            }
            "UNDO" => {
                self.call("undo", json!({}))?;
            }
            "REDO" => {
                self.call("redo", json!({}))?;
            }
            "EDIT" => self.edit(names.first().or(words.first()).ok_or("edit what?")?)?,
            "ADD" => {
                let mut at = points.clone();
                let spec = args.iter().find_map(|t| match t {
                    Token::Word(w) | Token::Text(w) => Some(w.clone()),
                    _ => None,
                });
                let spec = spec.ok_or("add which part?")?;
                let given = names.iter().find(|n| **n != spec).cloned();
                if at.is_empty() {
                    return Err("say where to put it: (x y)".into());
                }
                let rot = turn.map(|t| t.1.text()).unwrap_or_else(|| "R0".into());
                for (i, p) in at.drain(..).enumerate() {
                    self.part(&spec, if i == 0 { given.as_deref() } else { None }, p, &rot)?;
                }
            }
            "MOVE" => {
                let (id, to) = if names.is_empty() {
                    let [a, b, ..] = points.as_slice() else { return Err("MOVE needs where from and where to".into()) };
                    (self.at(*a)?[0], (*a, *b))
                } else {
                    let id = self.target(&names, &[])?;
                    (id, (self.position(id)?, first(&points)?))
                };
                self.call("move", json!({"ids": [id], "dx": to.1 .0 - to.0 .0, "dy": to.1 .1 - to.0 .1}))?;
            }
            "ROTATE" => {
                let (absolute, rot) = turn.unwrap_or((false, Rot { angle: 90.0, ..Default::default() }));
                let id = self.target(&names, &points)?;
                let now = Rot::parse(self.body()?.find(id).map(|n| n.s("rot")).unwrap_or(""));
                let next = if absolute {
                    rot
                } else {
                    Rot { angle: (now.angle + rot.angle).rem_euclid(360.0), mirror: now.mirror != rot.mirror, spin: now.spin || rot.spin }
                };
                self.call("set", json!({"id": id, "key": "rot", "value": next.text()}))?;
            }
            "MIRROR" => {
                let id = self.target(&names, &points)?;
                self.call("mirror", json!({"ids": [id]}))?;
            }
            "DELETE" => {
                if names.is_empty() {
                    for p in &points {
                        let id = self.at(*p)?[0];
                        self.call("delete", json!({"ids": [id]}))?;
                    }
                } else {
                    for n in &names {
                        let id = self.target(std::slice::from_ref(n), &[])?;
                        self.call("delete", json!({"ids": [id]}))?;
                    }
                }
            }
            "COPY" => {
                let [a, b, ..] = points.as_slice() else { return Err("COPY needs where from and where to".into()) };
                let id = self.at(*a)?[0];
                self.call("duplicate", json!({"ids": [id], "dx": b.0 - a.0, "dy": b.1 - a.1}))?;
            }
            "SMASH" => {
                let id = self.target(&names, &points)?;
                self.call("smash", json!({"ids": [id]}))?;
            }
            "LOCK" => {
                let id = self.target(&names, &points)?;
                self.call("set", json!({"id": id, "key": "locked", "value": "yes"}))?;
            }
            "NAME" => {
                let new = names.last().ok_or("give the new name")?.clone();
                let id = if names.len() > 1 { self.target(&names[..1], &[])? } else { self.at(first(&points)?)?[0] };
                let key = match self.body()?.find(id).map(|n| n.tag.as_str()) {
                    Some("instance" | "element" | "pin" | "pad" | "smd") => "name",
                    _ => "netname",
                };
                self.call("set", json!({"id": id, "key": key, "value": new}))?;
            }
            "VALUE" => {
                let value = texts.last().or(words.last()).ok_or("give the value")?.clone();
                let id = if points.is_empty() {
                    let part = names.first().filter(|n| **n != value).ok_or("say which part")?.clone();
                    self.target(&[part], &[])?
                } else {
                    self.at(points[0])?[0]
                };
                self.call("set", json!({"id": id, "key": "value", "value": value}))?;
            }
            "ATTRIBUTE" => {
                let [part, attr, rest @ ..] = names.as_slice() else { return Err("ATTRIBUTE part name value".into()) };
                let id = self.target(std::slice::from_ref(part), &[])?;
                let value = texts.last().cloned().or_else(|| rest.first().cloned()).or_else(|| numbers.first().map(|n| n.to_string()));
                self.call("attribute", json!({"id": id, "name": attr, "value": value}))?;
            }
            "NET" | "BUS" | "WIRE" => {
                if points.len() < 2 {
                    return Err("give at least two points".into());
                }
                let (kind, layer) = match name {
                    "NET" => ("net", 91),
                    "BUS" => ("bus", 92),
                    _ => ("draw", self.default_layer("wire")),
                };
                let width = numbers.first().map(|w| w * u).or(self.width).unwrap_or(0.1524);
                // On a board, a named line on a copper layer belongs to that signal.
                if let (Some(signal), true) = (names.first(), name == "WIRE" && self.view == View::Brd && (1..=16).contains(&layer)) {
                    let segs: Vec<_> = points.windows(2).map(|s| json!([s[0], s[1], layer])).collect();
                    self.call("route", json!({"signal": signal, "segs": segs, "vias": [], "width": width, "drill": self.app.pref("viaDrill")}))?;
                } else {
                    self.call("wires", json!({"kind": kind, "pts": points, "width": width, "layer": layer}))?;
                }
                if let (Some(netname), "NET") = (names.first(), name) {
                    let body = self.body()?;
                    let sh = body.list("sheets").get(self.sheet).ok_or("no such sheet")?;
                    let id = sh
                        .list("nets")
                        .iter()
                        .flat_map(|n| &n.children)
                        .flat_map(|s| &s.children)
                        .find(|w| w.tag == "wire" && (same(ends(w).0, points[0]) || same(ends(w).1, points[0])))
                        .map(|w| w.id);
                    if let Some(id) = id {
                        self.call("set", json!({"id": id, "key": "netname", "value": netname}))?;
                    }
                }
            }
            "JUNCTION" => {
                for p in points {
                    self.call("place", json!({"what": "junction", "pts": [p]}))?;
                }
            }
            "LABEL" => {
                self.call("place", json!({"what": "label", "pts": [first(&points)?]}))?;
            }
            "TEXT" => {
                let text = texts.first().or(others.first()).ok_or("what should the text say?")?.clone();
                for p in &points {
                    let id = self.call("place", json!({"what": "text", "pts": [p], "text": text, "layer": self.default_layer("text")}))?;
                    let size = numbers.first().map(|s| s * u).unwrap_or(self.size);
                    self.call("set", json!({"id": id, "key": "size", "value": size.to_string()}))?;
                    if let Some((_, r)) = turn {
                        self.call("set", json!({"id": id, "key": "rot", "value": r.text()}))?;
                    }
                }
            }
            "DIMENSION" => {
                self.call("place", json!({"what": "dimension", "pts": points, "layer": self.default_layer("wire")}))?;
            }
            "FRAME" => {
                self.call("place", json!({"what": "frame", "pts": points}))?;
            }
            "CIRCLE" | "RECT" | "ARC" => {
                let what = match name {
                    "CIRCLE" => "circle",
                    "RECT" => "rect",
                    _ => "arc",
                };
                // ARC takes start, a point on the curve, then the end.
                let mut pts = points.clone();
                if what == "arc" {
                    let [a, b, c] = pts.as_slice() else { return Err("ARC needs three points".into()) };
                    pts = vec![*a, *c, *b];
                }
                let width = numbers.first().map(|w| w * u).or(self.width).unwrap_or(0.1524);
                let layer = self.default_layer("wire");
                self.call("place", json!({"what": what, "pts": pts, "layer": layer, "width": width}))?;
            }
            "POLYGON" => {
                let mut pts = points.clone();
                if pts.len() > 3 && same(pts[0], pts[pts.len() - 1]) {
                    pts.pop();
                }
                let width = numbers.first().map(|w| w * u).or(self.width).unwrap_or(0.4064);
                let signal = names.first().cloned().unwrap_or_default();
                self.call("place", json!({"what": "polygon", "pts": pts, "text": signal, "layer": self.default_layer("polygon"), "width": width}))?;
            }
            "HOLE" => {
                let drill = numbers.first().map(|w| w * u).unwrap_or(3.2);
                for p in &points {
                    self.call("place", json!({"what": "hole", "pts": [p], "width": drill}))?;
                }
            }
            "VIA" => {
                let drill = numbers.first().map(|w| w * u).unwrap_or(self.app.pref("viaDrill"));
                let signal = names.first().cloned().unwrap_or_default();
                for p in &points {
                    self.call("place", json!({"what": "via", "pts": [p], "text": signal, "width": drill}))?;
                }
            }
            "PIN" | "PAD" | "SMD" => {
                if self.view != View::Lib {
                    return Err("pins and pads are drawn in the library editor".into());
                }
                let what = name.to_lowercase();
                let pin = texts.first().cloned().unwrap_or_default();
                let mut extra = json!({});
                for w in others.iter().map(|w| w.to_lowercase()) {
                    let key = match w.as_str() {
                        "nc" | "in" | "out" | "io" | "oc" | "pwr" | "pas" | "hiz" | "sup" => "direction",
                        "point" | "short" | "middle" | "long" => {
                            if name == "PAD" {
                                "shape"
                            } else {
                                "length"
                            }
                        }
                        "dot" | "clk" | "dotclk" | "none" => "function",
                        "both" | "pin" | "off" => "visible",
                        "round" | "square" | "octagon" | "offset" => "shape",
                        _ => continue,
                    };
                    extra[key] = json!(w);
                }
                if let Some((_, r)) = turn {
                    extra["rot"] = json!(r.text());
                }
                // SMD sizes are written 1.5 x 0.6 or as two numbers.
                let sizes: Vec<f64> = words
                    .iter()
                    .flat_map(|w| w.split(['x', 'X']))
                    .filter_map(|x| x.parse::<f64>().ok())
                    .map(|x| x * u)
                    .collect();
                if name == "SMD" {
                    if let [dx, dy, ..] = sizes.as_slice() {
                        extra["dx"] = json!(dx);
                        extra["dy"] = json!(dy);
                    }
                } else if name == "PAD" {
                    if let Some(d) = numbers.first() {
                        extra["drill"] = json!(d * u);
                    }
                }
                let layer = self.layer.unwrap_or(1);
                for p in &points {
                    self.call("place", json!({"what": what, "pts": [p], "text": pin, "layer": layer, "extra": extra}))?;
                }
            }
            "CHANGE" => {
                let key = others.first().ok_or("change what?")?.to_lowercase();
                let value = others.get(1).cloned().or_else(|| texts.first().cloned()).or_else(|| numbers.first().map(|n| n.to_string()));
                let value = value.ok_or("to what value?")?;
                let (key, value) = match key.as_str() {
                    "layer" => ("layer", self.layer_number(&value)?.to_string()),
                    "width" | "size" | "drill" | "diameter" | "isolate" => {
                        let x: f64 = value.parse().map_err(|_| "that is not a number")?;
                        let key = ["width", "size", "drill", "diameter", "isolate"].into_iter().find(|k| *k == key).unwrap_or("width");
                        (key, (x * u).to_string())
                    }
                    other => (
                        ["shape", "pour", "rank", "thermals", "orphans", "length", "direction", "function", "visible", "ratio", "align", "font", "style", "value", "swaplevel"]
                            .into_iter()
                            .find(|k| *k == other)
                            .ok_or_else(|| format!("CHANGE {other} is not supported"))?,
                        value.to_lowercase(),
                    ),
                };
                if key == "width" {
                    self.width = value.parse().ok();
                }
                if key == "size" {
                    self.size = value.parse().unwrap_or(self.size);
                }
                for p in &points {
                    let id = self.at(*p)?[0];
                    self.call("change", json!({"ids": [id], "key": key, "value": value}))?;
                }
            }
            "SPLIT" => {
                let [a, b, ..] = points.as_slice() else { return Err("SPLIT needs a point on the wire and the new corner".into()) };
                let id = self.at(*a)?[0];
                self.call("split", json!({"id": id, "x": b.0, "y": b.1}))?;
            }
            "MITER" => {
                let size = numbers.first().map(|s| s * u).unwrap_or(self.unit);
                for p in &points {
                    self.call("miter", json!({"x": p.0, "y": p.1, "size": size.abs(), "round": size > 0.0}))?;
                }
            }
            "INVOKE" => {
                let [part, gate, ..] = names.as_slice() else { return Err("INVOKE part gate (x y)".into()) };
                let p = first(&points)?;
                self.call("invoke", json!({"part": part, "gate": gate, "x": p.0, "y": p.1}))?;
            }
            "BOARD" => {
                self.call("board", json!({}))?;
                self.view = View::Brd;
            }
            "RATSNEST" => {
                self.call("ratsnest", json!({}))?;
            }
            "AUTO" => {
                self.call("autoroute", json!({"width": self.width.unwrap_or(self.app.pref("trackWidth")), "drill": self.app.pref("viaDrill"), "grid": 0.635}))?;
            }
            "OPTIMIZE" => {
                self.call("optimize", json!({}))?;
            }
            // RIPUP @ turns poured areas back into outlines, all or one signal's.
            "RIPUP" if names.first().is_some_and(|n| n == "@") => {
                self.call("unpour", json!({"signal": names.get(1).cloned().unwrap_or_default()}))?;
            }
            "RIPUP" => {
                if names.is_empty() && points.is_empty() {
                    self.call("ripup", json!({"ids": []}))?;
                }
                for n in &names {
                    let ids = self.call("show", json!({"name": n}))?;
                    if ids.as_array().is_some_and(|a| !a.is_empty()) {
                        self.call("ripup", json!({"ids": ids}))?;
                    }
                }
                for p in &points {
                    let id = self.at(*p)?[0];
                    self.call("ripup", json!({"ids": [id]}))?;
                }
            }
            "ROUTE" => {
                if points.len() < 2 {
                    return Err("give the start and the points to route through".into());
                }
                let layer = self.layer.filter(|l| *l <= 16).unwrap_or(1);
                let signal = match names.first() {
                    Some(s) => s.clone(),
                    None => {
                        let p = points[0];
                        let hit = self.call("signal_at", json!({"x": p.0, "y": p.1, "tol": 0.6, "layer": layer}))?;
                        hit["signal"].as_str().ok_or("start the route on a pad or trace of a signal")?.to_string()
                    }
                };
                let segs: Vec<Value> = points.windows(2).map(|s| json!([s[0], s[1], layer])).collect();
                let width = numbers.first().map(|w| w * u).or(self.width).unwrap_or(self.app.pref("trackWidth"));
                self.call("route", json!({"signal": signal, "segs": segs, "vias": [], "width": width, "drill": self.app.pref("viaDrill")}))?;
            }
            "SIGNAL" => {
                if points.is_empty() {
                    return Err("give the pads as (x y) points".into());
                }
                let signal = names.first().cloned().unwrap_or_default();
                self.call("signal", json!({"pts": points, "name": signal}))?;
            }
            "CLASS" => {
                let number = numbers.first().copied().ok_or("CLASS number name width clearance drill")? as i64;
                let mut list = crate::tools::classes(&self.app.project);
                let v = |i: usize| numbers.get(i).map(|x| x * u).unwrap_or(0.0);
                if let Some(n) = names.first() {
                    list.retain(|c| c["number"].as_i64() != Some(number));
                    list.push(json!({"number": number, "name": n, "width": v(1), "clearance": v(2), "drill": v(3)}));
                    list.sort_by_key(|c| c["number"].as_i64());
                    self.call("set_classes", json!({"list": list}))?;
                }
            }
            "DISPLAY" => {
                let all: Vec<(i64, String)> =
                    self.app.project.doc(self.view)?.layers().iter().map(|l| (l.i("number"), l.s("name").to_string())).collect();
                for w in args.iter().filter_map(|t| match t {
                    Token::Word(w) => Some(w.clone()),
                    _ => None,
                }) {
                    let upper = w.to_uppercase();
                    if upper == "ALL" || upper == "NONE" {
                        for (n, _) in &all {
                            self.call("layer", json!({"n": n, "visible": upper == "ALL"}))?;
                        }
                        continue;
                    }
                    let (hide, body) = match w.strip_prefix('-') {
                        Some(b) => (true, b),
                        None => (false, w.as_str()),
                    };
                    let n = self.layer_number(body)?;
                    self.call("layer", json!({"n": n, "visible": !hide}))?;
                }
            }
            _ => return Err(format!("{name} is not supported")),
        }
        Ok(())
    }

    fn layer_number(&self, s: &str) -> Result<u16, String> {
        if let Ok(n) = s.parse::<u16>() {
            return Ok(n);
        }
        self.app
            .project
            .doc(self.view)?
            .layers()
            .iter()
            .find(|l| l.s("name").eq_ignore_ascii_case(s))
            .map(|l| l.i("number") as u16)
            .ok_or_else(|| format!("there is no layer called {s}"))
    }

    /// EDIT .s2 changes sheet; EDIT name.sym, .pac or .dev works on a library.
    fn edit(&mut self, what: &str) -> Result<(), String> {
        let lower = what.to_lowercase();
        if let Some(n) = lower.strip_prefix(".s").and_then(|n| n.parse::<usize>().ok()) {
            self.view = View::Sch;
            while self.body()?.list("sheets").len() < n.clamp(1, 99) {
                self.call("sheet_add", json!({}))?;
            }
            self.sheet = n.max(1) - 1;
        } else if lower == ".brd" {
            self.view = View::Brd;
        } else if lower == ".sch" {
            self.view = View::Sch;
        } else {
            let (name, ext) = what.rsplit_once('.').ok_or("EDIT name.sym, name.pac or name.dev")?;
            let kind = match ext.to_lowercase().as_str() {
                "sym" => "symbols",
                "pac" => "packages",
                "dev" => "devicesets",
                _ => return Err("EDIT name.sym, name.pac or name.dev".into()),
            };
            if self.app.project.lib.is_none() {
                return Err("open a library first".into());
            }
            self.view = View::Lib;
            let upper = name.to_uppercase();
            if self.body()?.named(kind, &upper).is_none() {
                self.call("lib_add", json!({"kind": kind, "name": upper}))?;
            } else if kind != "devicesets" {
                self.call("lib_canvas", json!({"container": kind, "name": upper}))?;
            }
        }
        Ok(())
    }
}

/// Runs the commands. It stops at the first one that fails; what ran before
/// stays, and one undo takes the whole script back.
pub fn run(app: &mut App, view: View, sheet: usize, text: &str, unit: &str) -> Result<Value, String> {
    let commands = parse(text)?;
    let before = (app.project.sch.clone(), app.project.brd.clone(), app.project.lib.clone());
    let (depth, lib_depth, count) = (app.project.undo.len(), app.project.lib_undo.len(), app.project.changes);
    let mut run = Run { app, view, sheet, unit: unit_factor(unit), unit_name: unit.into(), layer: None, width: None, size: 1.778 };
    let mut done = 0;
    let mut error = Value::Null;
    for (line, name, args) in &commands {
        match run.command(name, args) {
            Ok(()) => done += 1,
            Err(e) => {
                error = json!(if commands.len() > 1 { format!("Line {line}, {name}: {e}") } else { format!("{name}: {e}") });
                break;
            }
        }
    }
    let (view, sheet, unit_name) = (run.view, run.sheet, run.unit_name.clone());
    let project = &mut run.app.project;
    let made = (project.changes - count) as usize;
    if made > 0 && !commands.iter().any(|c| matches!(c.1.as_str(), "UNDO" | "REDO" | "BOARD")) {
        let keep = depth.min(project.undo.len().saturating_sub(made));
        project.undo.truncate(keep);
        project.undo.push((before.0, before.1));
    }
    if project.lib_undo.len() > lib_depth + 1 {
        project.lib_undo.truncate(lib_depth);
        project.lib_undo.push(before.2);
    }
    let view = match view {
        View::Sch => "sch",
        View::Brd => "brd",
        View::Lib => "lib",
    };
    Ok(json!({"done": done, "error": error, "view": view, "sheet": sheet, "unit": unit_name}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_split_on_semicolons_and_lines() {
        let c = parse("GRID mm;\n# note\nNET 'A B' (1 2)\n (3 4); ROTATE =R90 R1").unwrap();
        let names: Vec<&str> = c.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(names, ["GRID", "NET", "ROTATE"]);
        assert_eq!(c[1].2, vec![Token::Text("A B".into()), Token::Point(1.0, 2.0), Token::Point(3.0, 4.0)]);
    }
}
