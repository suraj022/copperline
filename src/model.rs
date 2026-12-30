//! Documents (schematic, board, library) and the lookups between parts,
//! devices, symbols and packages. Numbers here follow app/MECHANICS.md.

use crate::geom::{Place, Pt};
use crate::xml::Node;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

/// How many earlier copies a save keeps; the settings page changes it.
pub static BACKUPS: AtomicU8 = AtomicU8::new(9);

pub const NET_WIDTH: f64 = 0.1524;
pub const BUS_WIDTH: f64 = 0.762;
pub const SCH_GRID: f64 = 2.54;
pub const BRD_GRID: f64 = 1.27;
/// The original's defaults, as the person who used it gave them.
pub const TRACK_WIDTH: f64 = 0.1524;
pub const VIA_DRILL: f64 = 0.3;
/// Side of a new board's square outline; it can be made larger.
pub const BOARD_SIZE: f64 = 100.0;
/// Diameter of a junction dot, and the height of pin names and numbers.
pub const JUNCTION_SIZE: f64 = 0.6;
pub const PIN_LETTERING: f64 = 0.6;
pub const FILE_VERSION: &str = "9.6.2";

#[derive(Debug, Clone)]
pub struct Doc {
    pub root: Node,
    pub path: Option<PathBuf>,
}

impl Doc {
    pub fn load(path: &Path) -> Result<Doc, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
        if !bytes.starts_with(b"<?xml") && !bytes.starts_with(b"<eagle") {
            return Err("This file is in the old binary format (before version 6), which isn't supported.".into());
        }
        let text = String::from_utf8_lossy(&bytes);
        let root = Node::parse(&text).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
        if root.tag != "eagle" || root.child("drawing").is_none() {
            return Err("That is not a schematic, board or library file.".into());
        }
        Ok(Doc { root, path: Some(path.to_path_buf()) })
    }

    pub fn drawing(&self) -> &Node {
        self.root.child("drawing").expect("drawing")
    }
    pub fn drawing_mut(&mut self) -> &mut Node {
        self.root.child_mut("drawing").expect("drawing")
    }
    /// The <schematic>, <board> or <library> element.
    pub fn body(&self) -> &Node {
        let d = self.drawing();
        d.child("schematic").or_else(|| d.child("board")).or_else(|| d.child("library")).expect("body")
    }
    pub fn body_mut(&mut self) -> &mut Node {
        let d = self.drawing_mut();
        let i = d
            .children
            .iter()
            .position(|c| matches!(c.tag.as_str(), "schematic" | "board" | "library"))
            .expect("body");
        &mut d.children[i]
    }
    pub fn layers(&self) -> &[Node] {
        self.drawing().list("layers")
    }

    /// Writes the file, keeping earlier ones as `name.s#1` (the newest) to
    /// `name.s#9`, and `.b#` or `.l#` for boards and libraries.
    pub fn save(&self) -> Result<(), String> {
        self.save_keeping(BACKUPS.load(Ordering::Relaxed))
    }

    pub fn save_keeping(&self, copies: u8) -> Result<(), String> {
        let path = self.path.as_ref().ok_or("No file name yet")?;
        if path.exists() && copies > 0 {
            let failed = |e: std::io::Error| format!("Couldn't back up: {e}");
            let copy = |n: u8| path.with_extension(format!("{}#{n}", backup_letter(path)));
            for n in (1..copies).rev() {
                if copy(n).exists() {
                    std::fs::rename(copy(n), copy(n + 1)).map_err(failed)?;
                }
            }
            std::fs::copy(path, copy(1)).map_err(failed)?;
        }
        let tmp = path.with_extension("tmp-save");
        std::fs::write(&tmp, self.root.to_document()).map_err(|e| format!("Couldn't save: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("Couldn't save: {e}"))
    }

    /// A safety copy of unsaved work beside the file, as `name.s##`; the file
    /// itself is left alone. None for a drawing that has never been saved.
    pub fn save_aside(&self) -> Result<Option<PathBuf>, String> {
        let Some(path) = &self.path else { return Ok(None) };
        let aside = path.with_extension(format!("{}##", backup_letter(path)));
        std::fs::write(&aside, self.root.to_document()).map_err(|e| format!("Couldn't keep a safety copy: {e}"))?;
        Ok(Some(aside))
    }
}

fn backup_letter(path: &Path) -> char {
    match path.extension().and_then(|e| e.to_str()) {
        Some("sch") => 's',
        Some("brd") => 'b',
        _ => 'l',
    }
}

// (number, name, colour index, fill pattern, visible)
const LAYERS: &[(u16, &str, u8, u8, bool)] = &[
    (1, "Top", 4, 1, true), (16, "Bottom", 1, 1, true), (17, "Pads", 2, 1, true), (18, "Vias", 2, 1, true),
    (19, "Unrouted", 6, 1, true), (20, "Dimension", 24, 1, true), (21, "tPlace", 7, 1, true),
    (22, "bPlace", 7, 1, true), (23, "tOrigins", 15, 1, true), (24, "bOrigins", 15, 1, true),
    (25, "tNames", 7, 1, true), (26, "bNames", 7, 1, true), (27, "tValues", 7, 1, true),
    (28, "bValues", 7, 1, true), (29, "tStop", 7, 3, false), (30, "bStop", 7, 6, false),
    (31, "tCream", 7, 4, false), (32, "bCream", 7, 5, false), (33, "tFinish", 6, 3, false),
    (34, "bFinish", 6, 6, false), (35, "tGlue", 7, 4, false), (36, "bGlue", 7, 5, false),
    (37, "tTest", 7, 1, false), (38, "bTest", 7, 1, false), (39, "tKeepout", 4, 11, true),
    (40, "bKeepout", 1, 11, true), (41, "tRestrict", 4, 10, true), (42, "bRestrict", 1, 10, true),
    (43, "vRestrict", 2, 10, true), (44, "Drills", 7, 1, false), (45, "Holes", 7, 1, false),
    (46, "Milling", 3, 1, false), (47, "Measures", 7, 1, true), (48, "Document", 7, 1, true),
    (49, "Reference", 7, 1, false), (51, "tDocu", 7, 1, true), (52, "bDocu", 7, 1, false),
    (91, "Nets", 2, 1, true), (92, "Busses", 1, 1, true), (93, "Pins", 2, 1, false),
    (94, "Symbols", 4, 1, true), (95, "Names", 7, 1, true), (96, "Values", 7, 1, true),
    (97, "Info", 7, 1, true), (98, "Guide", 6, 1, true),
];

/// Built-in design rules (the values of the original's default rules file).
pub const DEFAULT_RULES: &[(&str, &str)] = &[
    ("layerSetup", "(1*16)"),
    ("mdWireWire", "6mil"), ("mdWirePad", "6mil"), ("mdWireVia", "6mil"), ("mdPadPad", "6mil"),
    ("mdPadVia", "6mil"), ("mdViaVia", "6mil"), ("mdSmdPad", "6mil"), ("mdSmdVia", "6mil"),
    ("mdSmdSmd", "6mil"), ("mdCopperDimension", "40mil"), ("mdDrill", "6mil"),
    ("msWidth", "6mil"), ("msDrill", "0.35mm"),
    ("rvPadTop", "0.25"), ("rvPadInner", "0.25"), ("rvPadBottom", "0.25"), ("rvViaOuter", "0.25"),
    ("rvViaInner", "0.25"), ("rlMinPadTop", "10mil"), ("rlMaxPadTop", "20mil"),
    ("rlMinPadBottom", "10mil"), ("rlMaxPadBottom", "20mil"), ("rlMinViaOuter", "8mil"),
    ("rlMaxViaOuter", "20mil"), ("psElongationLong", "100"), ("psElongationOffset", "100"),
    ("mlMinStopFrame", "4mil"), ("mlMaxStopFrame", "4mil"), ("mvStopFrame", "1.0"),
    ("mlMinCreamFrame", "0mil"), ("mlViaStopLimit", "0mil"), ("slThermalIsolate", "10mil"),
    ("slThermalsForVias", "0"),
];

/// A length such as "6mil", "0.35mm" or "0.1inch", in millimetres.
pub fn length(s: &str) -> Option<f64> {
    let s = s.trim();
    let (n, k) = if let Some(v) = s.strip_suffix("mil") {
        (v, 0.0254)
    } else if let Some(v) = s.strip_suffix("mm") {
        (v, 1.0)
    } else if let Some(v) = s.strip_suffix("mic") {
        (v, 0.001)
    } else if let Some(v) = s.strip_suffix("inch") {
        (v, 25.4)
    } else if let Some(v) = s.strip_suffix("in") {
        (v, 25.4)
    } else {
        (s, 1.0)
    };
    n.trim().parse::<f64>().ok().map(|v| v * k)
}

#[derive(Debug, Clone)]
pub struct Rules {
    map: HashMap<String, String>,
}

impl Rules {
    pub fn of(board: Option<&Node>) -> Rules {
        let mut map: HashMap<String, String> =
            DEFAULT_RULES.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        if let Some(r) = board.and_then(|b| b.child("designrules")) {
            for p in r.children.iter().filter(|c| c.tag == "param") {
                map.insert(p.s("name").to_string(), p.s("value").to_string());
            }
        }
        Rules { map }
    }
    pub fn len(&self, k: &str) -> f64 {
        self.map.get(k).and_then(|v| length(v)).unwrap_or(0.0)
    }
    pub fn num(&self, k: &str) -> f64 {
        self.map.get(k).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
    }
    /// Copper ring around a drill: a share of the drill, kept within limits.
    fn ring(&self, drill: f64, what: &str, share: &str) -> f64 {
        let lo = self.len(&format!("rlMin{what}"));
        let hi = self.len(&format!("rlMax{what}")).max(lo);
        (drill * self.num(share)).clamp(lo, hi)
    }
    pub fn pad_diameter(&self, pad: &Node) -> f64 {
        let drill = pad.f("drill");
        (drill + 2.0 * self.ring(drill, "PadTop", "rvPadTop")).max(pad.f("diameter"))
    }
    pub fn via_diameter(&self, via: &Node) -> f64 {
        let drill = via.f("drill");
        (drill + 2.0 * self.ring(drill, "ViaOuter", "rvViaOuter")).max(via.f("diameter"))
    }
    pub fn stop_frame(&self, size: f64) -> f64 {
        let lo = self.len("mlMinStopFrame");
        let hi = self.len("mlMaxStopFrame").max(lo);
        (size * self.num("mvStopFrame")).clamp(lo, hi)
    }
    pub fn text(&self, k: &str) -> &str {
        self.map.get(k).map(|v| v.as_str()).unwrap_or("")
    }
    /// How round an SMD pad's corners are: 0 square, 1 fully round ends.
    /// The board's share (`srRoundness`, within its two radius limits) only
    /// makes a pad rounder than its part drew it, unless the board asks for
    /// exactly that share on every pad.
    pub fn smd_roundness(&self, smd: &Node) -> f64 {
        let own = (smd.f("roundness") / 100.0).clamp(0.0, 1.0);
        let share = self.num("srRoundness").clamp(0.0, 1.0);
        if self.text("srExactRoundness") == "yes" {
            return share;
        }
        let half = smd.f("dx").min(smd.f("dy")) / 2.0;
        if share <= 0.0 || half <= 0.0 {
            return own;
        }
        let (lo, hi) = (self.len("srMinRoundness"), self.len("srMaxRoundness"));
        let mut radius = (share * half).max(lo);
        if hi > 0.0 {
            radius = radius.min(hi.max(lo));
        }
        own.max((radius / half).min(1.0))
    }
    pub fn two_layers(&self) -> bool {
        self.map.get("layerSetup").map(|s| s.contains("16")).unwrap_or(true)
    }
}

fn base_drawing(grid_dist: &str, unit: &str) -> Node {
    let mut layers = Node::new("layers");
    for (n, name, color, fill, vis) in LAYERS {
        layers.children.push(
            Node::new("layer")
                .with("number", n)
                .with("name", name)
                .with("color", color)
                .with("fill", fill)
                .with("visible", if *vis { "yes" } else { "no" })
                .with("active", "yes"),
        );
    }
    Node::new("drawing")
        .child_node(Node::new("settings").child_node(Node::new("setting").with("alwaysvectorfont", "no")))
        .child_node(
            Node::new("grid")
                .with("distance", grid_dist)
                .with("unitdist", unit)
                .with("unit", unit)
                .with("style", "lines")
                .with("multiple", "1")
                .with("display", "yes")
                .with("altdistance", "0.01")
                .with("altunitdist", "inch")
                .with("altunit", "inch"),
        )
        .child_node(layers)
}

fn wrap(drawing: Node) -> Doc {
    Doc { root: Node::new("eagle").with("version", FILE_VERSION).child_node(drawing), path: None }
}

fn default_classes() -> Node {
    Node::new("classes").child_node(
        Node::new("class").with("number", "0").with("name", "default").with("width", "0").with("drill", "0"),
    )
}

pub fn new_schematic() -> Doc {
    let mut s = Node::new("schematic").with("xreflabel", "%F%N/%S.%C%R").with("xrefpart", "/%S.%C%R");
    for t in ["libraries", "attributes", "variantdefs"] {
        s.ensure(t);
    }
    s.children.push(default_classes());
    s.ensure("parts");
    s.ensure("sheets").children.push(new_sheet());
    wrap(base_drawing("0.1", "inch").child_node(s))
}

pub fn new_sheet() -> Node {
    let mut sh = Node::new("sheet");
    for t in ["plain", "instances", "busses", "nets"] {
        sh.ensure(t);
    }
    sh
}

pub fn new_board(width: f64, height: f64) -> Doc {
    let mut b = Node::new("board");
    let plain = b.ensure("plain");
    let c = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)];
    for i in 0..4 {
        let (a, z) = (c[i], c[(i + 1) % 4]);
        plain.children.push(wire(a, z, 0.0, 20));
    }
    for t in ["libraries", "attributes", "variantdefs"] {
        b.ensure(t);
    }
    b.children.push(default_classes());
    let mut rules = Node::new("designrules").with("name", "default");
    for (k, v) in DEFAULT_RULES {
        rules.children.push(Node::new("param").with("name", k).with("value", v));
    }
    b.children.push(rules);
    b.ensure("elements");
    b.ensure("signals");
    wrap(base_drawing("0.05", "inch").child_node(b))
}

/// Sets a drawing's grid, in millimetres.
pub fn set_grid(doc: &mut Doc, mm: f64) {
    if let Some(g) = doc.drawing_mut().child_mut("grid") {
        g.setf("distance", mm);
        g.set("unitdist", "mm");
        g.set("unit", "mm");
    }
}

pub fn new_library() -> Doc {
    let mut l = Node::new("library");
    for t in ["packages", "symbols", "devicesets"] {
        l.ensure(t);
    }
    wrap(base_drawing("0.1", "inch").child_node(l))
}

pub fn wire(a: Pt, b: Pt, width: f64, layer: u16) -> Node {
    Node::new("wire")
        .withf("x1", a.0)
        .withf("y1", a.1)
        .withf("x2", b.0)
        .withf("y2", b.1)
        .withf("width", width)
        .with("layer", layer)
}

pub fn ends(w: &Node) -> (Pt, Pt) {
    ((w.f("x1"), w.f("y1")), (w.f("x2"), w.f("y2")))
}

pub fn place_of(n: &Node) -> Place {
    Place::new(n.f("x"), n.f("y"), n.s("rot"))
}

/// The library embedded in a schematic or board that a part refers to.
pub fn lib<'a>(body: &'a Node, name: &str, urn: &str) -> Option<&'a Node> {
    let libs = body.list("libraries");
    libs.iter()
        .find(|l| l.s("name") == name && l.s("urn") == urn)
        .or_else(|| libs.iter().find(|l| l.s("name") == name))
}

pub struct PartInfo<'a> {
    pub part: &'a Node,
    pub lib: &'a Node,
    pub deviceset: &'a Node,
    pub device: Option<&'a Node>,
}

impl<'a> PartInfo<'a> {
    pub fn of(sch: &'a Node, part: &'a Node) -> Option<PartInfo<'a>> {
        let lib = lib(sch, part.s("library"), part.s("library_urn"))?;
        let deviceset = lib.named("devicesets", part.s("deviceset"))?;
        let device = deviceset.list("devices").iter().find(|d| d.s("name") == part.s("device"));
        Some(PartInfo { part, lib, deviceset, device })
    }
    pub fn gate(&self, name: &str) -> Option<&'a Node> {
        self.deviceset.named("gates", name)
    }
    pub fn symbol(&self, gate: &str) -> Option<&'a Node> {
        self.lib.named("symbols", self.gate(gate)?.s("symbol"))
    }
    pub fn package_name(&self) -> &'a str {
        self.device.map(|d| d.s("package")).unwrap_or("")
    }
    pub fn value(&self) -> String {
        if let Some(v) = self.part.get("value") {
            return v.to_string();
        }
        if self.deviceset.s("uservalue") == "yes" {
            return String::new();
        }
        let name = self.deviceset.s("name").replace('*', self.part.s("technology"));
        let dev = self.part.s("device");
        if name.contains('?') {
            name.replace('?', dev)
        } else {
            format!("{name}{dev}")
        }
    }
    /// Pads wired to a pin of one gate.
    pub fn pads(&self, gate: &str, pin: &str) -> Vec<String> {
        self.device
            .map(|d| {
                d.list("connects")
                    .iter()
                    .filter(|c| c.s("gate") == gate && c.s("pin") == pin)
                    .flat_map(|c| c.s("pad").split_whitespace().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// "GND@2" is the second pin called GND.
pub fn pin_label(name: &str) -> &str {
    name.split('@').next().unwrap_or(name)
}

pub struct PinAt<'a> {
    pub part: String,
    pub gate: String,
    pub pin: &'a Node,
    pub at: Pt,
    pub instance: u64,
}

/// Every pin placed on a sheet, at its connection point.
pub fn sheet_pins<'a>(sch: &'a Node, sheet: &'a Node) -> Vec<PinAt<'a>> {
    let parts: HashMap<&str, &Node> = sch.list("parts").iter().map(|p| (p.s("name"), p)).collect();
    let mut out = vec![];
    for i in sheet.list("instances") {
        let Some(info) = parts.get(i.s("part")).and_then(|p| PartInfo::of(sch, p)) else { continue };
        let Some(sym) = info.symbol(i.s("gate")) else { continue };
        let place = place_of(i);
        for pin in sym.children.iter().filter(|c| c.tag == "pin") {
            out.push(PinAt {
                part: i.s("part").into(),
                gate: i.s("gate").into(),
                pin,
                at: place.pt((pin.f("x"), pin.f("y"))),
                instance: i.id,
            });
        }
    }
    out
}

/// How far a module block's port reaches out from its edge.
pub const PORT_LENGTH: f64 = 5.08;

/// The connection points of the module blocks on a sheet:
/// (block id, block name, port name, point).
pub fn sheet_ports(sch: &Node, sheet: &Node) -> Vec<(u64, String, String, Pt)> {
    let mut out = vec![];
    for m in sheet.list("moduleinsts") {
        let Some(module) = sch.named("modules", m.s("module")) else { continue };
        let (hx, hy) = (module.f("dx") / 2.0, module.f("dy") / 2.0);
        let place = place_of(m);
        for port in module.list("ports") {
            let c = port.f("coord");
            let at = match port.s("side") {
                "right" => (hx + PORT_LENGTH, c),
                "top" => (c, hy + PORT_LENGTH),
                "bottom" => (c, -hy - PORT_LENGTH),
                _ => (-hx - PORT_LENGTH, c),
            };
            out.push((m.id, m.s("name").to_string(), port.s("name").to_string(), place.pt(at)));
        }
    }
    out
}

/// What the board must contain to match the schematic.
#[derive(Default)]
pub struct Netlist {
    /// part node id -> (name, value, library, urn, package)
    pub parts: BTreeMap<u64, (String, String, String, String, String)>,
    /// (part node id, pad) -> net name
    pub pads: BTreeMap<(u64, String), String>,
}

pub fn netlist(sch: &Node) -> Netlist {
    let mut out = Netlist::default();
    let mut pinnet: HashMap<(String, String, String), String> = HashMap::new();
    let mut nets: Vec<String> = vec![];
    for sheet in sch.list("sheets") {
        for net in sheet.list("nets") {
            nets.push(net.s("name").to_string());
            for seg in &net.children {
                for r in seg.children.iter().filter(|c| c.tag == "pinref") {
                    pinnet.insert(
                        (r.s("part").into(), r.s("gate").into(), r.s("pin").into()),
                        net.s("name").to_string(),
                    );
                }
            }
        }
    }
    for part in sch.list("parts") {
        let Some(info) = PartInfo::of(sch, part) else { continue };
        let package = info.package_name();
        if package.is_empty() {
            continue;
        }
        out.parts.insert(
            part.id,
            (
                part.s("name").into(),
                info.value(),
                part.s("library").into(),
                part.s("library_urn").into(),
                package.into(),
            ),
        );
        for gate in info.deviceset.list("gates") {
            let Some(sym) = info.symbol(gate.s("name")) else { continue };
            for pin in sym.children.iter().filter(|c| c.tag == "pin") {
                let k = (part.s("name").to_string(), gate.s("name").to_string(), pin.s("name").to_string());
                // Unwired power pins join the net that carries their name.
                let net = pinnet.get(&k).cloned().or_else(|| {
                    (pin.s("direction") == "pwr").then(|| pin_label(pin.s("name")).to_string())
                });
                if let Some(net) = net {
                    for pad in info.pads(gate.s("name"), pin.s("name")) {
                        out.pads.insert((part.id, pad), net.clone());
                    }
                }
            }
        }
    }
    out
}

/// The next free name with a prefix: R1, R2, ...
pub fn next_name<'a>(prefix: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let used: std::collections::HashSet<&str> = taken.collect();
    (1..).map(|i| format!("{prefix}{i}")).find(|n| !used.contains(n.as_str())).unwrap()
}
