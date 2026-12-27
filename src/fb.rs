//! The forward and back annotation check: what differs between a schematic and
//! its board, and the ways of putting each difference right.

use crate::board;
use crate::edit::{Project, View};
use crate::geom::*;
use crate::model::*;
use crate::nets;
use crate::tools;
use crate::xml::Node;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// One difference. The order here is the order they are listed and put right.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Difference {
    /// The same part under two names.
    Renamed { part: String, element: String },
    /// In the schematic, not on the board.
    Missing { part: String },
    /// On the board with connected pads, not in the schematic.
    Extra { element: String },
    Package { part: String, sch: String, brd: String },
    Worth { part: String, sch: String, brd: String },
    /// The same connections under two names.
    Net { net: String, signal: String },
    Pad { part: String, pad: String, net: Option<String>, signal: Option<String> },
}

use Difference::*;

impl Difference {
    pub fn message(&self) -> String {
        match self {
            Renamed { part, element } => format!("{part} in the schematic looks like {element} on the board"),
            Missing { part } => format!("{part} is in the schematic but not on the board"),
            Extra { element } => format!("{element} is on the board with connected pads but is not in the schematic"),
            Package { part, sch, brd } => format!("{part} is {sch} in the schematic but {brd} on the board"),
            Worth { part, sch, brd } => format!("{part} has value “{sch}” in the schematic but “{brd}” on the board"),
            Net { net, signal } => format!("Net {net} in the schematic is called {signal} on the board"),
            Pad { part, pad, net, signal } => {
                let said = |n: &Option<String>| n.clone().unwrap_or_else(|| "nothing".into());
                format!("{part} pad {pad} connects to {} in the schematic but to {} on the board", said(net), said(signal))
            }
        }
    }
}

fn connectable(brd: &Node, element: &Node) -> bool {
    board::package(brd, element).is_some_and(|p| p.children.iter().any(|c| matches!(c.tag.as_str(), "pad" | "smd")))
}

/// Everything that differs.
pub fn check(sch: &Node, brd: &Node) -> Vec<Difference> {
    let n = netlist(sch);
    let contacts = board::contacts(brd);
    let elements: HashMap<&str, &Node> = brd.list("elements").iter().map(|e| (e.s("name"), e)).collect();
    let parts: HashSet<&str> = n.parts.values().map(|p| p.0.as_str()).collect();
    let mut wanted: HashMap<u64, BTreeMap<&str, &str>> = HashMap::new();
    for ((id, pad), net) in &n.pads {
        wanted.entry(*id).or_default().insert(pad, net);
    }
    let mut linked: HashMap<&str, BTreeMap<&str, &str>> = HashMap::new();
    for ((element, pad), signal) in &contacts {
        linked.entry(element).or_default().insert(pad, signal);
    }
    let mut out = vec![];

    // A part missing here and an element spare there may be one renamed.
    let missing: Vec<(u64, &(String, String, String, String, String))> =
        n.parts.iter().filter(|(_, p)| !elements.contains_key(p.0.as_str())).map(|(id, p)| (*id, p)).collect();
    let spare: Vec<&Node> = brd.list("elements").iter().filter(|e| !parts.contains(e.s("name"))).collect();
    let same = |id: u64, p: &(String, String, String, String, String), e: &Node| {
        e.s("package") == p.4
            && e.s("value") == p.1
            && wanted.get(&id).cloned().unwrap_or_default() == linked.get(e.s("name")).cloned().unwrap_or_default()
    };
    let mut renamed: HashSet<&str> = HashSet::new();
    for &(id, p) in &missing {
        let mut like = spare.iter().filter(|e| same(id, p, e));
        let (Some(e), None) = (like.next(), like.next()) else { continue };
        if missing.iter().filter(|(other, q)| same(*other, q, e)).count() != 1 {
            continue;
        }
        renamed.insert(p.0.as_str());
        renamed.insert(e.s("name"));
        out.push(Renamed { part: p.0.clone(), element: e.s("name").into() });
    }
    for &(_, p) in &missing {
        if !renamed.contains(p.0.as_str()) {
            out.push(Missing { part: p.0.clone() });
        }
    }
    // As in the original, a spare element is let be while nothing connects to it.
    for e in &spare {
        let name = e.s("name");
        if !renamed.contains(name) && linked.contains_key(name) && connectable(brd, e) {
            out.push(Extra { element: name.into() });
        }
    }

    // Parts on both sides.
    let both: Vec<(u64, &(String, String, String, String, String), &Node)> =
        n.parts.iter().filter_map(|(id, p)| Some((*id, p, *elements.get(p.0.as_str())?))).collect();
    // net -> its pads and what each is on; signal -> the nets of its pads.
    let mut nets: BTreeMap<&str, Vec<(&str, &str, Option<&str>)>> = BTreeMap::new();
    let mut on_signal: HashMap<&str, BTreeSet<Option<&str>>> = HashMap::new();
    for &(id, p, e) in &both {
        if e.s("package") != p.4 {
            out.push(Package { part: p.0.clone(), sch: p.4.clone(), brd: e.s("package").into() });
        }
        if e.s("value") != p.1 {
            out.push(Worth { part: p.0.clone(), sch: p.1.clone(), brd: e.s("value").into() });
        }
        let want = wanted.get(&id);
        let have = linked.get(p.0.as_str());
        let pads: BTreeSet<&str> = want.into_iter().flatten().chain(have.into_iter().flatten()).map(|(pad, _)| *pad).collect();
        for pad in pads {
            let net = want.and_then(|w| w.get(pad)).copied();
            let signal = have.and_then(|h| h.get(pad)).copied();
            if let Some(signal) = signal {
                on_signal.entry(signal).or_default().insert(net);
            }
            match net {
                Some(net) => nets.entry(net).or_default().push((p.0.as_str(), pad, signal)),
                None => out.push(Pad { part: p.0.clone(), pad: pad.into(), net: None, signal: signal.map(str::to_string) }),
            }
        }
    }
    for (net, pads) in &nets {
        let first = pads[0].2;
        let elsewhere = first.filter(|s| {
            s != net && pads.iter().all(|p| p.2 == first) && on_signal.get(s).is_some_and(|from| from.len() == 1)
        });
        if let Some(signal) = elsewhere {
            out.push(Net { net: (*net).into(), signal: signal.into() });
            continue;
        }
        for (part, pad, signal) in pads {
            if *signal != Some(*net) {
                out.push(Pad { part: (*part).into(), pad: (*pad).into(), net: Some((*net).into()), signal: signal.map(str::to_string) });
            }
        }
    }
    out.sort();
    out
}

// ---------- what can be done ----------

fn part<'a>(sch: &'a Node, name: &str) -> Result<&'a Node, String> {
    sch.named("parts", name).ok_or_else(|| format!("{name} is no longer in the schematic"))
}

fn part_mut<'a>(sch: &'a mut Node, name: &str) -> Option<&'a mut Node> {
    sch.child_mut("parts")?.children.iter_mut().find(|p| p.s("name") == name)
}

fn element_mut<'a>(brd: &'a mut Node, name: &str) -> Option<&'a mut Node> {
    brd.child_mut("elements")?.children.iter_mut().find(|e| e.s("name") == name)
}

/// The device of a part's own kind that has this package, if there is one.
fn device_for(sch: &Node, name: &str, package: &str) -> Option<String> {
    let info = PartInfo::of(sch, part(sch, name).ok()?)?;
    let found = info.deviceset.list("devices").iter().find(|d| d.s("package") == package)?;
    Some(found.s("name").to_string())
}

/// Whether a part takes a value of its own.
fn takes_value(sch: &Node, name: &str) -> bool {
    let Some(part) = sch.named("parts", name) else { return false };
    part.get("value").is_some() || PartInfo::of(sch, part).is_some_and(|i| i.deviceset.s("uservalue") == "yes")
}

/// Names that supply pins give to nets; those cannot be renamed by hand.
fn supply_names(sch: &Node) -> HashSet<String> {
    let mut out = HashSet::new();
    for p in sch.list("parts") {
        let Some(info) = PartInfo::of(sch, p) else { continue };
        for gate in info.deviceset.list("gates") {
            let pins = info.symbol(gate.s("name")).into_iter().flat_map(|s| &s.children);
            for pin in pins.filter(|c| c.tag == "pin" && matches!(c.s("direction"), "sup" | "pwr")) {
                out.insert(pin_label(pin.s("name")).to_string());
            }
        }
    }
    out
}

fn sheet_nets(sch: &Node) -> impl Iterator<Item = &Node> {
    sch.list("sheets").iter().flat_map(|s| s.list("nets"))
}

/// The pin behind a pad, where its gate is placed: (sheet, gate, pin name,
/// point, the direction leading away from the symbol).
fn pin_of(sch: &Node, name: &str, pad: &str) -> Option<(usize, String, String, Pt, Pt)> {
    let info = PartInfo::of(sch, sch.named("parts", name)?)?;
    sch.list("sheets").iter().enumerate().find_map(|(i, sheet)| {
        let pin = sheet_pins(sch, sheet)
            .into_iter()
            .find(|p| p.part == name && info.pads(&p.gate, p.pin.s("name")).iter().any(|x| x == pad))?;
        let instance = sheet.list("instances").iter().find(|x| x.id == pin.instance)?;
        let away = crate::blocks::away(instance, pin.pin);
        Some((i, pin.gate.clone(), pin.pin.s("name").to_string(), pin.at, away))
    })
}

/// The ways to settle a difference, as (way, what the button says). "sch" takes
/// the schematic's word and "brd" the board's.
pub fn ways(sch: &Node, what: &Difference) -> Vec<(&'static str, String)> {
    match what {
        Renamed { part, element } => vec![("sch", format!("Call it {part} on the board")), ("brd", format!("Call it {element} in the schematic"))],
        Missing { .. } => vec![("sch", "Add it to the board".into()), ("brd", "Delete it from the schematic".into())],
        Extra { .. } => vec![("sch", "Disconnect its pads".into()), ("remove", "Remove it from the board".into())],
        Package { part, sch: a, brd: b } => {
            let mut out = vec![("sch", format!("Use {a} on the board"))];
            if device_for(sch, part, b).is_some() {
                out.push(("brd", format!("Use {b} in the schematic")));
            }
            out
        }
        Worth { part, sch: a, brd: b } => {
            let mut out = vec![("sch", format!("Set “{a}” on the board"))];
            if takes_value(sch, part) {
                out.push(("brd", format!("Set “{b}” in the schematic")));
            }
            out
        }
        Net { net, signal } => {
            let mut out = vec![("sch", format!("Call it {net} on the board"))];
            // Renaming onto a net that exists would join the two.
            let supplies = supply_names(sch);
            if !supplies.contains(net) && !supplies.contains(signal) && !sheet_nets(sch).any(|n| n.s("name") == signal) {
                out.push(("brd", format!("Call it {signal} in the schematic")));
            }
            out
        }
        Pad { part, pad, net, signal } => {
            let mut out = vec![(
                "sch",
                match net {
                    Some(n) => format!("Connect it to {n} on the board"),
                    None => "Disconnect it on the board".into(),
                },
            )];
            if let (None, Some(s)) = (net, signal) {
                if pin_of(sch, part, pad).is_some() {
                    out.push(("brd", format!("Wire the pin to {s} in the schematic")));
                }
            }
            out
        }
    }
}

// ---------- doing it ----------

fn drop_contacts(brd: &mut Node, element: &str, pad: Option<&str>) {
    let Some(signals) = brd.child_mut("signals") else { return };
    for s in &mut signals.children {
        s.children.retain(|c| !(c.tag == "contactref" && c.s("element") == element && pad.is_none_or(|p| c.s("pad") == p)));
    }
    signals.children.retain(|s| !s.children.is_empty());
}

fn connect(brd: &mut Node, signal: &str, element: &str, pad: &str) {
    nets::signal_mut(brd, signal).children.insert(0, Node::new("contactref").with("element", element).with("pad", pad));
}

/// Connects a part's element the way the schematic has its pins.
fn connect_all(sch: &Node, brd: &mut Node, name: &str) {
    let n = netlist(sch);
    let Some((id, _)) = n.parts.iter().find(|(_, p)| p.0 == name) else { return };
    for ((_, pad), net) in n.pads.iter().filter(|(k, _)| k.0 == *id) {
        connect(brd, net, name, pad);
    }
}

fn rename_signal(brd: &mut Node, from: &str, to: &str) {
    let Some(signals) = brd.child_mut("signals") else { return };
    for s in signals.children.iter_mut().filter(|s| s.s("name") == from) {
        s.set("name", to);
    }
    nets::merge_named(&mut signals.children);
}

fn delete_part(sch: &mut Node, brd: &mut Node, name: &str) {
    let before = netlist(sch);
    if let Some(parts) = sch.child_mut("parts") {
        parts.children.retain(|p| p.s("name") != name);
    }
    let mut touched = vec![];
    if let Some(sheets) = sch.child_mut("sheets") {
        for (i, sheet) in sheets.children.iter_mut().enumerate() {
            if !sheet.list("instances").iter().any(|x| x.s("part") == name) {
                continue;
            }
            touched.push(i);
            sheet.ensure("instances").children.retain(|x| x.s("part") != name);
            if let Some(ns) = sheet.child_mut("nets") {
                for segment in ns.children.iter_mut().flat_map(|n| &mut n.children) {
                    segment.children.retain(|c| !(c.tag == "pinref" && c.s("part") == name));
                }
                for n in &mut ns.children {
                    n.children.retain(|s| !s.children.is_empty());
                }
                ns.children.retain(|n| !n.children.is_empty());
            }
        }
    }
    for i in touched {
        nets::rebuild(sch, i);
    }
    let after = netlist(sch);
    nets::annotate(brd, sch, &before, &after);
}

/// Settles one difference. One that no longer holds is left alone.
fn apply(sch: &mut Node, brd: &mut Node, what: &Difference, way: &str) -> Result<(), String> {
    match (what, way) {
        (Renamed { part, element }, "sch") => {
            if let Some(e) = element_mut(brd, element) {
                e.set("name", part);
                for c in brd.child_mut("signals").into_iter().flat_map(|s| &mut s.children).flat_map(|s| &mut s.children) {
                    if c.tag == "contactref" && c.s("element") == element {
                        c.set("element", part);
                    }
                }
            }
        }
        (Renamed { part, element }, "brd") => {
            if sch.named("parts", element).is_some() {
                return Err(format!("The name {element} is already used in the schematic"));
            }
            crate::edit::rename_part(sch, part, element);
        }
        (Missing { part: name }, "sch") => {
            let n = netlist(sch);
            let p = n.parts.values().find(|p| &p.0 == name).ok_or("That part is no longer in the schematic")?;
            if brd.named("elements", name).is_none() {
                nets::add_element(brd, sch, &p.0, &p.1, &p.2, &p.3, &p.4);
                drop_contacts(brd, name, None);
                connect_all(sch, brd, name);
            }
        }
        (Missing { part }, "brd") => delete_part(sch, brd, part),
        (Extra { element }, "sch") => drop_contacts(brd, element, None),
        (Extra { element }, "remove") => {
            drop_contacts(brd, element, None);
            if let Some(es) = brd.child_mut("elements") {
                es.children.retain(|e| e.s("name") != element);
            }
        }
        (Package { part: name, .. }, "sch") => {
            let p = part(sch, name)?.clone();
            let info = PartInfo::of(sch, &p).ok_or("That part has lost its library")?;
            nets::swap_package(brd, sch, name, p.s("library"), p.s("library_urn"), info.package_name());
            drop_contacts(brd, name, None);
            connect_all(sch, brd, name);
        }
        (Package { part: name, brd: package, .. }, "brd") => {
            let device = device_for(sch, name, package).ok_or("The part has no version with that package")?;
            if let Some(p) = part_mut(sch, name) {
                p.set("device", device);
                p.attrs.retain(|a| a.0 != "package3d_urn");
            }
        }
        (Worth { part, sch: value, .. }, "sch") => {
            if let Some(e) = element_mut(brd, part) {
                e.set("value", value);
            }
        }
        (Worth { part, brd: value, .. }, "brd") => {
            if let Some(p) = part_mut(sch, part) {
                p.set("value", value);
            }
        }
        (Net { net, signal }, "sch") => {
            let there = |name: &str| brd.list("signals").iter().any(|s| s.s("name") == name);
            if there(signal) {
                // Where the wanted name is on copper that belongs to another
                // net, the two signals trade names instead of being joined.
                let wanted = netlist(sch);
                let by_pad: HashMap<(&str, &str), &str> = wanted
                    .pads
                    .iter()
                    .filter_map(|((id, pad), n)| Some(((wanted.parts.get(id)?.0.as_str(), pad.as_str()), n.as_str())))
                    .collect();
                let foreign = brd.list("signals").iter().filter(|s| s.s("name") == net).flat_map(|s| &s.children).any(|c| {
                    c.tag == "contactref" && by_pad.get(&(c.s("element"), c.s("pad"))) != Some(&net.as_str())
                });
                if foreign {
                    let aside = "$trading$";
                    rename_signal(brd, net, aside);
                    rename_signal(brd, signal, net);
                    rename_signal(brd, aside, signal);
                } else {
                    rename_signal(brd, signal, net);
                }
            }
        }
        (Net { net, signal }, "brd") => {
            if let Some(sheets) = sch.child_mut("sheets") {
                for ns in sheets.children.iter_mut().filter_map(|s| s.child_mut("nets")) {
                    for n in ns.children.iter_mut().filter(|n| n.s("name") == net) {
                        n.set("name", signal);
                    }
                    nets::merge_named(&mut ns.children);
                }
            }
        }
        (Pad { part, pad, net, .. }, "sch") => {
            drop_contacts(brd, part, Some(pad));
            if let Some(net) = net {
                connect(brd, net, part, pad);
            }
        }
        (Pad { part, pad, net: None, signal: Some(signal) }, "brd") => {
            let (sheet, gate, pin, at, away) = pin_of(sch, part, pad).ok_or("Place that gate on the schematic first")?;
            let end = (at.0 + away.0 * 5.08, at.1 + away.1 * 5.08);
            let stub = crate::extra::stub(signal, part, &gate, &pin, at, end, away);
            let ns = sch.child_mut("sheets").and_then(|s| s.children.get_mut(sheet)).ok_or("No such sheet")?.ensure("nets");
            ns.children.push(stub);
            nets::merge_named(&mut ns.children);
            nets::rebuild(sch, sheet);
        }
        _ => return Err("That cannot be settled that way".into()),
    }
    Ok(())
}

fn files(p: &mut Project) -> Result<(&mut Node, &mut Node), String> {
    let Project { sch, brd, .. } = p;
    match (sch, brd) {
        (Some(s), Some(b)) => Ok((s.body_mut(), b.body_mut())),
        _ => Err("Open a schematic together with its board".into()),
    }
}

fn now(p: &Project) -> Result<Vec<Difference>, String> {
    Ok(check(p.doc(View::Sch)?.body(), p.doc(View::Brd)?.body()))
}

/// Settles the difference called `key` as one undo step.
pub fn fix(p: &mut Project, key: &str, way: &str) -> Result<(), String> {
    let what = now(p)?.into_iter().find(|d| format!("{d:?}") == key).ok_or("That difference is already gone")?;
    p.change_both(|p| {
        let (sch, brd) = files(p)?;
        apply(sch, brd, &what, way)
    })
}

/// Takes one side's word for every difference. Gives the number still left.
pub fn fix_all(p: &mut Project, way: &str) -> Result<usize, String> {
    if now(p)?.is_empty() {
        return Ok(0);
    }
    tools::as_one(p, |p| {
        p.change_both(|p| {
            let (sch, brd) = files(p)?;
            // Settling one can uncover another, so it goes round a few times.
            for _ in 0..6 {
                let found = check(sch, brd);
                let mut did = false;
                for what in &found {
                    if ways(sch, what).iter().any(|w| w.0 == way) && apply(sch, brd, what, way).is_ok() {
                        did = true;
                    }
                }
                if !did {
                    break;
                }
            }
            Ok(())
        })
    })?;
    Ok(now(p)?.len())
}

/// The list for the window, with where each one is.
pub fn report(p: &Project) -> Value {
    let (Some(sch), Some(brd)) = (&p.sch, &p.brd) else { return json!({"ready": false, "differences": []}) };
    let (sch, brd) = (sch.body(), brd.body());
    let found = check(sch, brd);
    let count = found.len();
    let list: Vec<Value> = found
        .iter()
        .take(300)
        .map(|what| {
            let (part, element) = match what {
                Renamed { part, element } => (Some(part), Some(element)),
                Extra { element } => (None, Some(element)),
                Missing { part } => (Some(part), None),
                Package { part, .. } | Worth { part, .. } | Pad { part, .. } => (Some(part), Some(part)),
                Net { .. } => (None, None),
            };
            let on_sheet = |name: &String| {
                sch.list("sheets").iter().enumerate().find_map(|(i, s)| {
                    s.list("instances").iter().find(|x| x.s("part") == name).map(|x| json!({"sheet": i, "x": x.f("x"), "y": x.f("y")}))
                })
            };
            let net_on_sheet = |name: &str| {
                sch.list("sheets").iter().enumerate().find_map(|(i, s)| {
                    let w = s.list("nets").iter().find(|n| n.s("name") == name)?.children.iter().flat_map(|g| &g.children).find(|c| c.tag == "wire")?;
                    Some(json!({"sheet": i, "x": ends(w).0 .0, "y": ends(w).0 .1}))
                })
            };
            let on_board = |name: &String| brd.named("elements", name).map(|e| json!({"x": e.f("x"), "y": e.f("y")}));
            let (at_sch, at_brd) = match what {
                Net { net, signal } => (
                    net_on_sheet(net),
                    brd.named("signals", signal).and_then(|s| s.children.iter().find(|c| c.tag == "wire")).map(|w| json!({"x": ends(w).0 .0, "y": ends(w).0 .1})),
                ),
                _ => (part.and_then(on_sheet), element.and_then(on_board)),
            };
            let ways: Vec<Value> = ways(sch, what).into_iter().map(|(way, label)| json!({"way": way, "label": label})).collect();
            json!({"key": format!("{what:?}"), "message": what.message(), "ways": ways, "sch": at_sch, "brd": at_brd})
        })
        .collect();
    json!({"ready": true, "count": count, "differences": list})
}
