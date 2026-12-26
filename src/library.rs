//! Part libraries: the built-in starter parts (drawn for this app), the part
//! maker, and the search over library files on this computer.

use crate::model::*;
use crate::xml::Node;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const BUILTIN: &str = "builtin:starter";

fn text(layer: u16, x: f64, y: f64, s: &str) -> Node {
    let mut t = Node::new("text").withf("x", x).withf("y", y).with("size", "1.27").with("layer", layer);
    t.text = s.into();
    t
}

fn w(layer: u16, width: f64, a: (f64, f64), b: (f64, f64)) -> Node {
    wire(a, b, width, layer)
}

fn path(layer: u16, width: f64, pts: &[(f64, f64)]) -> Vec<Node> {
    pts.windows(2).map(|p| w(layer, width, p[0], p[1])).collect()
}

fn boxed(layer: u16, width: f64, x: f64, y: f64) -> Vec<Node> {
    path(layer, width, &[(-x, -y), (x, -y), (x, y), (-x, y), (-x, -y)])
}

fn pin(name: &str, x: f64, y: f64, rot: &str, len: &str, dir: &str, visible: &str) -> Node {
    Node::new("pin")
        .with("name", name)
        .withf("x", x)
        .withf("y", y)
        .with("visible", visible)
        .with("length", len)
        .with("direction", dir)
        .with("rot", rot)
}

fn symbol(name: &str, items: Vec<Node>) -> Node {
    let mut s = Node::new("symbol").with("name", name);
    s.children = items;
    s
}

fn pad(name: &str, x: f64, y: f64, drill: f64, diameter: f64, shape: &str) -> Node {
    Node::new("pad")
        .with("name", name)
        .withf("x", x)
        .withf("y", y)
        .withf("drill", drill)
        .withf("diameter", diameter)
        .with("shape", shape)
}

fn smd(name: &str, x: f64, y: f64, dx: f64, dy: f64) -> Node {
    Node::new("smd").with("name", name).withf("x", x).withf("y", y).withf("dx", dx).withf("dy", dy).with("layer", "1")
}

fn package(name: &str, description: &str, items: Vec<Node>, label_y: f64) -> Node {
    let mut p = Node::new("package").with("name", name);
    let mut d = Node::new("description");
    d.text = description.into();
    p.children.push(d);
    p.children.extend(items);
    p.children.push(text(25, -2.54, label_y, ">NAME"));
    p.children.push(text(27, -2.54, -label_y - 1.27, ">VALUE"));
    p
}

fn connect(pin: &str, pad: &str) -> Node {
    Node::new("connect").with("gate", "G$1").with("pin", pin).with("pad", pad)
}

/// (variant name, package, pin to pad)
type Device<'a> = (&'a str, &'a str, Vec<(String, String)>);

fn deviceset(name: &str, prefix: &str, description: &str, uservalue: bool, symbol: &str, devices: &[Device]) -> Node {
    let mut ds = Node::new("deviceset").with("name", name).with("prefix", prefix);
    if uservalue {
        ds.set("uservalue", "yes");
    }
    let mut d = Node::new("description");
    d.text = description.into();
    ds.children.push(d);
    ds.children.push(
        Node::new("gates").child_node(Node::new("gate").with("name", "G$1").with("symbol", symbol).with("x", "0").with("y", "0")),
    );
    let mut devs = Node::new("devices");
    for (variant, pkg, pins) in devices {
        let mut dev = Node::new("device").with("name", variant);
        if !pkg.is_empty() {
            dev.set("package", pkg);
            let mut c = Node::new("connects");
            c.children = pins.iter().map(|(p, q)| connect(p, q)).collect();
            dev.children.push(c);
        }
        dev.children.push(Node::new("technologies").child_node(Node::new("technology").with("name", "")));
        devs.children.push(dev);
    }
    ds.children.push(devs);
    ds
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn two_pin_symbol(name: &str, body: Vec<Node>) -> Node {
    let mut items = body;
    items.push(pin("1", -5.08, 0.0, "R0", "short", "pas", "off"));
    items.push(pin("2", 5.08, 0.0, "R180", "short", "pas", "off"));
    items.push(text(95, -2.54, 2.032, ">NAME"));
    items.push(text(96, -2.54, -3.302, ">VALUE"));
    symbol(name, items)
}

/// A package with `n` pins and the symbol that goes with it.
fn header(n: usize) -> (Node, Node, Node) {
    let pitch = 2.54;
    let top = pitch * (n as f64 - 1.0) / 2.0;
    let snap = (top / 2.54).floor() * 2.54;
    let mut s = vec![];
    let mut p = vec![];
    let mut pins = vec![];
    for i in 0..n {
        let name = (i + 1).to_string();
        let y = snap - 2.54 * i as f64;
        s.push(pin(&name, -5.08, y, "R0", "short", "pas", "pad"));
        s.push(w(94, 0.6, (-2.54, y), (-1.27, y)));
        p.push(pad(&name, 0.0, top - pitch * i as f64, 1.0, 1.7, if i == 0 { "square" } else { "round" }));
        pins.push((name.clone(), name));
    }
    let hi = snap + 2.54;
    let lo = snap - 2.54 * n as f64;
    s.extend(path(94, 0.254, &[(-2.54, lo), (1.27, lo), (1.27, hi), (-2.54, hi), (-2.54, lo)]));
    s.push(text(95, -2.54, hi + 0.508, ">NAME"));
    s.push(text(96, -2.54, lo - 2.032, ">VALUE"));
    p.extend(boxed(21, 0.15, 1.27, top + 1.27));
    let name = format!("HEADER-{n}");
    (
        symbol(&name, s),
        package(&format!("1X{n:02}"), &format!("Pin header, {n} pins, 2.54 mm"), p, top + 2.0),
        deviceset(&name, "J", &format!("Connector, {n} pins"), false, &name, &[("", &format!("1X{n:02}"), pins)]),
    )
}

pub struct IcSpec {
    pub name: String,
    pub prefix: String,
    pub description: String,
    pub package: String,
    pub pins: Vec<(String, String)>,
}

fn ic_symbol(name: &str, pins: &[(String, String)]) -> Node {
    let n = pins.len();
    let left = n.div_ceil(2);
    let right = n - left;
    let longest = pins.iter().map(|p| p.0.len()).max().unwrap_or(2) as f64;
    let half_w = ((longest * 1.3 + 2.0) / 2.54).ceil().max(2.0) * 2.54;
    let top = ((left as f64 - 1.0) / 2.0).floor() * 2.54;
    let mut items = vec![];
    let lo = top - 2.54 * left as f64;
    let hi = top + 2.54;
    items.extend(path(94, 0.254, &[(-half_w, lo), (half_w, lo), (half_w, hi), (-half_w, hi), (-half_w, lo)]));
    let mut seen = std::collections::HashMap::new();
    for (i, (label, dir)) in pins.iter().enumerate() {
        let count = seen.entry(label.clone()).or_insert(0);
        *count += 1;
        let unique = if *count > 1 { format!("{label}@{count}") } else { label.clone() };
        let (x, y, rot) = if i < left {
            (-half_w - 5.08, top - 2.54 * i as f64, "R0")
        } else {
            // Right side counts upwards, as on a chip.
            let k = i - left;
            (half_w + 5.08, top - 2.54 * (right as f64 - 1.0 - k as f64), "R180")
        };
        items.push(pin(&unique, x, y, rot, "middle", dir, "both"));
    }
    items.push(text(95, -half_w, hi + 0.508, ">NAME"));
    items.push(text(96, -half_w, lo - 2.032, ">VALUE"));
    symbol(name, items)
}

/// Pin names in the order of the symbol, with duplicates numbered.
fn unique_names(pins: &[(String, String)]) -> Vec<String> {
    let mut seen = std::collections::HashMap::new();
    pins.iter()
        .map(|(l, _)| {
            let c = seen.entry(l.clone()).or_insert(0);
            *c += 1;
            if *c > 1 {
                format!("{l}@{c}")
            } else {
                l.clone()
            }
        })
        .collect()
}

#[derive(Deserialize, Clone, Debug)]
pub struct PartSpec {
    pub name: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub description: String,
    /// "dip", "soic", "header" or "chip"
    pub style: String,
    /// (name, direction)
    pub pins: Vec<(String, String)>,
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub row: f64,
    #[serde(default)]
    pub drill: f64,
    #[serde(default)]
    pub pad_w: f64,
    #[serde(default)]
    pub pad_h: f64,
}

/// The footprint of a part made with the part maker.
fn footprint(s: &PartSpec, name: &str) -> Result<Node, String> {
    let n = s.pins.len();
    let or = |v: f64, d: f64| if v > 0.0 { v } else { d };
    let mut items = vec![];
    let label_y;
    match s.style.as_str() {
        "dip" | "soic" => {
            let dip = s.style == "dip";
            let pitch = or(s.pitch, if dip { 2.54 } else { 1.27 });
            let row = or(s.row, if dip { 7.62 } else { 5.4 });
            let left = n.div_ceil(2);
            let top = pitch * (left as f64 - 1.0) / 2.0;
            for i in 0..n {
                let (x, y) = if i < left {
                    (-row / 2.0, top - pitch * i as f64)
                } else {
                    (row / 2.0, top - pitch * (n - 1 - i) as f64)
                };
                let nm = (i + 1).to_string();
                if dip {
                    items.push(pad(&nm, x, y, or(s.drill, 0.8), or(s.pad_w, 1.6), if i == 0 { "square" } else { "round" }));
                } else {
                    items.push(smd(&nm, x, y, or(s.pad_w, 1.55), or(s.pad_h, 0.6)));
                }
            }
            let half = row / 2.0 - or(s.pad_w, 1.6) / 2.0 - 0.3;
            if half > 0.3 {
                items.extend(boxed(21, 0.15, half, top + 0.9));
                items.push(Node::new("circle").withf("x", -half + 0.6).withf("y", top + 0.3).with("radius", "0.25").with("width", "0").with("layer", "21"));
            }
            label_y = top + 1.5;
        }
        "header" => {
            let pitch = or(s.pitch, 2.54);
            let top = pitch * (n as f64 - 1.0) / 2.0;
            for i in 0..n {
                items.push(pad(&(i + 1).to_string(), 0.0, top - pitch * i as f64, or(s.drill, 1.0), or(s.pad_w, 1.7), if i == 0 { "square" } else { "round" }));
            }
            items.extend(boxed(21, 0.15, pitch / 2.0, top + pitch / 2.0));
            label_y = top + pitch;
        }
        "chip" => {
            if n != 2 {
                return Err("A two-terminal chip needs exactly 2 pins".into());
            }
            let gap = or(s.pitch, 1.9);
            items.push(smd("1", -gap / 2.0, 0.0, or(s.pad_w, 1.0), or(s.pad_h, 1.3)));
            items.push(smd("2", gap / 2.0, 0.0, or(s.pad_w, 1.0), or(s.pad_h, 1.3)));
            label_y = or(s.pad_h, 1.3) / 2.0 + 0.5;
        }
        _ => return Err("Unknown footprint style".into()),
    }
    Ok(package(name, &s.description, items, label_y))
}

/// Adds (or replaces) a part made with the part maker in a library document.
pub fn make_part(lib: &mut Node, spec: &PartSpec) -> Result<(), String> {
    let name: String = spec.name.trim().to_uppercase().replace(' ', "_");
    if name.is_empty() {
        return Err("Give the part a name".into());
    }
    if spec.pins.is_empty() || spec.pins.len() > 200 {
        return Err("A part needs between 1 and 200 pins".into());
    }
    if spec.pins.iter().any(|p| p.0.trim().is_empty()) {
        return Err("Every pin needs a name".into());
    }
    let pkg = footprint(spec, &name)?;
    let sym = ic_symbol(&name, &spec.pins);
    let conns: Vec<(String, String)> =
        unique_names(&spec.pins).into_iter().enumerate().map(|(i, p)| (p, (i + 1).to_string())).collect();
    let prefix = if spec.prefix.trim().is_empty() { "U" } else { spec.prefix.trim() };
    let ds = deviceset(&name, prefix, &spec.description, false, &name, &[("", &name, conns)]);
    for (tag, item) in [("packages", pkg), ("symbols", sym), ("devicesets", ds)] {
        let list = lib.ensure(tag);
        list.children.retain(|c| c.s("name") != name);
        list.children.push(item);
    }
    Ok(())
}

/// The starter library, built in memory.
pub fn starter() -> Node {
    let mut doc = new_library();
    let lib = doc.body_mut();
    let mut symbols = vec![];
    let mut packages = vec![];
    let mut sets = vec![];

    // Resistors, capacitors, diodes.
    let r = boxed(94, 0.254, 2.54, 1.016);
    symbols.push(two_pin_symbol("RESISTOR", r));
    let mut c = vec![w(94, 0.4, (-0.508, -1.778), (-0.508, 1.778)), w(94, 0.4, (0.508, -1.778), (0.508, 1.778))];
    c.push(w(94, 0.1524, (-2.54, 0.0), (-0.508, 0.0)));
    c.push(w(94, 0.1524, (2.54, 0.0), (0.508, 0.0)));
    symbols.push(two_pin_symbol("CAPACITOR", c.clone()));
    c.extend([w(94, 0.2, (-1.9, 1.3), (-1.1, 1.3)), w(94, 0.2, (-1.5, 0.9), (-1.5, 1.7))]);
    symbols.push(two_pin_symbol("CAPACITOR-POL", c));
    let mut d = path(94, 0.254, &[(-1.27, 1.27), (1.27, 0.0), (-1.27, -1.27), (-1.27, 1.27)]);
    d.push(w(94, 0.254, (1.27, 1.27), (1.27, -1.27)));
    d.push(w(94, 0.1524, (-2.54, 0.0), (-1.27, 0.0)));
    d.push(w(94, 0.1524, (2.54, 0.0), (1.27, 0.0)));
    symbols.push(two_pin_symbol("DIODE", d.clone()));
    for x in [-0.6, 0.6] {
        d.push(w(94, 0.15, (x, -1.4), (x + 1.0, -2.6)));
        d.extend(path(94, 0.15, &[(x + 0.4, -2.45), (x + 1.0, -2.6), (x + 0.95, -2.0)]));
    }
    symbols.push(two_pin_symbol("LED", d));

    let mut chip = vec![smd("1", -0.95, 0.0, 1.0, 1.3), smd("2", 0.95, 0.0, 1.0, 1.3)];
    chip.push(w(21, 0.15, (-0.25, 0.65), (0.25, 0.65)));
    chip.push(w(21, 0.15, (-0.25, -0.65), (0.25, -0.65)));
    packages.push(package("0805", "Chip, 2.0 x 1.25 mm", chip, 1.2));
    let mut ax = vec![pad("1", -5.08, 0.0, 0.8, 1.6, "round"), pad("2", 5.08, 0.0, 0.8, 1.6, "round")];
    ax.extend(boxed(21, 0.15, 3.2, 1.2));
    ax.push(w(21, 0.15, (-4.1, 0.0), (-3.2, 0.0)));
    ax.push(w(21, 0.15, (3.2, 0.0), (4.1, 0.0)));
    packages.push(package("AXIAL-10", "Axial leads, 10.16 mm apart", ax, 1.8));
    let mut disc = vec![pad("1", -2.54, 0.0, 0.8, 1.6, "round"), pad("2", 2.54, 0.0, 0.8, 1.6, "round")];
    disc.extend(boxed(21, 0.15, 3.8, 1.4));
    packages.push(package("DISC-5", "Disc, 5.08 mm lead spacing", disc, 2.0));
    let radial = vec![
        pad("1", -1.27, 0.0, 0.8, 1.5, "square"),
        pad("2", 1.27, 0.0, 0.8, 1.5, "round"),
        Node::new("circle").with("x", "0").with("y", "0").with("radius", "3").with("width", "0.15").with("layer", "21"),
        w(21, 0.15, (-2.6, 1.2), (-1.8, 1.2)),
        w(21, 0.15, (-2.2, 0.8), (-2.2, 1.6)),
    ];
    packages.push(package("RADIAL-6", "Radial can, 6 mm, 2.54 mm lead spacing", radial, 3.6));
    let led = vec![
        pad("1", -1.27, 0.0, 0.9, 1.6, "square"),
        pad("2", 1.27, 0.0, 0.9, 1.6, "round"),
        Node::new("circle").with("x", "0").with("y", "0").with("radius", "2.9").with("width", "0.15").with("layer", "21"),
        w(21, 0.3, (2.9, -1.0), (2.9, 1.0)),
    ];
    packages.push(package("LED-5MM", "5 mm LED", led, 3.5));
    let two = || pairs(&[("1", "1"), ("2", "2")]);
    sets.push(deviceset("R", "R", "Resistor", true, "RESISTOR", &[("-0805", "0805", two()), ("-AXIAL", "AXIAL-10", two())]));
    sets.push(deviceset("C", "C", "Capacitor", true, "CAPACITOR", &[("-0805", "0805", two()), ("-DISC", "DISC-5", two())]));
    sets.push(deviceset("C-POL", "C", "Polarised capacitor, pin 1 is +", true, "CAPACITOR-POL", &[("-RADIAL", "RADIAL-6", two())]));
    sets.push(deviceset("D", "D", "Diode, pin 1 is the anode", true, "DIODE", &[("-AXIAL", "AXIAL-10", two()), ("-0805", "0805", two())]));
    sets.push(deviceset("LED", "LED", "Light emitting diode, pin 1 is the anode", true, "LED", &[("-5MM", "LED-5MM", two()), ("-0805", "0805", two())]));

    // NPN transistor.
    let mut q = vec![
        w(94, 0.4, (-0.5, -2.0), (-0.5, 2.0)),
        w(94, 0.2, (-0.5, 0.8), (2.54, 2.54)),
        w(94, 0.2, (-0.5, -0.8), (2.54, -2.54)),
    ];
    q.extend(path(94, 0.2, &[(1.0, -2.3), (2.54, -2.54), (1.8, -1.2)]));
    q.push(pin("B", -5.08, 0.0, "R0", "middle", "pas", "off"));
    q.push(pin("C", 2.54, 5.08, "R270", "short", "pas", "off"));
    q.push(pin("E", 2.54, -5.08, "R90", "short", "pas", "off"));
    q.push(text(95, 5.08, 1.0, ">NAME"));
    q.push(text(96, 5.08, -2.0, ">VALUE"));
    symbols.push(symbol("NPN", q));
    let mut to92 = vec![
        pad("1", -2.54, 0.0, 0.8, 1.5, "round"),
        pad("2", 0.0, 0.0, 0.8, 1.5, "round"),
        pad("3", 2.54, 0.0, 0.8, 1.5, "round"),
    ];
    to92.push(w(21, 0.15, (-3.4, -1.3), (3.4, -1.3)));
    to92.push(w(21, 0.15, (-3.4, -1.3), (3.4, -1.3)).with("curve", "-224"));
    packages.push(package("TO-92", "Small three-lead plastic case", to92, 3.6));
    sets.push(deviceset("NPN", "Q", "NPN transistor (E, B, C on pads 1, 2, 3)", true, "NPN", &[("-TO92", "TO-92", pairs(&[("E", "1"), ("B", "2"), ("C", "3")]))]));

    // Push button.
    let mut sw = vec![
        w(94, 0.254, (-2.54, 0.0), (-1.5, 0.0)),
        w(94, 0.254, (1.5, 0.0), (2.54, 0.0)),
        w(94, 0.254, (-1.8, 1.2), (1.8, 1.2)),
        w(94, 0.254, (0.0, 1.2), (0.0, 2.4)),
    ];
    for x in [-1.5, 1.5] {
        sw.push(Node::new("circle").withf("x", x).with("y", "0").with("radius", "0.4").with("width", "0.15").with("layer", "94"));
    }
    symbols.push(two_pin_symbol("BUTTON", sw));
    let mut tact = vec![
        pad("1", -3.25, 2.25, 1.0, 1.8, "round"),
        pad("2", 3.25, 2.25, 1.0, 1.8, "round"),
        pad("3", -3.25, -2.25, 1.0, 1.8, "round"),
        pad("4", 3.25, -2.25, 1.0, 1.8, "round"),
    ];
    tact.extend(boxed(21, 0.15, 3.0, 3.0));
    packages.push(package("TACT-6", "6 x 6 mm push button", tact, 4.0));
    sets.push(deviceset("BUTTON", "S", "Momentary push button", false, "BUTTON", &[("", "TACT-6", pairs(&[("1", "1 2"), ("2", "3 4")]))]));

    // Connectors.
    for n in [2, 3, 4, 6, 8, 10] {
        let (s, p, d) = header(n);
        symbols.push(s);
        packages.push(p);
        sets.push(d);
    }

    // A few chips.
    let p = |v: &[(&str, &str)]| pairs(v);
    let chips = [
        IcSpec {
            name: "NE555".into(),
            prefix: "IC".into(),
            description: "555 timer".into(),
            package: "DIP8".into(),
            pins: p(&[("GND", "pwr"), ("TRIG", "in"), ("OUT", "out"), ("RESET", "in"), ("CTRL", "pas"), ("THRES", "in"), ("DISCH", "oc"), ("VCC", "pwr")]),
        },
        IcSpec {
            name: "OPAMP-DUAL".into(),
            prefix: "IC".into(),
            description: "Dual op-amp, common pinout".into(),
            package: "DIP8".into(),
            pins: p(&[("OUT1", "out"), ("IN1-", "in"), ("IN1+", "in"), ("V-", "pas"), ("IN2+", "in"), ("IN2-", "in"), ("OUT2", "out"), ("V+", "pas")]),
        },
    ];
    for chip in &chips {
        let spec = PartSpec {
            name: chip.name.clone(),
            prefix: chip.prefix.clone(),
            description: chip.description.clone(),
            style: "dip".into(),
            pins: chip.pins.clone(),
            pitch: 0.0,
            row: 0.0,
            drill: 0.0,
            pad_w: 0.0,
            pad_h: 0.0,
        };
        if let Ok(pkg) = footprint(&spec, &chip.package) {
            if !packages.iter().any(|x: &Node| x.s("name") == chip.package) {
                packages.push(pkg);
            }
        }
        symbols.push(ic_symbol(&chip.name, &chip.pins));
        let conns = unique_names(&chip.pins).into_iter().enumerate().map(|(i, p)| (p, (i + 1).to_string())).collect();
        sets.push(deviceset(&chip.name, &chip.prefix, &chip.description, false, &chip.name, &[("", &chip.package, conns)]));
    }

    // Supply symbols: the pin name is the net name.
    for (name, up) in [("GND", false), ("VCC", true), ("+5V", true), ("+3V3", true), ("+12V", true)] {
        let mut s = vec![];
        if up {
            s.extend(path(94, 0.254, &[(-1.27, 0.0), (0.0, 1.9), (1.27, 0.0)]));
            s.push(pin(name, 0.0, -2.54, "R90", "short", "sup", "off"));
            s.push(text(96, -1.9, 2.5, ">VALUE"));
        } else {
            s.push(w(94, 0.4, (-1.9, 0.0), (1.9, 0.0)));
            s.push(pin(name, 0.0, 2.54, "R270", "short", "sup", "off"));
            s.push(text(96, -1.9, -2.2, ">VALUE"));
        }
        symbols.push(symbol(name, s));
        sets.push(deviceset(name, "", &format!("Supply symbol {name}"), false, name, &[("", "", vec![])]));
    }

    // Drawing frame, A4 landscape.
    let frame = Node::new("frame")
        .with("x1", "0")
        .with("y1", "0")
        .with("x2", "266.7")
        .with("y2", "180.34")
        .with("columns", "6")
        .with("rows", "4")
        .with("layer", "94");
    symbols.push(symbol(
        "FRAME-A4",
        vec![
            frame,
            w(94, 0.2, (178.0, 3.81), (178.0, 22.0)),
            w(94, 0.2, (178.0, 22.0), (262.89, 22.0)),
            text(94, 181.0, 15.0, ">DRAWING_NAME"),
            text(94, 181.0, 7.0, "Sheet >SHEET"),
        ],
    ));
    sets.push(deviceset("FRAME-A4", "FRAME", "Drawing frame, A4 landscape", false, "FRAME-A4", &[("", "", vec![])]));

    lib.ensure("packages").children = packages;
    lib.ensure("symbols").children = symbols;
    lib.ensure("devicesets").children = sets;
    lib.clone()
}

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub lib: String,
    pub lib_name: String,
    pub deviceset: String,
    pub description: String,
    /// (variant, package)
    pub devices: Vec<(String, String)>,
}

/// The first words of a description, without markup.
pub fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                tag = true;
                out.push(' ');
            }
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    let joined = out.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(140).collect()
}

pub fn entries_of(lib: &Node, path: &str, name: &str) -> Vec<Entry> {
    lib.list("devicesets")
        .iter()
        .map(|d| Entry {
            lib: path.into(),
            lib_name: name.into(),
            deviceset: d.s("name").into(),
            description: plain(d.child("description").map(|x| x.text.as_str()).unwrap_or("")),
            devices: d.list("devices").iter().map(|v| (v.s("name").into(), v.s("package").into())).collect(),
        })
        .collect()
}

/// Lists a library file's parts without building the whole tree.
pub fn index_file(path: &Path) -> Vec<Entry> {
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let Ok(doc) = roxmltree::Document::parse_with_options(&text, opt) else { return vec![] };
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("library");
    let lib = path.to_string_lossy();
    doc.descendants()
        .filter(|n| n.has_tag_name("deviceset"))
        .map(|d| Entry {
            lib: lib.to_string(),
            lib_name: name.to_string(),
            deviceset: d.attribute("name").unwrap_or("").into(),
            description: plain(d.children().find(|c| c.has_tag_name("description")).and_then(|c| c.text()).unwrap_or("")),
            devices: d
                .descendants()
                .filter(|c| c.has_tag_name("device"))
                .map(|c| (c.attribute("name").unwrap_or("").into(), c.attribute("package").unwrap_or("").into()))
                .collect(),
        })
        .collect()
}

fn lbr_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                lbr_files(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x == "lbr") {
            out.push(p);
        }
    }
}

/// Folders of an old installation on this computer, if there is one.
pub fn old_installs(home: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut roots = vec![home.to_path_buf(), PathBuf::from("/opt")];
    for d in ["Downloads", "Documents", "Applications", "apps"] {
        roots.push(home.join(d));
    }
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() || !e.file_name().to_string_lossy().to_lowercase().contains("eagle") {
                continue;
            }
            let mut candidates = vec![p.clone()];
            if let Ok(inner) = std::fs::read_dir(&p) {
                candidates.extend(inner.flatten().map(|e| e.path()));
            }
            out.extend(candidates.into_iter().filter(|c| c.join("cache/lbr").is_dir() || c.join("examples/projects").is_dir()));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Every library file in the given folders (first copy of a name wins).
pub fn find_libraries(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut all = vec![];
    for f in folders {
        let mut here = vec![];
        lbr_files(f, 2, &mut here);
        here.sort();
        all.extend(here);
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|p| seen.insert(p.file_name().map(|n| n.to_os_string())));
    all
}

pub fn search<'a>(entries: &'a [Entry], query: &str, limit: usize) -> (Vec<&'a Entry>, usize) {
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut hits: Vec<(u8, &Entry)> = entries
        .iter()
        .filter_map(|e| {
            let name = e.deviceset.to_lowercase();
            let all = format!(
                "{name} {} {} {}",
                e.lib_name.to_lowercase(),
                e.description.to_lowercase(),
                e.devices.iter().map(|d| d.1.to_lowercase()).collect::<Vec<_>>().join(" ")
            );
            if !words.iter().all(|w| all.contains(w)) {
                return None;
            }
            let rank = if e.lib == BUILTIN {
                0
            } else if name == q {
                1
            } else if name.starts_with(&q) {
                2
            } else if name.contains(&q) {
                3
            } else {
                4
            };
            Some((rank, e))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0));
    let total = hits.len();
    (hits.into_iter().take(limit).map(|h| h.1).collect(), total)
}
