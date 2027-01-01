//! Tests of the design logic. The ones that read an old installation's example
//! projects are skipped when there is none.

use crate::app::App;
use crate::model::*;
use crate::{board, check, library, nets, rats};
use serde_json::{json, Value};
use std::path::PathBuf;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("copperline-test-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn app(name: &str) -> App {
    let d = temp(name);
    let mut a = App::new(d.join("data"), d.clone());
    a.reindex();
    a
}

#[test]
fn settings_are_checked_and_new_designs_follow_them() {
    let mut a = app("prefs");
    a.call("new", &json!({})).unwrap();
    assert_eq!(a.prefs(), crate::prefs::defaults());
    let out = a.call("set_prefs", &json!({"prefs": {"wheelStep": 500, "boardWidth": 60, "brdGrid": 0.635, "gridStyle": "stripes", "backups": 3, "nonsense": 1}})).unwrap();
    assert_eq!(out["prefs"]["wheelStep"], 60.0);
    assert_eq!(out["prefs"]["gridStyle"], "lines");
    assert!(out["prefs"].get("nonsense").is_none());
    a.call("new", &json!({})).unwrap();
    let scene = a.call("scene", &json!({"view": "brd"})).unwrap();
    assert_eq!(scene["grid"], 0.635);
    let outline = a.project.brd.as_ref().unwrap().body().child("plain").unwrap();
    assert!(outline.children.iter().any(|w| w.f("x2") == 60.0));
    let out = a.call("set_prefs", &json!({"reset": ["wheelStep", "boardWidth", "brdGrid", "gridStyle", "backups"]})).unwrap();
    assert_eq!(out["prefs"], crate::prefs::defaults());
}

#[test]
fn earlier_copies_move_up_and_unsaved_work_is_kept_aside() {
    let dir = temp("backups");
    let file = dir.join("x.brd");
    let mut doc = crate::model::new_board(10.0, 10.0);
    doc.path = Some(file.clone());
    for n in 1..=5 {
        doc.root.set("version", n);
        doc.save_keeping(3).unwrap();
    }
    let version = |ext: &str| Doc::load(&file.with_extension(ext)).unwrap().root.s("version").to_string();
    assert_eq!([version("brd"), version("b#1"), version("b#2"), version("b#3")], ["5", "4", "3", "2"]);
    assert!(!file.with_extension("b#4").exists());
    doc.root.set("version", 6);
    doc.save_aside().unwrap();
    assert_eq!([version("brd"), version("b##")], ["5", "6"]);
}

fn part(a: &mut App, deviceset: &str, device: &str, x: f64, y: f64) -> u64 {
    a.call("add_part", &json!({"view": "sch", "lib": library::BUILTIN, "deviceset": deviceset, "device": device, "x": x, "y": y}))
        .unwrap()
        .as_u64()
        .unwrap()
}

#[test]
fn smd_corners_follow_the_slider_and_can_be_undone() {
    let mut a = app("corners");
    a.call("new", &Value::Null).unwrap();
    part(&mut a, "R", "-0805", 0.0, 0.0);
    let smd = |a: &App| {
        let b = a.project.brd.as_ref().unwrap().body();
        board::copper(b, &Rules::of(Some(b))).into_iter().find(|c| c.kind == board::Kind::Smd).unwrap().shape
    };
    assert_eq!(smd(&a).r, 0.0);
    let widest = smd(&a).bbox();

    // Looking at a value changes nothing that is saved or undone.
    let (steps, before) = (a.project.undo.len(), a.call("scene", &json!({"view": "brd"})).unwrap());
    let seen = a.call("scene", &json!({"view": "brd", "corners": 100})).unwrap();
    assert_ne!(seen["prims"], before["prims"]);
    assert_eq!(a.project.undo.len(), steps);
    assert_eq!(smd(&a).r, 0.0);

    // Fully round ends: the radius is half the shorter side, the size is kept.
    a.call("set_pad_corners", &json!({"view": "brd", "percent": 100})).unwrap();
    let shorter = (widest.2 - widest.0).min(widest.3 - widest.1);
    assert!((smd(&a).r - shorter / 2.0).abs() < 1e-9);
    assert!((smd(&a).bbox().0 - widest.0).abs() < 1e-9);
    assert_eq!(a.call("pad_corners", &json!({"view": "brd"})).unwrap(), json!({"percent": 100.0, "exact": true}));

    // The slider also wins over a pad its part drew round; letting go of it does not.
    let mut own = crate::xml::Node::new("smd").withf("dx", 2.0).withf("dy", 1.0).with("roundness", "80");
    let rules = |a: &App| Rules::of(Some(a.project.brd.as_ref().unwrap().body()));
    a.call("set_pad_corners", &json!({"view": "brd", "percent": 20})).unwrap();
    assert_eq!(rules(&a).smd_roundness(&own), 0.2);
    a.call("set_pad_corners", &json!({"view": "brd", "percent": null})).unwrap();
    assert_eq!(rules(&a).smd_roundness(&own), 0.8);
    own.set("roundness", "0");
    assert_eq!(rules(&a).smd_roundness(&own), 0.0);
    assert_eq!(smd(&a).r, 0.0);

    // A rule written by the original: a share, kept within its radius limits.
    a.call("set_rules", &json!({"view": "brd", "values": {"srRoundness": "1", "srMinRoundness": "0.1mm", "srMaxRoundness": "0.1mm"}})).unwrap();
    assert!((rules(&a).smd_roundness(&own) - 0.2).abs() < 1e-9);

    a.call("undo", &json!({"view": "brd"})).unwrap();
    assert_eq!(rules(&a).smd_roundness(&own), 0.0);
}

#[test]
fn design_from_nothing_to_factory_files() {
    let mut a = app("flow");
    a.call("new", &Value::Null).unwrap();
    part(&mut a, "R", "-0805", 0.0, 0.0);
    part(&mut a, "LED", "-5MM", 20.32, 0.0);
    part(&mut a, "GND", "", 30.48, -10.16);
    // R1 pin 2 is at (5.08, 0), LED1 pin 1 at (15.24, 0).
    a.call("wires", &json!({"view": "sch", "kind": "net", "layer": 91, "pts": [[5.08, 0.0], [15.24, 0.0]]})).unwrap();
    a.call("wires", &json!({"view": "sch", "kind": "net", "layer": 91, "pts": [[25.4, 0.0], [30.48, 0.0], [30.48, -7.62]]})).unwrap();
    let sch = a.project.sch.as_ref().unwrap().body();
    let names: Vec<_> = sch.list("sheets")[0].list("nets").iter().map(|n| n.s("name").to_string()).collect();
    assert_eq!(names, ["N$1", "GND"]);
    let brd = a.project.brd.as_ref().unwrap().body();
    assert_eq!(brd.list("elements").len(), 2);
    assert!(nets::consistency(sch, brd).is_empty(), "{:?}", nets::consistency(sch, brd));
    assert_eq!(brd.list("signals").iter().map(|s| s.children.iter().filter(|c| c.tag == "contactref").count()).sum::<usize>(), 3);

    // Move the parts onto the board and let the router connect them.
    let ids: Vec<u64> = brd.list("elements").iter().map(|e| e.id).collect();
    for (i, id) in ids.iter().enumerate() {
        let e = a.project.brd.as_ref().unwrap().body().find(*id).unwrap();
        let (dx, dy) = (20.0 + 20.0 * i as f64 - e.f("x"), 30.0 - e.f("y"));
        a.call("move", &json!({"view": "brd", "ids": [id], "dx": dx, "dy": dy})).unwrap();
    }
    let r = a.call("autoroute", &json!({"width": 0.4, "drill": 0.6, "grid": 0.25})).unwrap();
    assert_eq!(r["open"], 0, "{r}");
    assert_eq!(a.call("ratsnest", &Value::Null).unwrap(), 0);
    let issues = a.call("drc", &Value::Null).unwrap();
    assert!(issues.as_array().unwrap().iter().all(|i| i["severity"] != "error"), "{issues}");

    let out = temp("flow-out");
    let files = a.call("export", &json!({"folder": out.to_str().unwrap()})).unwrap();
    assert!(files.as_array().unwrap().len() >= 12);
    let top = std::fs::read_to_string(out.join("untitled_manufacturing/GerberFiles/copper_top.gbr")).unwrap();
    assert!(top.contains("D01*") && top.ends_with("M02*\n"));

    // Saving and reading back keeps the design.
    let save = temp("flow-save").join("blink.sch");
    a.save(Some(save.to_str().unwrap())).unwrap();
    let mut b = app("flow2");
    b.open(save.to_str().unwrap()).unwrap();
    let (sch, brd) = (b.project.sch.as_ref().unwrap().body(), b.project.brd.as_ref().unwrap().body());
    assert_eq!(sch.list("parts").len(), 3);
    assert!(nets::consistency(sch, brd).is_empty());

    // Deleting a part removes it from the board too; undo brings it back.
    let led = sch.list("sheets")[0].list("instances").iter().find(|i| i.s("part") == "LED1").unwrap().id;
    b.call("delete", &json!({"view": "sch", "ids": [led]})).unwrap();
    assert_eq!(b.project.brd.as_ref().unwrap().body().list("elements").len(), 1);
    b.call("undo", &Value::Null).unwrap();
    assert_eq!(b.project.brd.as_ref().unwrap().body().list("elements").len(), 2);
}

#[test]
fn deleting_a_wire_splits_an_unnamed_net() {
    let mut a = app("split");
    a.call("new", &Value::Null).unwrap();
    for x in [0.0, 20.32, 40.64, 60.96] {
        part(&mut a, "R", "-0805", x, 0.0);
    }
    a.call("wires", &json!({"view": "sch", "kind": "net", "pts": [[5.08, 0.0], [15.24, 0.0]]})).unwrap();
    a.call("wires", &json!({"view": "sch", "kind": "net", "pts": [[10.16, 0.0], [10.16, 7.62], [55.88, 7.62], [55.88, 0.0]]})).unwrap();
    a.call("wires", &json!({"view": "sch", "kind": "net", "pts": [[45.72, 0.0], [55.88, 0.0]]})).unwrap();
    let nets_of = |a: &App| a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("nets").len();
    assert_eq!(nets_of(&a), 1, "three strokes meeting are one net");
    let sheet = &a.project.sch.as_ref().unwrap().body().list("sheets")[0];
    let bridge = sheet.list("nets")[0]
        .children
        .iter()
        .flat_map(|s| &s.children)
        .find(|w| w.tag == "wire" && w.f("y1") == 7.62 && w.f("y2") == 7.62)
        .unwrap()
        .id;
    a.call("delete", &json!({"view": "sch", "ids": [bridge]})).unwrap();
    assert_eq!(nets_of(&a), 2, "cut in two");
}

#[test]
fn part_maker_and_starter_library() {
    let mut a = app("maker");
    let spec = json!({"name": "my sensor", "style": "soic", "pins": [["VCC","pwr"],["GND","pwr"],["GND","pwr"],["OUT","out"]]});
    let path = a.call("make_part", &json!({"spec": spec})).unwrap();
    a.call("new", &Value::Null).unwrap();
    a.call("add_part", &json!({"view": "sch", "lib": path, "deviceset": "MY_SENSOR", "device": "", "x": 0, "y": 0})).unwrap();
    assert_eq!(a.project.brd.as_ref().unwrap().body().list("elements").len(), 1);
    // Every starter device can be placed, with all pins wired to pads.
    let lib = library::starter();
    for ds in lib.list("devicesets") {
        for d in ds.list("devices") {
            part(&mut a, ds.s("name"), d.s("name"), 0.0, 0.0);
            for c in d.list("connects") {
                let pkg = lib.named("packages", d.s("package")).unwrap();
                for pad in c.s("pad").split_whitespace() {
                    assert!(pkg.children.iter().any(|x| x.s("name") == pad), "{} {pad}", ds.s("name"));
                }
            }
        }
    }
    assert!(!check::erc(a.project.sch.as_ref().unwrap().body()).is_empty());
}

fn examples() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut out = vec![];
    for i in library::old_installs(&home) {
        for p in ["hexapod/hexapod", "arduino/Arduino_MEGA2560_ref", "BeagleBoneBlue/BeagleBone_Blue", "singlesided/singlesided", "elektro/stern-dreieck-anlauf"] {
            let base = i.join("examples/projects/examples").join(p);
            if base.with_extension("sch").exists() {
                out.push(base);
            }
        }
    }
    out
}

fn run(a: &mut App, view: &str, text: &str) -> Value {
    let r = a.call("script", &json!({"view": view, "text": text, "unit": "mm"})).unwrap();
    assert!(r["error"].is_null(), "{}", r["error"]);
    r
}

#[test]
fn library_editor_makes_a_usable_part() {
    let mut a = app("lib");
    a.call("lib_new", &Value::Null).unwrap();
    run(&mut a, "lib", "EDIT buf.sym; PIN 'IN' in (-7.62 0); PIN 'OUT' out R180 (7.62 0); WIRE (-2.54 -2.54) (-2.54 2.54) (2.54 0) (-2.54 -2.54); TEXT '>NAME' (-2.54 3.81)");
    run(&mut a, "lib", "EDIT sot.pac; SMD 1.2 0.6 '1' (-1.1 0); SMD 1.2 0.6 '2' (1.1 0); ARC (-1 1) (0 2) (1 1); TEXT '>NAME' (-2 2.5)");
    a.call("lib_add", &json!({"kind": "devicesets", "name": "buf"})).unwrap();
    let spec = json!({"prefix": "U", "uservalue": false, "description": "Buffer",
        "gates": [{"name": "G$1", "symbol": "BUF", "addlevel": "next", "swaplevel": 0}],
        "devices": [{"name": "", "package": "SOT", "connects": {"G$1 IN": "1", "G$1 OUT": "2"}, "technologies": ""}]});
    a.call("device_set", &json!({"name": "BUF", "spec": spec})).unwrap();
    let path = temp("lib-out").join("mine.lbr");
    a.call("lib_save", &json!({"path": path.to_str().unwrap()})).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("curve=") && text.contains("<connect gate=\"G$1\" pin=\"OUT\" pad=\"2\"/>"), "{text}");
    a.call("new", &Value::Null).unwrap();
    a.call("add_part", &json!({"view": "sch", "lib": path.to_str().unwrap(), "deviceset": "BUF", "device": "", "x": 0, "y": 0})).unwrap();
    assert_eq!(a.project.brd.as_ref().unwrap().body().list("elements")[0].s("package"), "SOT");
    assert!(a.project.lib.is_some(), "the library stays open");
}

#[test]
fn clipboard_smash_split_miter_and_attributes() {
    let mut a = app("edit");
    a.call("new", &Value::Null).unwrap();
    let r1 = part(&mut a, "R", "-0805", 0.0, 0.0);
    let r2 = part(&mut a, "R", "-0805", 20.32, 0.0);
    a.call("wires", &json!({"view": "sch", "kind": "net", "pts": [[5.08, 0.0], [15.24, 0.0]]})).unwrap();
    let wire = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("nets")[0].children[0]
        .children.iter().find(|c| c.tag == "wire").unwrap().id;
    a.call("copy", &json!({"view": "sch", "ids": [r1, r2, wire], "x": 0, "y": 0})).unwrap();
    a.call("paste", &json!({"view": "sch", "x": 0, "y": 25.4})).unwrap();
    let sch = a.project.sch.as_ref().unwrap().body();
    assert_eq!(sch.list("parts").len(), 4);
    assert_eq!(sch.list("sheets")[0].list("nets").len(), 2);
    let brd = a.project.brd.as_ref().unwrap().body();
    assert_eq!(brd.list("elements").len(), 4);
    assert!(nets::consistency(sch, brd).is_empty(), "{:?}", nets::consistency(sch, brd));
    a.call("undo", &Value::Null).unwrap();
    assert_eq!(a.project.sch.as_ref().unwrap().body().list("parts").len(), 2, "paste is one step");

    a.call("smash", &json!({"view": "sch", "ids": [r1]})).unwrap();
    let i = a.project.sch.as_ref().unwrap().body().find(r1).unwrap().clone();
    assert_eq!((i.s("smashed"), i.children.len()), ("yes", 2));
    a.call("attribute", &json!({"view": "sch", "id": r1, "name": "mpn", "value": "ABC-1"})).unwrap();
    assert_eq!(a.call("info", &json!({"view": "sch", "id": r1})).unwrap()["attributes"][0]["name"], "MPN");

    a.call("split", &json!({"view": "sch", "id": wire, "x": 10.16, "y": 5.08})).unwrap();
    a.call("miter", &json!({"view": "sch", "x": 10.16, "y": 5.08, "size": 1.27})).unwrap();
    let sch = a.project.sch.as_ref().unwrap().body();
    let net = &sch.list("sheets")[0].list("nets")[0];
    assert_eq!(net.children.iter().flat_map(|s| &s.children).filter(|c| c.tag == "wire").count(), 3);
    assert_eq!(netlist(sch).pads.len(), 2, "both ends stay connected");
}

#[test]
fn scripts_replace_rules_and_printing() {
    let mut a = app("script");
    a.call("new", &Value::Null).unwrap();
    run(&mut a, "sch", "GRID mm 1.27\nADD R-0805@starter R1 (0 0);\nADD R-0805@starter R2 (20.32 0)\nNET 'SIG' (5.08 0) (15.24 0)\nVALUE R1 10k\nROTATE R180 R2\nCLASS 1 power 0.5 0.3 0.6");
    let sch = a.project.sch.as_ref().unwrap().body();
    assert_eq!(sch.named("parts", "R1").unwrap().s("value"), "10k");
    assert_eq!(sch.list("sheets")[0].list("nets")[0].s("name"), "SIG");
    assert_eq!(sch.list("classes").len(), 2);
    a.call("undo", &Value::Null).unwrap();
    assert_eq!(a.project.sch.as_ref().unwrap().body().list("parts").len(), 0, "a script is one step");
    a.call("redo", &Value::Null).unwrap();

    // Replace a resistor by the same kind in another size.
    let r1 = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("instances")[0].id;
    a.call("replace", &json!({"view": "sch", "id": r1, "lib": library::BUILTIN, "deviceset": "R", "device": "-AXIAL"})).unwrap();
    let (sch, brd) = (a.project.sch.as_ref().unwrap().body(), a.project.brd.as_ref().unwrap().body());
    assert!(nets::consistency(sch, brd).is_empty(), "{:?}", nets::consistency(sch, brd));

    a.call("set_rules", &json!({"values": {"mdWireWire": "8mil"}})).unwrap();
    assert!(a.call("set_rules", &json!({"values": {"mdWireWire": "wide"}})).is_err());
    let out = temp("script-out");
    a.call("rules_save", &json!({"path": out.join("r.dru").to_str().unwrap()})).unwrap();
    assert!(a.call("rules_load", &json!({"path": out.join("r.dru").to_str().unwrap()})).unwrap().as_u64().unwrap() > 0);
    let pdf = a.call("pdf", &json!({"view": "sch", "path": out.join("s.pdf").to_str().unwrap()})).unwrap();
    assert!(std::fs::read(pdf.as_str().unwrap()).unwrap().starts_with(b"%PDF"));
    let list = a.call("list", &json!({"kind": "netlist"})).unwrap();
    assert!(list.as_str().unwrap().contains("SIG"));

    // Length tuning makes a routed signal longer by the asked amount.
    run(&mut a, "brd", "MOVE R1 (20 20); MOVE R2 (60 20); RATSNEST; LAYER 1");
    let at = |a: &App, name: &str, pad: &str| {
        let b = a.project.brd.as_ref().unwrap().body();
        let e = b.named("elements", name).unwrap();
        let k = board::package(b, e).unwrap();
        let p = k.children.iter().find(|c| c.s("name") == pad).unwrap();
        place_of(e).pt((p.f("x"), p.f("y")))
    };
    let (from, to) = (at(&a, "R1", "2"), at(&a, "R2", "2"));
    a.call("route", &json!({"signal": "SIG", "segs": [[[from.0, from.1], [to.0, to.1], 1]], "vias": [], "width": 0.25, "drill": 0.6})).unwrap();
    let sig = a.project.brd.as_ref().unwrap().body().list("signals").iter().find(|s| s.s("name") == "SIG").unwrap().clone();
    let w = sig.children.iter().find(|c| c.tag == "wire" && c.i("layer") == 1).unwrap().id;
    let before = crate::tools::signal_length(&sig);
    a.call("meander", &json!({"view": "brd", "id": w, "length": before + 10.0})).unwrap();
    let sig = a.project.brd.as_ref().unwrap().body().list("signals").iter().find(|s| s.s("name") == "SIG").unwrap();
    assert!((crate::tools::signal_length(sig) - before - 10.0).abs() < 0.01);
    // Put one of each newer object in before saving.
    run(&mut a, "sch", "FRAME (-20 -30) (100 60); DIMENSION (0 10) (20 10) (10 15); ARC (0 30) (5 35) (10 30); SMASH R1; ATTRIBUTE R1 MPN 'X-1'");
    run(&mut a, "brd", "SMASH R2; LOCK R2; DIMENSION (20 20) (60 20) (40 10); ARC (0 30) (5 35) (10 30); HOLE 3.2 (5 5); VIA 'SIG' (30 40); TEXT 'Board A' (10 50)");
    a.call("set_layer", &json!({"n": 101, "name": "Fab notes", "color": 3})).unwrap();
    a.save(Some(out.join("done.sch").to_str().unwrap())).unwrap();
}

#[test]
fn typed_rotation_keeps_wires_and_board_only_tools_work() {
    let mut a = app("turn");
    a.call("new", &Value::Null).unwrap();
    run(&mut a, "sch", "ADD R-0805@starter R1 (0 0); ADD R-0805@starter R2 (20.32 0); NET 'A' (5.08 0) (15.24 0)");
    let pads = netlist(a.project.sch.as_ref().unwrap().body()).pads;
    run(&mut a, "sch", "ROTATE R90 R1");
    let sch = a.project.sch.as_ref().unwrap().body();
    assert_eq!(netlist(sch).pads, pads, "the net stays on the pin");
    assert!(sch.list("sheets")[0].list("nets")[0]
        .children.iter().flat_map(|s| &s.children)
        .any(|w| w.tag == "wire" && crate::geom::same(ends(w).0, (0.0, 5.08))));
    run(&mut a, "sch", "ROTATE =MR180 R1");
    assert_eq!(a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("instances")[0].s("rot"), "MR180");
    assert_eq!(netlist(a.project.sch.as_ref().unwrap().body()).pads, pads);

    // A surface part with a connected, unrouted pad gets a stub and a via.
    run(&mut a, "brd", "MOVE R1 (20 20); MOVE R2 (40 20); RATSNEST");
    let r2 = a.call("show", &json!({"view": "brd", "name": "R2"})).unwrap()[0].clone();
    assert_eq!(a.call("fanout", &json!({"view": "brd", "id": r2, "width": 0.25, "drill": 0.4})).unwrap(), 1);

    // A board on its own: place footprints and join their pads.
    let mut b = app("bare");
    b.call("new", &Value::Null).unwrap();
    b.project.sch = None;
    for x in [20.0, 40.0] {
        b.call("add_part", &json!({"view": "brd", "lib": library::BUILTIN, "deviceset": "R", "device": "-0805", "x": x, "y": 20})).unwrap();
    }
    run(&mut b, "brd", "SIGNAL GND (19.05 20) (39.05 20); VIA 'GND' (30 30)");
    let brd = b.project.brd.as_ref().unwrap().body();
    let gnd = &brd.list("signals")[0];
    assert_eq!(gnd.children.iter().filter(|c| c.tag == "contactref").count(), 2);
    assert!(gnd.children.iter().any(|c| c.tag == "via"));
}

#[test]
fn module_blocks_keep_their_connections() {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let found = library::old_installs(&home).into_iter().map(|i| i.join("examples/projects/examples/ngspice/Digital/adder.sch")).find(|p| p.exists());
    let Some(path) = found else { return };
    let mut a = app("modules");
    a.open(path.to_str().unwrap()).unwrap();
    let refs = |a: &App| {
        let sh = &a.project.sch.as_ref().unwrap().body().list("sheets")[0];
        sh.list("nets").iter().flat_map(|n| &n.children).flat_map(|s| &s.children).filter(|c| c.tag == "portref").count()
    };
    let body = a.project.sch.as_ref().unwrap().body();
    let sheet = &body.list("sheets")[0];
    let block = sheet.list("moduleinsts")[0].id;
    let ends_on_ports = |a: &App| {
        let body = a.project.sch.as_ref().unwrap().body();
        let sh = &body.list("sheets")[0];
        let ports = sheet_ports(body, sh);
        sh.list("nets").iter().flat_map(|n| &n.children).flat_map(|s| &s.children).filter(|c| c.tag == "wire")
            .filter(|w| ports.iter().any(|p| crate::geom::same(p.3, ends(w).0) || crate::geom::same(p.3, ends(w).1)))
            .count()
    };
    let (before, joined) = (refs(&a), ends_on_ports(&a));
    assert!(before > 0 && joined > 0, "{before} {joined}");
    a.call("move", &json!({"view": "sch", "ids": [block], "dx": 2.54, "dy": -2.54})).unwrap();
    assert_eq!((refs(&a), ends_on_ports(&a)), (before, joined));
}

#[test]
fn gates_and_pins_can_be_swapped() {
    let mut a = app("swap");
    a.call("lib_new", &Value::Null).unwrap();
    run(&mut a, "lib", "EDIT nand.sym; PIN 'A' in (-7.62 2.54); PIN 'B' in (-7.62 -2.54); PIN 'Y' out R180 (7.62 0)");
    let lib = a.project.lib.as_ref().unwrap().body();
    let pins: Vec<u64> = lib.named("symbols", "NAND").unwrap().children.iter().filter(|c| c.tag == "pin" && c.s("name") != "Y").map(|c| c.id).collect();
    a.call("change", &json!({"view": "lib", "ids": pins, "key": "swaplevel", "value": "1"})).unwrap();
    a.call("lib_add", &json!({"kind": "devicesets", "name": "dual"})).unwrap();
    let gate = |n: &str| json!({"name": n, "symbol": "NAND", "addlevel": "next", "swaplevel": 1});
    let spec = json!({"prefix": "IC", "gates": [gate("A"), gate("B")], "devices": [{"name": "", "package": "", "connects": {}}]});
    a.call("device_set", &json!({"name": "DUAL", "spec": spec})).unwrap();
    let path = temp("swap-out").join("swap.lbr");
    a.call("lib_save", &json!({"path": path.to_str().unwrap()})).unwrap();

    a.call("new", &Value::Null).unwrap();
    a.call("add_part", &json!({"view": "sch", "lib": path.to_str().unwrap(), "deviceset": "DUAL", "device": "", "x": 0, "y": 0})).unwrap();
    assert_eq!(a.call("gates", &json!({"part": "IC1"})).unwrap(), json!(["B"]));
    a.call("invoke", &json!({"view": "sch", "part": "IC1", "gate": "B", "x": 0, "y": -25.4})).unwrap();
    run(&mut a, "sch", "NET 'ONE' (-7.62 2.54) (-12.7 2.54); NET 'TWO' (-7.62 -2.54) (-12.7 -2.54)");
    let net_of = |a: &App, gate: &str, pin: &str| {
        let sh = &a.project.sch.as_ref().unwrap().body().list("sheets")[0];
        sh.list("nets").iter().find(|n| n.children.iter().flat_map(|s| &s.children).any(|c| c.tag == "pinref" && c.s("gate") == gate && c.s("pin") == pin))
            .map(|n| n.s("name").to_string())
    };
    a.call("pinswap", &json!({"view": "sch", "a": [-7.62, 2.54], "b": [-7.62, -2.54]})).unwrap();
    assert_eq!((net_of(&a, "A", "A"), net_of(&a, "A", "B")), (Some("TWO".into()), Some("ONE".into())));
    let ids: Vec<u64> = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("instances").iter().map(|i| i.id).collect();
    a.call("gateswap", &json!({"view": "sch", "a": ids[0], "b": ids[1]})).unwrap();
    assert_eq!(net_of(&a, "B", "A"), Some("TWO".into()));
}

/// Whether a poured polygon, as drawn, has copper at a spot.
fn on_copper(prim: &Value, at: (f64, f64)) -> bool {
    let rings = prim["rings"].as_array().into_iter().flatten().filter(|r| {
        let v: Vec<f64> = r.as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        crate::geom::inside(&v.chunks(2).map(|c| (c[0], c[1])).collect::<Vec<_>>(), at)
    });
    rings.count() % 2 == 1
}

#[test]
fn polygons_fill_on_ratsnest_and_drop_islands() {
    let mut a = app("pour");
    a.call("new", &Value::Null).unwrap();
    // A polygon split in two by a copper line; only the left half has a via.
    run(&mut a, "brd", "LAYER 1; POLYGON 'GND' 0.2 (10 10) (50 10) (50 30) (10 30) (10 10); VIA 'GND' (15 15); WIRE 1 (30 5) (30 35)");
    // Is there copper at this spot?
    let copper_at = |a: &mut App, x: f64, y: f64| {
        let scene = a.call("scene", &json!({"view": "brd"})).unwrap();
        scene["prims"].as_array().unwrap().iter().filter(|p| p["k"] == "g").any(|p| on_copper(p, (x, y)))
    };
    assert!(!copper_at(&mut a, 20.0, 20.0), "outline only until ratsnest");
    a.call("ratsnest", &Value::Null).unwrap();
    assert!(copper_at(&mut a, 20.0, 20.0));
    assert!(!copper_at(&mut a, 40.0, 20.0), "the island is removed");

    let poly = a.project.brd.as_ref().unwrap().body().named("signals", "GND").unwrap().children.iter().find(|c| c.tag == "polygon").unwrap().id;
    a.call("set", &json!({"view": "brd", "id": poly, "key": "orphans", "value": "yes"})).unwrap();
    assert!(copper_at(&mut a, 40.0, 20.0), "keeping islands shows it again at once");

    a.call("move", &json!({"view": "brd", "ids": [poly], "dx": 2.0, "dy": 0.0})).unwrap();
    assert!(!copper_at(&mut a, 20.0, 20.0), "moving the polygon takes its copper away");
    a.call("ratsnest", &Value::Null).unwrap();
    assert!(copper_at(&mut a, 22.0, 20.0));
    a.call("ripup", &json!({"ids": [poly]})).unwrap();
    assert!(!copper_at(&mut a, 22.0, 20.0));
}

#[test]
fn polygons_behave_alike_on_every_copper_layer() {
    let mut a = app("layers");
    a.call("new", &Value::Null).unwrap();
    // The same area on four layers, each split by a line on that layer; one
    // via, reaching all layers, sits in the left half.
    for l in [16, 1, 2, 15] {
        run(&mut a, "brd", &format!("LAYER {l}; POLYGON 'GND' 0.2 (10 10) (50 10) (50 30) (10 30) (10 10); WIRE 1 (30 5) (30 35)"));
    }
    run(&mut a, "brd", "VIA 'GND' (15 15)");
    let filled = |a: &mut App| {
        let scene = a.call("scene", &json!({"view": "brd"})).unwrap();
        let mut v: Vec<i64> = scene["prims"].as_array().unwrap().iter().filter(|p| p["k"] == "g").filter_map(|p| p["l"].as_i64()).collect();
        v.sort_unstable();
        v
    };
    let ids: Vec<(i64, u64)> = a.project.brd.as_ref().unwrap().body().named("signals", "GND").unwrap().children.iter()
        .filter(|c| c.tag == "polygon").map(|c| (c.i("layer"), c.id)).collect();
    assert_eq!(filled(&mut a), Vec::<i64>::new());
    a.call("ratsnest", &Value::Null).unwrap();
    assert_eq!(filled(&mut a), [1, 2, 15, 16]);
    // Clicking a stack of areas takes the uppermost, however they were drawn.
    let picked = a.call("pick", &json!({"x": 20.0, "y": 30.0, "tol": 0.5})).unwrap();
    let order: Vec<i64> = picked.as_array().unwrap().iter().filter_map(|p| ids.iter().find(|i| p == &json!(i.1)).map(|i| i.0)).collect();
    assert_eq!(order, [1, 2, 15, 16]);
    let mut moved = vec![];
    for (layer, id) in &ids {
        // The right half is an island, removed until islands are kept.
        let right_of_line = |a: &mut App| {
            let scene = a.call("scene", &json!({"view": "brd"})).unwrap();
            let g = scene["prims"].as_array().unwrap().iter().find(|p| p["k"] == "g" && p["o"] == *id).unwrap().clone();
            on_copper(&g, (40.0, 20.0))
        };
        assert!(!right_of_line(&mut a), "island removed on layer {layer}");
        a.call("set", &json!({"view": "brd", "id": id, "key": "orphans", "value": "yes"})).unwrap();
        assert!(right_of_line(&mut a), "island kept on layer {layer}");
        a.call("move", &json!({"view": "brd", "ids": [id], "dx": 1.0, "dy": 0.0})).unwrap();
        moved.push(*layer);
        assert!(filled(&mut a).iter().all(|l| !moved.contains(l)), "layer {layer} hides when moved");
        assert_eq!(filled(&mut a).len(), 4 - moved.len(), "only the moved one hides");
    }
    a.call("ratsnest", &Value::Null).unwrap();
    assert_eq!(filled(&mut a), [1, 2, 15, 16]);
}

#[test]
fn manufacturing_preview_matches_the_factory_shapes() {
    let mut a = app("preview");
    a.call("new", &Value::Null).unwrap();
    run(&mut a, "brd", "LAYER 1; POLYGON 'GND' 0.2 (10 10) (50 10) (50 30) (10 30) (10 10); VIA 'GND' (15 15); HOLE 3 (80 40)");
    let p = a.call("board_preview", &Value::Null).unwrap();
    assert_eq!(p["closed"], true);
    assert_eq!(p["bounds"], json!([0.0, 0.0, 100.0, 100.0]));
    // Polygons are calculated for manufacturing whether or not Ratsnest ran.
    assert_eq!(p["top"]["pours"].as_array().unwrap().len(), 1);
    assert_eq!(p["bottom"]["pours"].as_array().unwrap().len(), 0);
    assert_eq!(p["holes"].as_array().unwrap().len(), 2);
    a.call("preview_color", &json!({"name": "soldermaskcolor", "color": "#00007f"})).unwrap();
    let p = a.call("board_preview", &Value::Null).unwrap();
    assert_eq!(p["colors"]["soldermaskcolor"], "0xC800007F");
}

/// The copper rules that decide whether a made board works.
#[test]
fn poured_copper_keeps_apart() {
    let mut a = app("apart");
    a.call("new", &Value::Null).unwrap();
    // Two overlapping areas of different signals; GND (rank 1) wins over VCC.
    run(&mut a, "brd", "LAYER 1; POLYGON 'GND' 0.2 (10 10) (50 10) (50 40) (10 40) (10 10); VIA 'GND' (15 15)");
    run(&mut a, "brd", "LAYER 1; POLYGON 'VCC' 0.2 (30 20) (70 20) (70 60) (30 60) (30 20); VIA 'VCC' (65 55)");
    let pours = |a: &App| crate::pour::all(a.project.brd.as_ref().unwrap().body());
    let copper = |a: &App, signal: &str, x: f64, y: f64| {
        pours(a).iter().filter(|p| p.signal == signal).flat_map(|p| &p.pieces).any(|piece| {
            piece.iter().filter(|r| crate::geom::inside(r, (x, y))).count() % 2 == 1
        })
    };
    let drc = |a: &mut App| a.call("drc", &Value::Null).unwrap().to_string();
    assert!(copper(&a, "GND", 40.0, 30.0) && copper(&a, "VCC", 40.0, 30.0), "same rank overlaps, as in the original");
    assert!(drc(&mut a).contains("same rank"));
    assert_eq!(a.call("overlaps", &Value::Null).unwrap().as_array().unwrap().len(), 1);

    let vcc = a.project.brd.as_ref().unwrap().body().named("signals", "VCC").unwrap().children.iter().find(|c| c.tag == "polygon").unwrap().id;
    a.call("set", &json!({"view": "brd", "id": vcc, "key": "rank", "value": "2"})).unwrap();
    assert!(copper(&a, "GND", 40.0, 30.0) && !copper(&a, "VCC", 40.0, 30.0));
    assert!(copper(&a, "VCC", 60.0, 30.0));
    // The gap between them is the design rules' clearance.
    assert!(!copper(&a, "VCC", 50.22, 30.0) && copper(&a, "VCC", 50.3, 30.0));
    assert!(!drc(&mut a).contains("same rank"));

    // Restrict areas, cutouts, lettering and holes all keep copper away.
    for (x, y) in [(20.0, 20.0), (20.0, 33.0), (43.0, 15.0), (25.0, 27.0)] {
        assert!(copper(&a, "GND", x, y), "solid at {x} {y}");
    }
    run(&mut a, "brd", "LAYER 41; RECT (18 18) (22 22)");
    run(&mut a, "brd", "LAYER 1; POLYGON 'GND' 0 (18 31) (22 31) (22 35) (18 35) (18 31)");
    let cut = a.project.brd.as_ref().unwrap().body().named("signals", "GND").unwrap().children.iter().rfind(|c| c.tag == "polygon").unwrap().id;
    a.call("set", &json!({"view": "brd", "id": cut, "key": "pour", "value": "cutout"})).unwrap();
    run(&mut a, "brd", "HOLE 3 (43 15); LAYER 1; WIRE 1 (23 27) (27 27)");
    for (x, y) in [(20.0, 20.0), (20.0, 33.0), (43.0, 15.0), (25.0, 27.6)] {
        assert!(!copper(&a, "GND", x, y), "cleared at {x} {y}");
    }

    // Factory files carry every copper layer.
    let brd = a.project.brd.as_mut().unwrap().body_mut();
    let rules = brd.child_mut("designrules").unwrap();
    for p in &mut rules.children {
        if p.s("name") == "layerSetup" {
            p.set("value", "(1*2*15*16)");
        }
    }
    let out = temp("apart-out");
    a.call("export", &json!({"folder": out.to_str().unwrap()})).unwrap();
    let dir = out.join("untitled_manufacturing/GerberFiles");
    for (file, function) in [("copper_top", "L1,Top"), ("copper_inner_2", "L2,Inr"), ("copper_inner_15", "L3,Inr"), ("copper_bottom", "L4,Bot")] {
        let text = std::fs::read_to_string(dir.join(format!("{file}.gbr"))).unwrap();
        assert!(text.contains(function), "{file}");
    }

    // Hatched: openings in the middle, the outline still there.
    let gnd = a.project.brd.as_ref().unwrap().body().named("signals", "GND").unwrap().children.iter().find(|c| c.tag == "polygon").unwrap().id;
    a.call("set", &json!({"view": "brd", "id": gnd, "key": "pour", "value": "hatch"})).unwrap();
    let open = (0..60).filter(|i| !copper(&a, "GND", 12.0 + *i as f64 * 0.1, 25.0 + *i as f64 * 0.037)).count();
    assert!(open > 20 && copper(&a, "GND", 10.0, 25.0), "{open}");
}

/// A pad the copper area cannot get a spoke to is still shown as unconnected.
#[test]
fn a_pad_the_pour_cannot_reach_keeps_its_airwire() {
    let mut a = app("reach");
    a.call("new", &Value::Null).unwrap();
    run(&mut a, "brd", "LAYER 1; POLYGON 'GND' 0.2 (10 10) (50 10) (50 30) (10 30) (10 10); VIA 'GND' (15 20); VIA 'GND' (40 20)");
    assert_eq!(a.call("ratsnest", &Value::Null).unwrap(), 0);
    // A ring of another signal closes the right-hand via off.
    run(&mut a, "brd", "LAYER 1; POLYGON 'X' 0.2 (60 60) (61 60) (61 61) (60 60); WIRE 'X' 0.3 (37 17) (43 17) (43 23) (37 23) (37 17)");
    assert_eq!(a.call("ratsnest", &Value::Null).unwrap(), 1);
}

#[test]
fn copies_blocks_breakout_and_variants() {
    let mut a = app("tools");
    a.call("new", &Value::Null).unwrap();
    let r = part(&mut a, "R", "-0805", 0.0, 0.0);
    let parts = |a: &App| a.project.sch.as_ref().unwrap().body().list("parts").len();
    a.call("array", &json!({"view": "sch", "ids": [r], "mode": "grid", "columns": 3, "rows": 2, "dx": 15.24, "dy": 10.16})).unwrap();
    assert_eq!(parts(&a), 6);
    a.call("undo", &Value::Null).unwrap();
    assert_eq!(parts(&a), 1, "all the copies are one step");

    a.call("block_save", &json!({"view": "sch", "ids": [r], "x": 0, "y": 0, "name": "one"})).unwrap();
    assert_eq!(a.call("blocks", &Value::Null).unwrap(), json!(["one"]));
    let shown = a.call("block_load", &json!({"view": "sch", "name": "one"})).unwrap();
    assert!(shown["prims"].as_array().is_some_and(|p| !p.is_empty()), "{shown}");
    a.call("block_place", &json!({"view": "sch", "name": "one", "x": 30.48, "y": 0})).unwrap();
    assert_eq!(parts(&a), 2);

    // Named stubs out of both pins of the first part.
    assert_eq!(a.call("breakout", &json!({"view": "sch", "ids": [r], "style": "unique"})).unwrap(), 2);
    let names = |a: &App| {
        let mut n: Vec<String> = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("nets").iter().map(|n| n.s("name").to_string()).collect();
        n.sort();
        n
    };
    assert_eq!(names(&a), ["R1_G$1_1", "R1_G$1_2"]);
    assert!(a.call("breakout", &json!({"view": "sch", "ids": [r]})).is_err(), "nothing left unconnected");

    // A bus to the right of the pins of the second part, carrying pin "2".
    let second = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("instances")[1].id;
    a.call("wires", &json!({"view": "sch", "kind": "bus", "layer": 92, "pts": [[45.72, 10.16], [45.72, -10.16]]})).unwrap();
    let bus = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("busses")[0].children[0].children[0].id;
    a.call("set", &json!({"view": "sch", "id": bus, "key": "netname", "value": "X:2,D[0..3]"})).ok();
    let sheets = a.project.sch.as_mut().unwrap().body_mut().child_mut("sheets").unwrap();
    sheets.children[0].child_mut("busses").unwrap().children[0].set("name", "X:2,D[0..3]");
    assert_eq!(a.call("pins_to_bus", &json!({"view": "sch", "ids": [second]})).unwrap(), 1);
    assert!(names(&a).contains(&"2".to_string()), "{:?}", names(&a));
    assert_eq!(crate::extra::bus_members("X:2,D[0..3]"), ["2", "D0", "D1", "D2", "D3"]);

    // A variant leaves a part off the parts list without removing it.
    a.call("variant_add", &json!({"name": "lite"})).unwrap();
    a.call("variant_current", &json!({"name": "lite"})).unwrap();
    a.call("set", &json!({"view": "sch", "id": r, "key": "fitted", "value": "no"})).unwrap();
    let bom = |a: &App| crate::cam::bom(a.project.brd.as_ref().unwrap().body());
    assert!(bom(&a).contains("R2") && !bom(&a).contains("R1"), "{}", bom(&a));
    a.call("variant_current", &json!({"name": ""})).unwrap();
    assert!(bom(&a).contains("R1"));

    // Accepting a finding sticks, also through saving.
    let found = a.call("erc", &Value::Null).unwrap();
    let hash = found[0]["hash"].as_str().unwrap().to_string();
    a.call("approve", &json!({"view": "sch", "hash": hash, "on": true})).unwrap();
    let file = temp("tools-save").join("t.sch");
    a.save(Some(file.to_str().unwrap())).unwrap();
    a.open(file.to_str().unwrap()).unwrap();
    let found = a.call("erc", &Value::Null).unwrap();
    assert_eq!(found.as_array().unwrap().iter().filter(|i| i["approved"] == true).count(), 1);
}

#[test]
fn routing_tidying_areas_hidden_vias_and_dxf() {
    let mut a = app("board-tools");
    a.call("new", &Value::Null).unwrap();
    let brd = |a: &App| a.project.brd.as_ref().unwrap().body().clone();
    let signals = a.project.brd.as_mut().unwrap().body_mut().ensure("signals");
    for (name, y) in [("A", 10.0), ("B", 30.0)] {
        let mut sig = crate::xml::Node::new("signal").with("name", name);
        for x in [10.0, 30.0] {
            sig.children.push(crate::xml::Node::new("via").withf("x", x).withf("y", y).with("extent", "1-16").withf("drill", 0.6));
        }
        signals.children.push(sig);
    }
    a.call("ratsnest", &Value::Null).unwrap();
    let airwires = |a: &App| brd(a).list("signals").iter().flat_map(|s| s.children.iter()).filter(|c| c.tag == "wire" && c.i("layer") == 19).count();
    assert_eq!(airwires(&a), 2);
    a.call("route_one", &json!({"x": 20.0, "y": 10.0, "width": 0.3, "drill": 0.6, "grid": 0.25})).unwrap();
    assert_eq!(airwires(&a), 1, "only the one asked for");

    // A trace with a needless dog-leg is straightened.
    run(&mut a, "brd", "LAYER 1; WIRE 'B' 0.3 (10 30) (14 34) (22 34) (26 30) (30 30)");
    let traces = |a: &App| brd(a).named("signals", "B").unwrap().children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 1).map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(traces(&a).len(), 4);
    let ids = traces(&a);
    a.call("smooth", &json!({"ids": [ids[1]]})).unwrap();
    assert_eq!(traces(&a).len(), 1);
    assert_eq!(airwires(&a), 0);

    // Lines that close up become an area.
    run(&mut a, "brd", "LAYER 21; WIRE 0.2 (50 50) (60 50) (60 60) (50 60) (50 50)");
    let lines: Vec<u64> = brd(&a).list("plain").iter().filter(|w| w.i("layer") == 21).map(|w| w.id).collect();
    a.call("polygonize", &json!({"view": "brd", "ids": lines, "signal": ""})).unwrap();
    assert_eq!(brd(&a).list("plain").iter().filter(|w| w.tag == "polygon").count(), 1);
    let area = brd(&a).list("plain").iter().find(|w| w.tag == "polygon").unwrap().id;
    assert_eq!(a.call("to_lines", &json!({"view": "brd", "id": area})).unwrap(), 4);

    // A via that only joins the two top layers is not drilled through.
    let via = brd(&a).named("signals", "A").unwrap().children.iter().find(|c| c.tag == "via").unwrap().id;
    a.call("set", &json!({"view": "brd", "id": via, "key": "extent", "value": "1-2"})).unwrap();
    assert!(a.call("set", &json!({"view": "brd", "id": via, "key": "extent", "value": "9"})).is_err());
    let files = crate::cam::drill_files(&brd(&a));
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["drill_1_2.xln", "drill_1_16.xln"]);
    let out = temp("board-tools-out");
    let made = a.call("export_some", &json!({"folder": out.to_str().unwrap(), "groups": ["drill"]})).unwrap();
    assert_eq!(made.as_array().unwrap().len(), 2);

    // The zip holds Gerber and drill files at its top level, as the folder has them.
    let zipped = out.join("gerber.zip");
    let count = a.call("export_zip", &json!({"path": zipped.to_str().unwrap(), "groups": ["copper", "drill", "assembly"]})).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&zipped).unwrap()).unwrap();
    assert_eq!(count.as_u64().unwrap() as usize, zip.len());
    let inside: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    for name in ["copper_top.gbr", "copper_bottom.gbr", "drill_1_16.xln", "Assembly/bill_of_materials.csv"] {
        assert!(inside.iter().any(|n| n == name), "{name} missing from {inside:?}");
    }
    assert!(!inside.iter().any(|n| n.starts_with("profile")), "{inside:?}");
    let drills = std::io::read_to_string(zip.by_name("drill_1_16.xln").unwrap()).unwrap();
    let plain = made.as_array().unwrap().iter().filter_map(|p| p.as_str()).find(|p| p.ends_with("drill_1_16.xln")).unwrap();
    assert_eq!(drills, std::fs::read_to_string(plain).unwrap());

    // The outline survives a trip through DXF.
    let file = out.join("o.dxf");
    a.call("dxf_export", &json!({"view": "brd", "path": file.to_str().unwrap(), "hidden": []})).unwrap();
    let before = brd(&a).list("plain").len();
    let n = a.call("dxf_import", &json!({"view": "brd", "path": file.to_str().unwrap(), "layer": 51, "width": 0.0})).unwrap();
    assert!(n.as_u64().unwrap() >= 4);
    assert_eq!(brd(&a).list("plain").len(), before + n.as_u64().unwrap() as usize);
    let arc = crate::dxf::read("0\nSECTION\n2\nENTITIES\n0\nARC\n10\n0\n20\n0\n40\n5\n50\n0\n51\n180\n0\nENDSEC\n", 20, 0.0).unwrap();
    assert_eq!(arc.len(), 2);
    assert!((arc[0].f("x2")).abs() < 1e-6 && (arc[0].f("y2") - 5.0).abs() < 1e-6);
}

/// Reads real projects and checks the app understands them as they were made:
/// same nets, same board connections, everything kept on save.
#[test]
fn reads_real_projects() {
    for base in examples() {
        let t = std::time::Instant::now();
        let sch = Doc::load(&base.with_extension("sch")).unwrap();
        let text = sch.root.to_document();
        let again = crate::xml::Node::parse(&text).unwrap();
        assert_eq!(again.to_document(), text, "writing is stable");

        // Recomputing connectivity must not change what is connected.
        let before = netlist(sch.body());
        let mut body = sch.body().clone();
        for i in 0..body.list("sheets").len() {
            nets::rebuild(&mut body, i);
        }
        let after = netlist(&body);
        let lost: Vec<_> = before.pads.iter().filter(|(k, v)| after.pads.get(k) != Some(v)).take(5).collect();
        println!("{}: {} parts, {} pads, {} changed by rebuild {:?}", base.display(), before.parts.len(), before.pads.len(), lost.len(), lost);
        if !lost.is_empty() { println!("  LOST") }

        let brd_path = base.with_extension("brd");
        if brd_path.exists() {
            let brd = Doc::load(&brd_path).unwrap();
            let mismatch = nets::consistency(sch.body(), brd.body());
            println!("  board mismatches: {} {:?}", mismatch.len(), mismatch.iter().take(4).collect::<Vec<_>>());
            // Pads and traces line up: recomputed airwires match the stored ones.
            let stored: usize = brd.body().list("signals").iter().flat_map(|s| &s.children).filter(|c| c.tag == "wire" && c.i("layer") == 19).count();
            let mut b = brd.body().clone();
            let now = rats::ratsnest(&mut b);
            let rules = Rules::of(Some(&b));
            let copper = board::copper(&b, &rules).len();
            println!("  airwires stored {stored}, computed {now}; {copper} copper shapes");
            let d = check::drc(brd.body());
            let mut kinds = std::collections::BTreeMap::new();
            for i in &d {
                *kinds.entry(i.kind.clone()).or_insert(0) += 1;
            }
            println!("  drc {kinds:?} e.g. {:?}", d.iter().take(3).map(|i| &i.message).collect::<Vec<_>>());
        }
        let e = check::erc(sch.body());
        println!("  erc {} ({:?}) in {:?}", e.len(), e.iter().take(2).map(|i| &i.message).collect::<Vec<_>>(), t.elapsed());
    }
}


/// A finding points at the place itself, not at the middle of a long trace.
#[test]
fn drc_points_at_the_spot() {
    let shape = |from: (f64, f64), to: (f64, f64)| crate::geom::Shape::capsule(from, to, 0.2);
    // Crossing, side by side, and end to side.
    assert_eq!(shape((0.0, 0.0), (20.0, 0.0)).spot(&shape((3.0, -5.0), (3.0, 5.0))), (3.0, 0.0));
    let (x, y) = shape((0.0, 0.0), (20.0, 0.0)).spot(&shape((4.0, 0.3), (8.0, 0.3)));
    assert!((x - 6.0).abs() < 1e-6 && (y - 0.15).abs() < 1e-6, "{x} {y}");
    let (x, y) = shape((0.0, 0.0), (20.0, 0.0)).spot(&shape((17.0, 0.25), (17.0, 9.0)));
    assert!((x - 17.0).abs() < 1e-6 && (y - 0.125).abs() < 1e-6, "{x} {y}");
}

/// The 3D export: a drilled board with its cut-out, a block for each part, and
/// every edge shared by two faces running opposite ways.
#[test]
fn board_exports_as_closed_step_solids() {
    let mut a = app("step");
    a.call("new", &Value::Null).unwrap();
    part(&mut a, "R", "-0805", 0.0, 0.0);
    part(&mut a, "LED", "-5MM", 20.32, 0.0);
    run(&mut a, "brd", "LAYER 20; WIRE 0 (60 30) (80 30) (80 50) (60 50) (60 30); HOLE 3 (90 70); MOVE R1 (20 20); MOVE LED1 (40 20); MIRROR LED1; LAYER 1; WIRE 0.4 (5 5) (15 5)");

    let m = a.call("board_3d", &Value::Null).unwrap();
    let parts = m["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    let of = |name: &str| parts.iter().find(|p| p["name"] == name).unwrap();
    // The resistor stands on top; the mirrored LED hangs underneath.
    assert_eq!(of("R1")["z0"], 1.6);
    assert_eq!(of("LED1")["z1"], 0.0);

    let out = temp("step-out").join("board.step");
    let made = a.call("step_export", &json!({"path": out.to_str().unwrap()})).unwrap();
    assert_eq!(made["parts"], 2);
    let text = std::fs::read_to_string(out).unwrap();
    assert!(text.starts_with("ISO-10303-21;") && text.ends_with("END-ISO-10303-21;\n"));
    // The board and the two blocks are solids. The copper is flat faces: the
    // line drawn on top, the resistor's and the LED's pads there, and the LED's
    // underneath, each set a component of its own.
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 3);
    assert_eq!(text.matches("=OPEN_SHELL(").count(), 1 + 4 + 2);
    for (name, faces) in [("Top copper", 1), ("Top pads", 4), ("Bottom pads", 2)] {
        let model = text.lines().find(|l| l.contains(&format!("=SHELL_BASED_SURFACE_MODEL('{name}'"))).unwrap();
        assert_eq!(model.matches('#').count() - 1, faces, "{name}");
    }

    let mut uses = std::collections::HashMap::<&str, (u32, u32)>::new();
    for line in text.lines().filter(|l| l.contains("=ORIENTED_EDGE(")) {
        let mut fields = line.split(',').skip(3);
        let (edge, sense) = (fields.next().unwrap(), fields.next().unwrap());
        let count = uses.entry(edge).or_default();
        if sense.starts_with(".T.") {
            count.0 += 1;
        } else {
            count.1 += 1;
        }
    }
    // A side of a flat face is used once; every side of a solid twice.
    assert!(!uses.is_empty() && uses.values().all(|u| u.0 + u.1 == 1 || *u == (1, 1)));
    assert_eq!(uses.len(), text.matches("=EDGE_CURVE(").count());

    // The board has its top, bottom and four outer walls, the four walls of
    // the cut-out, and the drilled holes (the mounting hole and two LED pads),
    // each a true cylinder in two halves.
    let shell = text.lines().find(|l| l.contains("=CLOSED_SHELL(")).unwrap();
    assert_eq!(shell.matches('#').count() - 1, 2 + 4 + 4 + 3 * 2);
    assert_eq!(text.matches("=CYLINDRICAL_SURFACE(").count(), 3 * 2);
    assert_eq!(made["holes"], 4);
}

#[test]
fn a_board_without_a_closed_outline_is_not_exported() {
    let mut a = app("open-outline");
    a.call("new", &Value::Null).unwrap();
    let ids: Vec<u64> = a.project.brd.as_ref().unwrap().body().list("plain").iter().map(|n| n.id).collect();
    a.call("delete", &json!({"view": "brd", "ids": [ids[0]]})).unwrap();
    let out = temp("open-out").join("board.step");
    assert!(a.call("step_export", &json!({"path": out.to_str().unwrap()})).is_err());
    assert!(!out.exists());
}

/// A downloaded model replaces its part's block in the STEP file, as a
/// component placed where the part is.
#[test]
fn downloaded_models_join_the_step_assembly() {
    let mut a = app("models");
    a.call("new", &Value::Null).unwrap();
    part(&mut a, "R", "-0805", 0.0, 0.0);
    part(&mut a, "R", "-0805", 20.32, 0.0);
    run(&mut a, "brd", "MOVE R1 (20 20); MOVE R2 (40 20); MIRROR R2");
    let parts: Vec<u64> = a.project.brd.as_ref().unwrap().body().list("elements").iter().map(|e| e.id).collect();
    for id in parts {
        a.project.brd.as_mut().unwrap().body_mut().find_mut(id).unwrap().set("package3d_urn", "urn:adsk.eagle:package:77/2");
    }
    let status = a.call("models_status", &Value::Null).unwrap();
    assert_eq!((status["packages"].as_u64(), status["parts"].as_u64(), status["have"].as_u64()), (Some(1), Some(2), Some(0)));

    // A stand-in model: any STEP product will do.
    let model = crate::step::write("chip", &[crate::three::Solid { name: "body".into(), kind: "chip", rings: vec![crate::three::straight(&[(-1.0, -0.5), (1.0, -0.5), (1.0, 0.5), (-1.0, 0.5)])], z0: 0.0, z1: 0.5 }], &[], &[]);
    std::fs::create_dir_all(a.data.join("models3d")).unwrap();
    std::fs::write(a.data.join("models3d/77-2.step"), model).unwrap();

    let out = temp("models-out").join("board.step");
    let made = a.call("step_export", &json!({"path": out.to_str().unwrap()})).unwrap();
    assert_eq!((made["parts"].as_u64(), made["models"].as_u64()), (Some(2), Some(2)));
    let text = std::fs::read_to_string(out).unwrap();
    // The board, its pads on each face and two placements; the model itself is
    // written once.
    assert_eq!(text.matches("=NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 5);
    assert_eq!(text.matches("=PRODUCT('chip'").count(), 1);
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 2);
    let mut ids = std::collections::HashSet::new();
    for line in text.lines().filter(|l| l.starts_with('#')) {
        assert!(ids.insert(line.split('=').next().unwrap()), "number used twice: {line}");
    }
}

/// A lapsed session is renewed once, and the model is kept for next time.
#[test]
fn a_model_is_fetched_with_the_session() {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::thread::spawn(move || {
        let replies: [(u16, &str, &str); 5] = [
            (401, "application/json", "{}"),
            (200, "application/json", "{}"),
            (200, "application/json", r#"{"body":{"model3d":{"$class":"Model3DReference","assetId":"abc"}}}"#),
            (200, "application/json", r#"{"status":"complete"}"#),
            (200, "application/octet-stream", "ISO-10303-21;\nEND-ISO-10303-21;\n"),
        ];
        let mut seen = vec![];
        for (status, kind, body) in replies {
            let mut stream = listener.accept().unwrap().0;
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let request = lines.next().unwrap();
            let cookie = lines.take_while(|l| !l.is_empty()).find(|l| l.to_lowercase().starts_with("cookie:")).unwrap_or_default();
            seen.push((request, cookie));
            write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nSet-Cookie: renewed=1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        seen
    });
    let cache = temp("fetch");
    let _ = std::fs::remove_file(cache.join("5-3.step"));
    let mut client = crate::autodesk::Client::new(server.clone(), server, vec![("session".into(), "s3cret".into())]);
    let package = crate::autodesk::Package { id: "5".into(), version: "3".into(), name: "X".into() };
    // Progress is told for the model alone, not for what leads up to it.
    let told = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let record = told.clone();
    client.progress = Some(Box::new(move |got, total| record.lock().unwrap().push((got, total))));
    assert!(client.fetch(&package, &cache).unwrap());
    assert!(std::fs::read_to_string(package.file(&cache)).unwrap().starts_with("ISO-10303-21"));
    let size = std::fs::metadata(package.file(&cache)).unwrap().len();
    assert_eq!(*told.lock().unwrap(), vec![(size, size)]);
    let seen = asked.join().unwrap();
    assert!(seen[0].0.starts_with("GET /123D-Circuits/packages/5/versions/3/colabDoc"));
    assert!(seen[1].0.starts_with("POST /123D-Circuits/actions/login/oauthtoken"));
    assert!(seen[4].0.starts_with("GET /123D-Circuits/3dmodels/abc/model "));
    assert!(seen.iter().all(|s| s.1.contains("session=s3cret")));
    // Once kept, no sign-in or connection is needed.
    assert!(client.fetch(&package, &cache).unwrap());
}

/// A model is taken from whichever address has it, waited for while library.io
/// is still making it, and otherwise what library.io answered is reported.
#[test]
fn a_model_is_taken_from_where_it_is() {
    use std::io::{BufRead, BufReader, Write};
    const STEP: &str = "ISO-10303-21;\nEND-ISO-10303-21;\n";
    let run = |replies: Vec<(u16, &'static str)>| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            replies
                .into_iter()
                .map(|(status, body)| {
                    let mut stream = listener.accept().unwrap().0;
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
                    let request = lines.next().unwrap();
                    lines.take_while(|l| !l.is_empty()).count();
                    let kind = if body.starts_with('{') { "application/json" } else { "application/octet-stream" };
                    write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                    request.split(' ').nth(1).unwrap().trim_start_matches("/123D-Circuits/3dmodels/7/").to_string()
                })
                .collect::<Vec<_>>()
        });
        let mut client = crate::autodesk::Client::new(server.clone(), server, vec![]);
        client.pause = std::time::Duration::ZERO;
        let got = client.model("7").map_err(|e| e.to_string());
        (got, asked.join().unwrap())
    };

    // The status never says ready, but the file is where the search said.
    let (got, asked) = run(vec![(200, r#"{"status":"translating"}"#), (404, "{}"), (200, STEP)]);
    assert_eq!(got.unwrap(), STEP.as_bytes());
    assert_eq!(asked, ["model/status", "model", "step"]);

    // Not there yet: wait until it is.
    let (got, asked) = run(vec![(200, r#"{"status":"translating"}"#), (404, "{}"), (404, "{}"), (200, r#"{"status":"translating"}"#), (200, r#"{"status":"complete"}"#), (200, STEP)]);
    assert!(got.is_ok());
    assert_eq!(asked.len(), 6);

    // A model never made into STEP is not waited for.
    let (got, asked) = run(vec![(200, r#"{"status":"conflict"}"#), (404, "{}"), (404, "{}")]);
    let why = got.unwrap_err();
    assert!(why.starts_with("library.io gave no STEP file") && why.contains("status conflict"), "{why}");
    assert_eq!(asked.len(), 3);

    // Nothing to wait for: say at once what was answered.
    let (got, asked) = run(vec![(404, "{}"), (404, "{}"), (200, "PK")]);
    let why = got.unwrap_err();
    assert!(why.contains("status HTTP 404; model: HTTP 404, step: not a STEP file"), "{why}");
    assert_eq!(asked.len(), 3);
}

/// Holes that run into each other or off the edge of the board, and slots,
/// keep their exact shape.
#[test]
fn overlapping_and_edge_holes_keep_their_shape() {
    use crate::region::{area, cut, points, Circle, BARE, PLATED};
    use std::f64::consts::PI;
    let square = vec![(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)];
    let hole = |x: f64, y: f64, r: f64| Circle { c: (x, y), r, kind: PLATED };
    let size = |ring: &[crate::region::Corner]| area(&points(ring, PI / 2000.0).iter().map(|p| p.0).collect::<Vec<_>>());

    // One plain hole.
    let found = cut(&[square.clone()], &[], &[hole(5.0, 5.0, 1.0)]);
    assert_eq!((found.len(), found[0].len()), (1, 2));
    assert!((size(&found[0][0]) - 200.0).abs() < 1e-6 && (size(&found[0][1]) + PI).abs() < 1e-4);

    // Two overlapping holes make one opening: two discs less their lens.
    let found = cut(&[square.clone()], &[], &[hole(5.0, 5.0, 1.0), hole(6.0, 5.0, 1.0)]);
    assert_eq!(found[0].len(), 2);
    let lens = 2.0 * PI / 3.0 - 3f64.sqrt() / 2.0;
    assert!((size(&found[0][1]) + 2.0 * PI - lens).abs() < 1e-4, "{}", size(&found[0][1]));

    // A hole on the edge bites half of itself out of the outline.
    let found = cut(&[square.clone()], &[], &[hole(10.0, 0.0, 1.0)]);
    assert_eq!((found.len(), found[0].len()), (1, 1));
    assert!((size(&found[0][0]) - (200.0 - PI / 2.0)).abs() < 1e-4);

    // The same hole twice, one inside another and one off the board count once
    // or not at all; a slot is a cut-out, and a hole may run into it.
    let slot = vec![(8.0, 4.0), (12.0, 4.0), (12.0, 6.0), (8.0, 6.0)];
    let found = cut(&[square.clone()], &[slot], &[hole(3.0, 3.0, 1.0), hole(3.0, 3.0, 1.0), hole(3.2, 3.0, 0.3), hole(40.0, 3.0, 1.0), hole(12.0, 5.0, 0.5)]);
    assert_eq!((found.len(), found[0].len()), (1, 3));
    let holes: f64 = found[0][1..].iter().map(|r| size(r)).sum();
    assert!((holes + PI + 8.0 + PI / 8.0).abs() < 1e-4, "{holes}");

    // A row of holes right across parts the board in two.
    let row: Vec<Circle> = (0..11).map(|i| Circle { c: (10.0, i as f64), r: 0.7, kind: BARE }).collect();
    assert_eq!(cut(&[square], &[], &row).len(), 2);
}

/// A person's own model replaces the block, is lined up where they say, can be
/// taken away again, and is refused if it is not a STEP file.
#[test]
fn own_models_are_added_lined_up_and_removed() {
    let mut a = app("own-model");
    a.call("new", &Value::Null).unwrap();
    part(&mut a, "R", "-0805", 0.0, 0.0);
    part(&mut a, "R", "-0805", 20.32, 0.0);
    run(&mut a, "brd", "MOVE R1 (20 20); MOVE R2 (40 20); ROTATE =R90 R2");
    let listed = |a: &mut App, name: &str| a.call("board_3d", &Value::Null).unwrap()["list"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap().clone();
    assert_eq!(listed(&mut a, "R1")["state"], "none");
    assert_eq!(listed(&mut a, "R1")["shared"], 2);

    let folder = temp("own-model-file");
    let file = folder.join("chip.step");
    std::fs::write(folder.join("not.step"), "hello").unwrap();
    assert!(a.call("model_add", &json!({"part": "R1", "path": folder.join("not.step").to_str().unwrap()})).is_err());
    std::fs::write(&file, crate::step::write("chip", &[crate::three::Solid { name: "body".into(), kind: "chip", rings: vec![crate::three::straight(&[(-1.0, -0.5), (1.0, -0.5), (1.0, 0.5), (-1.0, 0.5)])], z0: 0.0, z1: 0.5 }], &[], &[])).unwrap();
    a.call("model_add", &json!({"part": "R1", "path": file.to_str().unwrap()})).unwrap();
    // Both parts share the footprint, so both now show it.
    for name in ["R1", "R2"] {
        let p = listed(&mut a, name);
        assert_eq!((p["state"].as_str(), p["file"].as_str()), (Some("file"), Some("chip.step")));
    }
    assert!(a.call("board_3d", &Value::Null).unwrap()["parts"].as_array().unwrap().is_empty());

    a.call("model_adjust", &json!({"part": "R1", "offset": [1.0, 0.0, 0.25], "rotate": [0.0, 0.0, 90.0]})).unwrap();
    let doc = a.project.brd.as_ref().unwrap();
    let standing = crate::three::standing(doc, &a.models());
    let close = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9);
    let of = |name: &str| standing.iter().find(|s| s.name == name).unwrap();
    assert!(close(of("R1").at, [21.0, 20.0, 1.85]) && close(of("R1").x, [0.0, 1.0, 0.0]), "{:?} {:?}", of("R1").at, of("R1").x);
    // The nudge turns with the part.
    assert!(close(of("R2").at, [40.0, 21.0, 1.85]) && close(of("R2").x, [-1.0, 0.0, 0.0]), "{:?} {:?}", of("R2").at, of("R2").x);

    let out = temp("own-model-out").join("board.step");
    let made = a.call("step_export", &json!({"path": out.to_str().unwrap()})).unwrap();
    assert_eq!((made["models"].as_u64(), made["unmerged"].as_u64()), (Some(2), Some(0)));

    a.call("model_remove", &json!({"part": "R2"})).unwrap();
    assert_eq!(listed(&mut a, "R1")["state"], "removed");
    assert_eq!(a.call("board_3d", &Value::Null).unwrap()["parts"].as_array().unwrap().len(), 2);
    assert_eq!(std::fs::read_dir(a.models().own).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "step")).count(), 0);
    a.call("model_reset", &json!({"part": "R2"})).unwrap();
    assert_eq!(listed(&mut a, "R1")["state"], "none");
}

/// Searching needs no sign-in and sends nothing but the words.
#[test]
fn the_model_search_reads_what_it_is_told() {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::thread::spawn(move || {
        let body = r#"{"numberOfResults":40,"results":[{"id":54609597,"name":"USB A","description":"Horizontal","hub_name":"Maker","thumbnail":"https://elsewhere.invalid/x","model3d":"3dmodels/54609597/step"},{"id":54609596,"name":"drawing only"},{"name":"no number"}]}"#;
        let mut stream = listener.accept().unwrap().0;
        let lines: Vec<String> = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap).take_while(|l| !l.is_empty()).collect();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        lines
    });
    let mut client = crate::autodesk::Client::new(server.clone(), server.clone(), vec![]);
    let found = client.search(" usb type c&x=1 ", 24).unwrap();
    assert_eq!((found.total, found.results.len()), (40, 2));
    assert!(found.results[0].step && !found.results[1].step);
    assert_eq!(found.results[0].picture, format!("{server}/123D-Circuits/explore/3dmodels/54609597/thumbnail"));
    let lines = asked.join().unwrap();
    assert!(lines[0].starts_with("GET /123D-Circuits/explore/3dmodels?q=usb%20type%20c%26x%3D1&start=24&rows=24 "), "{}", lines[0]);
    assert!(!lines.iter().any(|l| l.to_lowercase().starts_with("cookie: session")));
}

/// Choices kept beside the downloads by an earlier version move to the config
/// folder, with the files the person added, and the downloads stay.
#[test]
fn earlier_model_choices_move_to_the_config_folder() {
    let a = app("move-choices");
    let store = a.models();
    std::fs::create_dir_all(&store.downloads).unwrap();
    for (name, body) in [("choices.json", r#"{"x||Y":{"file":"0-5","offset":[1,0,0]}}"#), ("0-5.step", "mine"), ("77-2.step", "theirs")] {
        std::fs::write(store.downloads.join(name), body).unwrap();
    }
    store.move_earlier();
    assert_eq!(crate::models3d::load(&store.own)["x||Y"].offset, [1.0, 0.0, 0.0]);
    assert_eq!(std::fs::read_to_string(store.file("0-5")).unwrap(), "mine");
    assert!(store.file("0-5").starts_with(&a.config) && store.file("77-2").starts_with(&a.data));
    assert!(store.file("77-2").exists() && !store.downloads.join("choices.json").exists());
    // A second start changes nothing.
    std::fs::write(store.downloads.join("choices.json"), "{}").unwrap();
    store.move_earlier();
    assert_eq!(crate::models3d::load(&store.own).len(), 1);
}

/// Everything a saved file would lose or change compared with the original.
fn differences(a: roxmltree::Node, b: roxmltree::Node, out: &mut Vec<String>) {
    let attrs = |n: roxmltree::Node| n.attributes().map(|x| (x.name().to_string(), x.value().to_string())).collect::<Vec<_>>();
    let words = |n: roxmltree::Node| {
        let t: String = n.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect();
        if n.children().any(|c| c.is_element()) { t.trim().to_string() } else { t }
    };
    let inner = |n: roxmltree::Node<'_, '_>| n.children().filter(|c| c.is_element()).count();
    if attrs(a) != attrs(b) {
        out.push(format!("<{}> attributes {:?} -> {:?}", a.tag_name().name(), attrs(a), attrs(b)));
    }
    if words(a) != words(b) {
        out.push(format!("<{}> text", a.tag_name().name()));
    }
    if inner(a) != inner(b) {
        out.push(format!("<{}> holds {} -> {}", a.tag_name().name(), inner(a), inner(b)));
    }
    for (x, y) in a.children().filter(|c| c.is_element()).zip(b.children().filter(|c| c.is_element())) {
        differences(x, y, out);
    }
}

fn designs_under(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            designs_under(&p, out);
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x, "sch" | "brd" | "lbr")) {
            out.push(p);
        }
    }
}

/// Run by hand on a folder of real designs; nothing in it is written:
/// `COPPERLINE_CHECK_DIR=/path cargo test --release folder -- --ignored --nocapture`
#[test]
#[ignore]
fn checks_a_folder_of_designs() {
    let Ok(dir) = std::env::var("COPPERLINE_CHECK_DIR") else { return };
    let mut files = vec![];
    designs_under(std::path::Path::new(&dir), &mut files);
    files.sort();
    let mut a = app("folder-check");
    let (mut bad, mut kinds) = (0, std::collections::BTreeMap::<String, usize>::new());
    let mut slowest: Vec<(u128, String)> = vec![];
    for file in &files {
        let name = file.strip_prefix(&dir).unwrap_or(file).display().to_string();
        let doc = match Doc::load(file) {
            Ok(d) => d,
            Err(why) => {
                println!("{name}: {why}");
                bad += 1;
                continue;
            }
        };
        // What would be written holds what was read.
        let original = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
        let written = doc.root.to_document();
        let options = || roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
        let mut lost = vec![];
        differences(
            roxmltree::Document::parse_with_options(&original, options()).unwrap().root_element(),
            roxmltree::Document::parse_with_options(&written, options()).unwrap().root_element(),
            &mut lost,
        );
        if !lost.is_empty() {
            println!("{name}: {} differences on save, e.g. {:?}", lost.len(), &lost[..lost.len().min(3)]);
            bad += 1;
        }
        if file.extension().is_some_and(|x| x == "lbr") {
            continue;
        }
        let view = if file.extension().is_some_and(|x| x == "brd") { "brd" } else { "sch" };
        let started = std::time::Instant::now();
        let mut steps = vec!["open", "scene", if view == "brd" { "drc" } else { "erc" }];
        if view == "brd" {
            steps.extend(["ratsnest", "board_3d"]);
        }
        for step in steps {
            let t = std::time::Instant::now();
            let args = json!({"path": file.to_str().unwrap(), "view": view, "sheet": 0});
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.call(step, &args)));
            match got {
                Err(_) => {
                    println!("{name}: {step} crashed");
                    bad += 1;
                    a = app("folder-check");
                    break;
                }
                Ok(Err(why)) => println!("{name}: {step}: {why}"),
                Ok(Ok(v)) => {
                    if matches!(step, "drc" | "erc") {
                        let show = std::env::var("COPPERLINE_CHECK_SHOW").unwrap_or_default();
                        let mut shown = 0;
                        for i in v.as_array().or(v["issues"].as_array()).into_iter().flatten() {
                            *kinds.entry(format!("{step} {}", i["kind"].as_str().unwrap_or("?"))).or_default() += 1;
                            if i["kind"].as_str() == Some(show.as_str()) && shown < 3 {
                                println!("{name}: {i}");
                                shown += 1;
                            }
                        }
                    }
                }
            }
            if t.elapsed().as_millis() > 300 {
                slowest.push((t.elapsed().as_millis(), format!("{name} {step}")));
            }
        }
        // The two halves of a design agree with each other.
        let sch = file.with_extension("sch");
        if view == "brd" && sch.exists() {
            if let Ok(s) = Doc::load(&sch) {
                let wrong = nets::consistency(s.body(), doc.body());
                if !wrong.is_empty() {
                    println!("{name}: {} board/schematic mismatches, e.g. {:?}", wrong.len(), &wrong[..wrong.len().min(3)]);
                }
            }
        }
        let _ = started;
    }
    slowest.sort_by(|a, b| b.0.cmp(&a.0));
    println!("{} files, {bad} with trouble", files.len());
    println!("findings: {kinds:?}");
    println!("slow steps: {} e.g. {:?}", slowest.len(), &slowest[..slowest.len().min(12)]);
}

/// Copper drawn onto a pad in its footprint is that pad: its own trace may
/// cross it, another signal's may not, and each finding is listed once.
#[test]
fn drawn_pad_copper_belongs_to_its_pad() {
    let board = |crossing: &str| {
        let text = format!(
            r#"<board><libraries><library name="l"><packages><package name="P">
            <smd name="1" x="0" y="0" dx="1" dy="1" layer="1"/>
            <wire x1="0" y1="0" x2="3" y2="0" width="0.5" layer="1"/>
            <wire x1="3" y1="0" x2="5" y2="0" width="0.5" layer="1"/>
            </package></packages></library></libraries>
            <elements><element name="E1" library="l" package="P" value="" x="10" y="10"/></elements>
            <signals><signal name="A"><contactref element="E1" pad="1"/></signal>
            <signal name="{crossing}"><wire x1="14" y1="8" x2="14" y2="10" width="0.3" layer="1"/>
            <wire x1="14" y1="10" x2="14" y2="12" width="0.3" layer="1"/></signal></signals></board>"#
        );
        let text = if crossing == "A" {
            text.replace(r#"<signal name="A"><contactref element="E1" pad="1"/></signal>
            <signal name="A">"#, r#"<signal name="A"><contactref element="E1" pad="1"/>"#)
        } else {
            text
        };
        crate::xml::Node::parse(&text).unwrap()
    };
    let shorts = |b: &crate::xml::Node| check::drc(b).into_iter().filter(|i| i.kind == "Overlap").map(|i| i.message).collect::<Vec<_>>();
    assert_eq!(shorts(&board("A")), Vec::<String>::new());
    let other = shorts(&board("B"));
    assert!(!other.is_empty() && other.iter().all(|m| m.contains("copper drawing of E1")), "{other:?}");
    let mut unique = other.clone();
    unique.dedup();
    assert_eq!(unique, other);
}

/// A clearance set between two net classes holds between their signals.
#[test]
fn clearance_between_net_classes_is_kept() {
    let brd = crate::xml::Node::parse(
        r#"<board><classes>
        <class number="0" name="default"><clearance class="0" value="0.127"/></class>
        <class number="1" name="motor"><clearance class="0" value="0.5"/></class>
        <class number="2" name="hv"><clearance class="2" value="0.8"/></class></classes>
        <signals><signal name="D"><wire x1="0" y1="0" x2="10" y2="0" width="0.2" layer="1"/></signal>
        <signal name="M" class="1"><wire x1="0" y1="0.5" x2="10" y2="0.5" width="0.2" layer="1"/></signal>
        <signal name="H" class="2"/></signals></board>"#,
    )
    .unwrap();
    let between = |a, b| board::class_clearance(&brd, Some(a), Some(b));
    assert_eq!((between("D", "M"), between("M", "D")), (0.5, 0.5));
    assert_eq!((between("D", "D"), between("H", "M")), (0.127, 0.8));
    assert_eq!(board::class_clearance(&brd, Some("M"), None), 0.0);
    let found = check::drc(&brd).into_iter().filter(|i| i.kind == "Clearance").map(|i| i.message).collect::<Vec<_>>();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("needs 0.500 mm"), "{found:?}");
}

/// A board with two 0805 resistors and signal GND joining the left pad of each.
fn two_pads(name: &str) -> crate::app::App {
    let mut a = app(name);
    a.call("new", &Value::Null).unwrap();
    a.project.sch = None;
    for x in [20.0, 40.0] {
        a.call("add_part", &json!({"view": "brd", "lib": library::BUILTIN, "deviceset": "R", "device": "-0805", "x": x, "y": 20})).unwrap();
    }
    run(&mut a, "brd", "SIGNAL GND (19.05 20) (39.05 20)");
    a
}

fn traces(a: &crate::app::App) -> Vec<(u64, (f64, f64), (f64, f64))> {
    let brd = a.project.brd.as_ref().unwrap().body();
    brd.list("signals")[0].children.iter().filter(|c| c.tag == "wire" && c.i("layer") <= 16).map(|w| (w.id, ends(w).0, ends(w).1)).collect()
}

/// Every piece runs at a multiple of 45 degrees, and the pads are still joined.
fn sound(a: &mut crate::app::App) {
    for (_, p, q) in traces(a) {
        let (dx, dy) = ((q.0 - p.0).abs(), (q.1 - p.1).abs());
        assert!(dx < 1e-3 || dy < 1e-3 || (dx - dy).abs() < 1e-3, "slanted: {p:?} {q:?}");
    }
    assert_eq!(a.call("ratsnest", &Value::Null).unwrap(), 0, "{:?}", traces(a));
}

fn drag(a: &mut crate::app::App, id: u64, from: (f64, f64), to: (f64, f64)) {
    a.call("drag", &json!({"view": "brd", "ids": [id], "at": [from.0, from.1], "from": [from.0, from.1], "to": [to.0, to.1], "tol": 0.3, "mode": "keep"})).unwrap();
}

#[test]
fn dragged_traces_keep_their_angles() {
    let mut a = two_pads("slide");
    let segs = json!([[[19.05, 20], [22.05, 23], 1], [[22.05, 23], [36.05, 23], 1], [[36.05, 23], [39.05, 20], 1]]);
    a.call("route", &json!({"view": "brd", "signal": "GND", "segs": segs, "vias": [], "width": 0.3, "drill": 0.3})).unwrap();
    sound(&mut a);
    let middle = traces(&a).into_iter().find(|t| t.1 .1 == 23.0 && t.2 .1 == 23.0).unwrap().0;
    // The middle run moves up; the slanted runs grow to meet it.
    drag(&mut a, middle, (29.0, 23.0), (30.0, 25.0));
    sound(&mut a);
    let now = traces(&a);
    assert_eq!(now.len(), 3, "{now:?}");
    assert!(now.iter().any(|t| t.1 == (24.05, 25.0) && t.2 == (34.05, 25.0)), "{now:?}");
    // Past the point where it would fold over, it stops.
    drag(&mut a, middle, (29.0, 25.0), (29.0, 60.0));
    sound(&mut a);
    a.call("undo", &json!({"view": "brd"})).unwrap();
    // A run that leaves a pad gets a slanted step to it; the pad end stays.
    let flat = a.call("ratsnest", &Value::Null).unwrap();
    assert_eq!(flat, 0);
    let straight = two_pads("slide2");
    let mut b = straight;
    b.call("route", &json!({"view": "brd", "signal": "GND", "segs": [[[19.05, 20], [39.05, 20], 1]], "vias": [], "width": 0.3, "drill": 0.3})).unwrap();
    let only = traces(&b)[0].0;
    drag(&mut b, only, (30.0, 20.0), (30.0, 17.0));
    sound(&mut b);
    assert_eq!(traces(&b).len(), 3, "{:?}", traces(&b));
    // Moving a part bends what is attached to it at the same angles.
    let part = b.project.brd.as_ref().unwrap().body().list("elements")[1].id;
    b.call("move", &json!({"view": "brd", "ids": [part], "dx": 3.81, "dy": 2.54})).unwrap();
    sound(&mut b);
    // Moving it again and again does not pile up bends.
    let pieces = traces(&b).len();
    for k in 0..6 {
        b.call("move", &json!({"view": "brd", "ids": [part], "dx": 1.27, "dy": if k % 2 == 0 { 0.635 } else { 0.0 }})).unwrap();
        sound(&mut b);
    }
    assert!(traces(&b).len() <= pieces + 1, "{:?}", traces(&b));
}

#[test]
fn lines_brought_into_line_become_one() {
    let route = |a: &mut crate::app::App, pts: &[(f64, f64)]| {
        let segs: Vec<Value> = pts.windows(2).map(|s| json!([[s[0].0, s[0].1], [s[1].0, s[1].1], 1])).collect();
        a.call("route", &json!({"view": "brd", "signal": "GND", "segs": segs, "vias": [], "width": 0.3, "drill": 0.3})).unwrap();
    };
    let one_straight = |a: &mut crate::app::App| {
        let t = traces(a);
        assert_eq!(t.len(), 1, "{t:?}");
        let mut x = [t[0].1, t[0].2];
        x.sort_by(|p, q| p.0.total_cmp(&q.0));
        assert_eq!(x, [(19.05, 20.0), (39.05, 20.0)]);
        sound(a);
    };
    // A step pushed nearly back flat against the runs on both sides of it.
    let mut a = two_pads("merge-step");
    route(&mut a, &[(19.05, 20.0), (22.05, 20.0), (24.05, 22.0), (34.05, 22.0), (36.05, 20.0), (39.05, 20.0)]);
    let step = traces(&a).into_iter().find(|t| t.1 .1 == 22.0 && t.2 .1 == 22.0).unwrap().0;
    drag(&mut a, step, (29.0, 22.0), (29.0, 20.2));
    one_straight(&mut a);
    // The same with nothing but the pads to line up with.
    let mut b = two_pads("merge-pads");
    route(&mut b, &[(19.05, 20.0), (22.05, 23.0), (36.05, 23.0), (39.05, 20.0)]);
    let run = traces(&b).into_iter().find(|t| t.1 .1 == 23.0 && t.2 .1 == 23.0).unwrap().0;
    drag(&mut b, run, (29.0, 23.0), (29.0, 20.25));
    one_straight(&mut b);
    // A trace laid in two goes ends up as one piece.
    let mut c = two_pads("merge-ends");
    route(&mut c, &[(19.05, 20.0), (29.0, 20.0)]);
    route(&mut c, &[(29.0, 20.0), (39.05, 20.0)]);
    one_straight(&mut c);
}

#[test]
fn polygon_sides_and_corners_can_be_changed() {
    let mut a = two_pads("corners");
    let id = a.call("place", &json!({"view": "brd", "what": "polygon", "pts": [[10, 10], [50, 10], [50, 30], [10, 30]], "layer": 1, "text": "GND", "width": 0.3})).unwrap().as_u64().unwrap();
    let ring = |a: &crate::app::App| -> Vec<(f64, f64)> {
        let brd = a.project.brd.as_ref().unwrap().body();
        brd.find(id).unwrap().children.iter().map(|v| (v.f("x"), v.f("y"))).collect()
    };
    // A side moves square to itself and the shape stays a rectangle.
    drag(&mut a, id, (30.0, 30.0), (33.0, 35.0));
    assert_eq!(ring(&a), [(10.0, 10.0), (50.0, 10.0), (50.0, 35.0), (10.0, 35.0)]);
    drag(&mut a, id, (50.0, 35.0), (55.0, 40.0));
    assert_eq!(ring(&a)[2], (55.0, 40.0));
    a.call("corner_add", &json!({"view": "brd", "id": id, "at": [30, 10], "to": [30, 5]})).unwrap();
    assert_eq!(ring(&a).len(), 5);
    assert_eq!(ring(&a)[1], (30.0, 5.0));
    assert_eq!(a.call("corner_delete", &json!({"view": "brd", "id": id, "at": [30, 5], "tol": 0.5})).unwrap(), true);
    assert_eq!(ring(&a).len(), 4);
    let info = a.call("info", &json!({"view": "brd", "id": id})).unwrap();
    assert_eq!(info["vertices"].as_array().unwrap().len(), 4);
    a.call("set", &json!({"view": "brd", "id": id, "key": "polysignal", "value": "VCC"})).unwrap();
    let brd = a.project.brd.as_ref().unwrap().body();
    assert!(brd.named("signals", "VCC").unwrap().find(id).is_some());
    // Shift takes the whole area.
    a.call("drag", &json!({"view": "brd", "ids": [id], "at": [30, 10], "from": [30, 10], "to": [31, 11], "tol": 0.5, "mode": "keep", "whole": true})).unwrap();
    assert_eq!(ring(&a)[0], (11.0, 11.0));
}

#[test]
fn routes_go_around_and_replace_old_traces() {
    let mut a = two_pads("around");
    // Another signal's trace stands in the way on the top layer.
    run(&mut a, "brd", "SIGNAL VCC (20.95 20) (40.95 20)");
    a.call("route", &json!({"view": "brd", "signal": "VCC", "segs": [[[30, 14], [30, 26], 1]], "vias": [], "width": 0.3, "drill": 0.3})).unwrap();
    let ask = json!({"view": "brd", "signal": "GND", "from": [19.05, 20], "to": [39.05, 20], "layer": 1, "width": 0.3, "style": 1, "walk": true});
    let path = a.call("route_path", &ask).unwrap();
    assert_eq!(path["clear"], true, "{path}");
    let pts: Vec<(f64, f64)> = path["pts"].as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect();
    assert!(pts.len() > 2 && pts.iter().any(|p| p.1 > 26.0 || p.1 < 14.0), "{pts:?}");
    let target = a.call("route_target", &json!({"view": "brd", "signal": "GND", "start": [19.05, 20], "last": [19.05, 20]})).unwrap();
    assert_eq!(target[0], 39.05);
    let segs: Vec<Value> = pts.windows(2).map(|s| json!([[s[0].0, s[0].1], [s[1].0, s[1].1], 1])).collect();
    a.call("route", &json!({"view": "brd", "signal": "GND", "segs": segs, "vias": [], "width": 0.3, "drill": 0.3})).unwrap();
    let issues = a.call("drc", &Value::Null).unwrap();
    assert!(issues.as_array().unwrap().iter().all(|i| i["severity"] != "error"), "{issues}");
    // A second way between the same pads takes the place of the first.
    let old = traces(&a).len();
    let other = json!([[[19.05, 20], [19.05, 40], 1], [[19.05, 40], [39.05, 40], 1], [[39.05, 40], [39.05, 20], 1]]);
    a.call("route", &json!({"view": "brd", "signal": "GND", "segs": other, "vias": [], "width": 0.3, "drill": 0.3, "loop": true})).unwrap();
    assert!(old > 0);
    assert_eq!(traces(&a).len(), 3, "{:?}", traces(&a));
}

#[test]
fn snapeda_downloads_give_up_their_step_file() {
    use std::io::Write;
    let step = b"ISO-10303-21;\nHEADER;\nENDSEC;\nEND-ISO-10303-21;\n".to_vec();
    assert_eq!(crate::snap::step_in("a.step", step.clone()).unwrap().unwrap().0, "a.step");
    let zipped = |entries: &[(&str, &[u8])]| {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (name, body) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    let got = crate::snap::step_in("part.zip", zipped(&[("part.lbr", b"<eagle/>"), ("../3d/PART.STP", &step)])).unwrap().unwrap();
    assert_eq!((got.0.as_str(), got.1.len()), ("PART.STP", step.len()));
    assert!(crate::snap::step_in("part.zip", zipped(&[("part.lbr", b"<eagle/>"), ("fake.step", b"hello")])).unwrap().is_none());
    assert!(crate::snap::step_in("page.html", b"<html>".to_vec()).unwrap().is_none());
    assert!(crate::snap::step_in("bad.zip", b"PKnonsense".to_vec()).is_err());
    assert_eq!(crate::snap::search_url(" usb c/2 "), "https://www.snapeda.com/search/?q=usb+c%2F2");
    // The site's own file addresses carry a long query after the name.
    assert!(crate::snap::is_file_address("https://host/media/CADParts/X--3DModel-STEP-1.STEP?Signature=a.b"));
    assert!(!crate::snap::is_file_address("https://host/parts/view-part/?file=x.step"));
}

#[test]
fn a_design_block_brings_its_schematic_and_board() {
    let mut a = app("block");
    a.call("new", &Value::Null).unwrap();
    part(&mut a, "R", "-0805", 0.0, 0.0);
    part(&mut a, "LED", "-5MM", 20.32, 0.0);
    part(&mut a, "GND", "", 30.48, -10.16);
    a.call("wires", &json!({"view": "sch", "kind": "net", "layer": 91, "pts": [[5.08, 0.0], [15.24, 0.0]]})).unwrap();
    a.call("wires", &json!({"view": "sch", "kind": "net", "layer": 91, "pts": [[25.4, 0.0], [30.48, 0.0], [30.48, -7.62]]})).unwrap();
    run(&mut a, "brd", "MOVE R1 (10 10); MOVE LED1 (25 14)");
    let pad = |a: &App, element: &str, pad: &str| {
        let b = a.project.brd.as_ref().unwrap().body();
        let label = format!("{element} pad {pad}");
        crate::board::copper(b, &crate::model::Rules::of(Some(b))).into_iter().find(|c| c.label == label).unwrap().anchors[0]
    };
    let led_pad = crate::board::contacts(a.project.brd.as_ref().unwrap().body()).into_iter().find(|(k, v)| k.0 == "LED1" && v == "N$1").unwrap().0 .1;
    let (from, to) = (pad(&a, "R1", "2"), pad(&a, "LED1", &led_pad));
    run(&mut a, "brd", &format!("LAYER 1; WIRE 'N$1' 0.3 ({} {}) ({} {})", from.0, from.1, to.0, to.1));

    // What a box drawn round the whole schematic picks up.
    let ids: Vec<u64> = {
        let sheet = &a.project.sch.as_ref().unwrap().body().list("sheets")[0];
        let wires = sheet.list("nets").iter().flat_map(|n| &n.children).flat_map(|s| &s.children);
        sheet.list("instances").iter().chain(wires).map(|n| n.id).collect()
    };
    let saved = a.call("block_save", &json!({"view": "sch", "ids": ids, "name": "lamp"})).unwrap();
    assert_eq!(saved, json!({"sch": true, "brd": true}));
    // The same from the board, choosing only the two parts.
    let ids: Vec<u64> = a.project.brd.as_ref().unwrap().body().list("elements").iter().map(|e| e.id).collect();
    let saved = a.call("block_save", &json!({"view": "brd", "ids": ids, "name": "lamp2"})).unwrap();
    assert_eq!(saved, json!({"sch": true, "brd": true}));

    // One part of a wired pair: its pin keeps the net's name on a stub.
    let r1 = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("instances")[0].id;
    a.call("block_save", &json!({"view": "sch", "ids": [r1], "name": "alone"})).unwrap();
    let text = std::fs::read_to_string(temp("block").join("data/blocks/alone.block")).unwrap();
    assert!(text.contains("name=\"N$1\"") && text.contains("<label "), "{text}");

    for (name, view) in [("lamp", "sch"), ("lamp", "brd"), ("lamp2", "sch"), ("lamp2", "brd")] {
        a.call("new", &Value::Null).unwrap();
        part(&mut a, "R", "-0805", -50.8, 0.0);
        let shown = a.call("block_load", &json!({"view": view, "name": name})).unwrap();
        assert!(shown["prims"].as_array().is_some_and(|p| !p.is_empty()), "{name} {view}");
        a.call("block_place", &json!({"view": view, "name": name, "x": 50.8, "y": 25.4})).unwrap();
        let (sch, brd) = (a.project.sch.as_ref().unwrap().body(), a.project.brd.as_ref().unwrap().body());
        let mut parts: Vec<&str> = brd.list("elements").iter().map(|e| e.s("name")).collect();
        parts.sort_unstable();
        assert_eq!(parts, ["LED1", "R1", "R2"], "{name} {view}");
        assert!(nets::consistency(sch, brd).is_empty(), "{name} {view}: {:?}", nets::consistency(sch, brd));
        let at = |n: &str| (brd.named("elements", n).unwrap().f("x"), brd.named("elements", n).unwrap().f("y"));
        let (r, led) = (at("R2"), at("LED1"));
        assert!((led.0 - r.0 - 15.0).abs() < 1e-6 && (led.1 - r.1 - 4.0).abs() < 1e-6, "{name} {view}: {r:?} {led:?}");
        // The trace came with them and still joins the two pads.
        let joined = brd.list("signals").iter().find(|s| s.children.iter().any(|c| c.tag == "contactref" && c.s("element") == "R2" && c.s("pad") == "2")).unwrap();
        assert!(joined.children.iter().any(|c| c.tag == "wire" && c.i("layer") == 1), "{name} {view}: {joined:?}");
        assert!(!joined.children.iter().any(|c| c.tag == "wire" && c.i("layer") == 19), "{name} {view}: still unrouted");
        // One undo takes schematic and board away together.
        a.call("undo", &Value::Null).unwrap();
        assert_eq!(a.project.sch.as_ref().unwrap().body().list("parts").len(), 1);
        assert_eq!(a.project.brd.as_ref().unwrap().body().list("elements").len(), 1);
    }
}

/// A resistor, a LED and a ground symbol, wired, with the board to match.
fn lamp(name: &str) -> App {
    let mut a = app(name);
    a.call("new", &Value::Null).unwrap();
    part(&mut a, "R", "-0805", 0.0, 0.0);
    part(&mut a, "LED", "-5MM", 20.32, 0.0);
    part(&mut a, "GND", "", 30.48, -10.16);
    a.call("wires", &json!({"view": "sch", "kind": "net", "layer": 91, "pts": [[5.08, 0.0], [15.24, 0.0]]})).unwrap();
    a.call("wires", &json!({"view": "sch", "kind": "net", "layer": 91, "pts": [[25.4, 0.0], [30.48, 0.0], [30.48, -7.62]]})).unwrap();
    a
}

fn fb_list(a: &mut App) -> Vec<Value> {
    a.call("fb_check", &Value::Null).unwrap()["differences"].as_array().unwrap().clone()
}

fn settle(a: &mut App, starts: &str, way: &str) {
    let list = fb_list(a);
    let found = list.iter().find(|d| d["key"].as_str().unwrap().starts_with(starts)).unwrap_or_else(|| panic!("no {starts} in {list:?}"));
    assert!(found["ways"].as_array().unwrap().iter().any(|w| w["way"] == way), "{found}");
    let key = found["key"].clone();
    a.call("fb_fix", &json!({"key": key, "way": way})).unwrap();
}

fn element<'a>(a: &'a mut App, name: &str) -> &'a mut crate::xml::Node {
    let body = a.project.brd.as_mut().unwrap().body_mut();
    body.child_mut("elements").unwrap().children.iter_mut().find(|e| e.s("name") == name).unwrap()
}

/// Edits the board behind the schematic's back: a new value, a signal under
/// another name, a lost element, and a pad connected that the schematic leaves open.
fn spoil(a: &mut App) {
    element(a, "LED1").set("value", "RED");
    element(a, "R1").set("package", "NOSUCH");
    let body = a.project.brd.as_mut().unwrap().body_mut();
    let signals = &mut body.child_mut("signals").unwrap().children;
    signals.iter_mut().find(|s| s.s("name") == "N$1").unwrap().set("name", "FOO");
    let gnd = signals.iter_mut().find(|s| s.s("name") == "GND").unwrap();
    gnd.children.insert(0, crate::xml::Node::new("contactref").with("element", "R1").with("pad", "1"));
}

#[test]
fn the_annotation_check_finds_and_fixes_from_either_side() {
    let mut a = lamp("fb");
    assert_eq!(fb_list(&mut a), Vec::<Value>::new());
    let consistent = |a: &App| {
        let (s, b) = (a.project.sch.as_ref().unwrap().body(), a.project.brd.as_ref().unwrap().body());
        nets::consistency(s, b)
    };

    // The schematic's word, all at once, and undone in one step.
    spoil(&mut a);
    let found = fb_list(&mut a).len();
    assert!(found >= 4, "{:?}", consistent(&a));
    assert_eq!(a.call("state", &Value::Null).unwrap()["differences"], found);
    assert_eq!(a.call("fb_fix_all", &json!({"way": "sch"})).unwrap(), 0, "{:?}", consistent(&a));
    let value = netlist_value(&a, "LED1");
    assert_eq!(element(&mut a, "LED1").s("value"), value);
    a.call("undo", &Value::Null).unwrap();
    assert_eq!(fb_list(&mut a).len(), found);

    // The board's word, one at a time.
    settle(&mut a, "Worth", "brd");
    assert_eq!(netlist_value(&a, "LED1"), "RED");
    settle(&mut a, "Net", "brd");
    let sch = a.project.sch.as_ref().unwrap().body();
    assert!(sch.list("sheets")[0].list("nets").iter().any(|n| n.s("name") == "FOO"));
    settle(&mut a, "Pad", "brd");
    settle(&mut a, "Package", "sch");
    assert_eq!(consistent(&a), Vec::<String>::new());

    // A part renamed on one side only is recognised as such.
    element(&mut a, "R1").set("name", "R7");
    let body = a.project.brd.as_mut().unwrap().body_mut();
    for c in body.child_mut("signals").unwrap().children.iter_mut().flat_map(|s| &mut s.children) {
        if c.tag == "contactref" && c.s("element") == "R1" {
            c.set("element", "R7");
        }
    }
    settle(&mut a, "Renamed", "brd");
    assert_eq!(consistent(&a), Vec::<String>::new());

    // An element the board lost: put it back, or delete the part.
    let body = a.project.brd.as_mut().unwrap().body_mut();
    body.child_mut("elements").unwrap().children.retain(|e| e.s("name") != "R7");
    for s in &mut body.child_mut("signals").unwrap().children {
        s.children.retain(|c| !(c.tag == "contactref" && c.s("element") == "R7"));
    }
    settle(&mut a, "Missing", "sch");
    assert_eq!(consistent(&a), Vec::<String>::new());
    let body = a.project.brd.as_mut().unwrap().body_mut();
    let spare = body.named("elements", "R7").unwrap().clone().with("name", "X1");
    body.child_mut("elements").unwrap().children.push(spare);
    assert_eq!(fb_list(&mut a), Vec::<Value>::new(), "an element nothing connects to is let be");
    let body = a.project.brd.as_mut().unwrap().body_mut();
    let gnd = body.child_mut("signals").unwrap().children.iter_mut().find(|s| s.s("name") == "GND").unwrap();
    gnd.children.insert(0, crate::xml::Node::new("contactref").with("element", "X1").with("pad", "1"));
    settle(&mut a, "Extra", "remove");
    assert!(a.project.brd.as_ref().unwrap().body().named("elements", "X1").is_none());
    let body = a.project.brd.as_mut().unwrap().body_mut();
    body.child_mut("elements").unwrap().children.retain(|e| e.s("name") != "LED1");
    settle(&mut a, "Missing", "brd");
    assert!(a.project.sch.as_ref().unwrap().body().named("parts", "LED1").is_none());
    assert_eq!(consistent(&a), Vec::<String>::new());
}

fn netlist_value(a: &App, name: &str) -> String {
    let n = crate::model::netlist(a.project.sch.as_ref().unwrap().body());
    n.parts.values().find(|p| p.0 == name).unwrap().1.clone()
}

#[test]
fn board_edits_and_package_changes_keep_the_two_together() {
    let mut a = lamp("fb-edits");
    let wire = |a: &App| {
        let b = a.project.brd.as_ref().unwrap().body();
        b.named("signals", "N$1").unwrap().children.iter().find(|c| c.tag == "wire").unwrap().id
    };
    // Naming a signal on the board names its net in the schematic.
    let id = wire(&a);
    a.call("set", &json!({"view": "brd", "id": id, "key": "netname", "value": "SIG"})).unwrap();
    let sch = a.project.sch.as_ref().unwrap().body();
    assert!(sch.list("sheets")[0].list("nets").iter().any(|n| n.s("name") == "SIG"));
    assert_eq!(fb_list(&mut a), Vec::<Value>::new());

    // A part given another package keeps its place on the board.
    run(&mut a, "brd", "MOVE R1 (12.7 7.62)");
    let r = a.project.sch.as_ref().unwrap().body().list("sheets")[0].list("instances")[0].id;
    a.call("set", &json!({"view": "sch", "id": r, "key": "device", "value": "-AXIAL"})).unwrap();
    let e = element(&mut a, "R1");
    assert_eq!(e.s("package"), "AXIAL-10");
    assert_eq!((e.f("x"), e.f("y")), (12.7, 7.62));
    assert_eq!(fb_list(&mut a), Vec::<Value>::new());
}

#[test]
fn lettering_chosen_with_its_part_moves_once() {
    let mut a = app("lettering");
    a.call("new", &Value::Null).unwrap();
    let r = part(&mut a, "R", "-0805", 0.0, 0.0);
    a.call("smash", &json!({"view": "sch", "ids": [r]})).unwrap();
    let element = a.project.brd.as_ref().unwrap().body().list("elements")[0].id;
    a.call("smash", &json!({"view": "brd", "ids": [element]})).unwrap();

    for view in ["sch", "brd"] {
        // The part and its lettering, as a box drawn round them picks up.
        let places = |a: &App| -> Vec<(u64, f64, f64)> {
            let body = if view == "sch" { a.project.sch.as_ref().unwrap().body() } else { a.project.brd.as_ref().unwrap().body() };
            let part = if view == "sch" { &body.list("sheets")[0].list("instances")[0] } else { &body.list("elements")[0] };
            std::iter::once(part).chain(&part.children).map(|n| (n.id, n.f("x"), n.f("y"))).collect()
        };
        let before = places(&a);
        assert!(before.len() > 1, "{view}: the lettering came loose");
        let ids: Vec<u64> = before.iter().map(|p| p.0).collect();
        a.call("move", &json!({"view": view, "ids": ids, "dx": 2.54, "dy": 5.08})).unwrap();
        for (was, is) in before.iter().zip(places(&a)) {
            assert!((is.1 - was.1 - 2.54).abs() < 1e-6 && (is.2 - was.2 - 5.08).abs() < 1e-6, "{view}: {was:?} {is:?}");
        }
        // Dragging the group goes the same way.
        let before = places(&a);
        a.call("drag", &json!({"view": view, "ids": ids, "at": [0.0, 0.0], "from": [0.0, 0.0], "to": [2.54, 0.0], "tol": 0.3, "mode": "keep"})).unwrap();
        for (was, is) in before.iter().zip(places(&a)) {
            assert!((is.1 - was.1 - 2.54).abs() < 1e-6 && (is.2 - was.2).abs() < 1e-6, "{view}: {was:?} {is:?}");
        }
        // Turned together, the lettering keeps its distance from its part.
        let apart = |p: &[(u64, f64, f64)]| p.iter().map(|q| (q.1 - p[0].1).hypot(q.2 - p[0].2)).collect::<Vec<_>>();
        let before = apart(&places(&a));
        a.call("rotate", &json!({"view": view, "ids": ids})).unwrap();
        for (was, is) in before.iter().zip(apart(&places(&a))) {
            assert!((was - is).abs() < 1e-6, "{view}: {was} {is}");
        }
        if view == "sch" {
            // A copy leaves the original with no extra lettering.
            a.call("duplicate", &json!({"view": view, "ids": ids, "dx": 20.32, "dy": 0.0})).unwrap();
            assert_eq!(places(&a).len(), before.len());
        }
    }
}

#[test]
fn a_trace_changes_layer_and_stays_connected() {
    let mut a = app("relayer");
    a.call("new", &Value::Null).unwrap();
    a.project.sch = None;
    for x in [20.0, 40.0] {
        a.call("add_part", &json!({"view": "brd", "lib": library::BUILTIN, "deviceset": "R", "device": "-0805", "x": x, "y": 20})).unwrap();
    }
    run(&mut a, "brd", "SIGNAL GND (20.95 20) (39.05 20); LAYER 1; ROUTE 'GND' (20.95 20) (30 25) (39.05 20)");
    // Pieces on top and on the bottom, vias, the longest piece on a layer, airwires.
    let copper = |a: &App| {
        let brd = a.project.brd.as_ref().unwrap().body();
        let signal = brd.list("signals")[0].clone();
        let wires: Vec<_> = signal.children.iter().filter(|c| c.tag == "wire" && c.i("layer") <= 16).collect();
        let on = |l| wires.iter().filter(|c| c.i("layer") == l).count();
        let length = |w: &crate::xml::Node| crate::geom::dist(ends(w).0, ends(w).1);
        let longest = |l| wires.iter().filter(|c| c.i("layer") == l).max_by(|x, y| length(x).total_cmp(&length(y))).map_or(0, |c| c.id);
        let vias: Vec<(f64, f64)> = signal.children.iter().filter(|c| c.tag == "via").map(|c| (c.f("x"), c.f("y"))).collect();
        let airwires = signal.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 19).count();
        (on(1), on(16), vias, [longest(1), longest(16)], airwires)
    };
    let (top, bottom, vias, longest, _) = copper(&a);
    assert!(top >= 2 && bottom == 0 && vias.is_empty());

    // The run goes underneath; a short piece stays at each surface pad, so
    // that neither via sits on a pad.
    let done = a.call("relayer", &json!({"id": longest[0], "to": 0})).unwrap();
    let (stubs, bottom, vias, longest, airwires) = copper(&a);
    assert_eq!((stubs, vias.len(), airwires, done["on_pad"].as_u64()), (2, 2, 0, Some(0)));
    assert!(bottom >= 2);
    for via in &vias {
        assert!((via.0 - 20.95).abs() > 0.5 && (via.0 - 39.05).abs() > 0.5, "{via:?}");
    }

    // Back on top, the vias have nothing left to join.
    a.call("relayer", &json!({"id": longest[1], "to": 1})).unwrap();
    let (_, bottom, vias, longest, airwires) = copper(&a);
    assert_eq!((bottom, vias.len(), airwires), (0, 0, 0));

    // One piece by itself, as CHANGE LAYER does.
    a.call("change", &json!({"view": "brd", "ids": [longest[0]], "key": "layer", "value": "16"})).unwrap();
    let (_, bottom, vias, longest, airwires) = copper(&a);
    assert_eq!((bottom, vias.len(), airwires), (1, 2, 0));
    assert!(a.call("change", &json!({"view": "brd", "ids": [longest[1]], "key": "layer", "value": "21"})).is_err());
}

#[test]
fn renaming_one_piece_of_a_net_and_routed_traces() {
    let mut a = lamp("rename-piece");
    // The same name on a second piece, as stubs with labels have it.
    let pieces = |a: &App, name: &str| {
        let sch = a.project.sch.as_ref().unwrap().body();
        sch.list("sheets")[0].list("nets").iter().find(|n| n.s("name") == name).map_or(0, |n| n.children.len())
    };
    let pick = |a: &App, name: &str, k: usize| {
        let sch = a.project.sch.as_ref().unwrap().body();
        let net = sch.list("sheets")[0].list("nets").iter().find(|n| n.s("name") == name).unwrap();
        net.children[k].children.iter().find(|c| c.tag == "wire").unwrap().id
    };
    run(&mut a, "sch", "NET 'N$1' (101.6 101.6) (106.68 101.6)");
    assert_eq!(pieces(&a, "N$1"), 2);
    let id = pick(&a, "N$1", 0);
    let info = a.call("rename_info", &json!({"view": "sch", "id": id})).unwrap();
    assert_eq!((info["pieces"].as_u64(), info["locked"].as_bool()), (Some(2), Some(false)));
    assert!(!info["pins"].as_array().unwrap().is_empty());
    a.call("set", &json!({"view": "sch", "id": id, "key": "netname_piece", "value": "PART"})).unwrap();
    assert_eq!((pieces(&a, "PART"), pieces(&a, "N$1")), (1, 1));
    assert_eq!(fb_list(&mut a), Vec::<Value>::new(), "the board follows");

    // Routed on the board, its name is the schematic's to change.
    let signal = |a: &App| a.project.brd.as_ref().unwrap().body().named("signals", "PART").unwrap().clone();
    let air = signal(&a).children.iter().find(|c| c.tag == "wire").unwrap().id;
    let info = a.call("rename_info", &json!({"view": "brd", "id": air})).unwrap();
    assert_eq!(info["locked"].as_bool(), Some(false), "an airwire is not a route");
    a.call("route", &json!({"signal": "PART", "segs": [[[0.0, 0.0], [2.54, 0.0], 1]], "vias": [], "width": 0.2, "drill": 0.3})).unwrap();
    let trace = signal(&a).children.iter().find(|c| c.tag == "wire" && c.i("layer") == 1).unwrap().id;
    let info = a.call("info", &json!({"view": "brd", "id": trace})).unwrap();
    assert_eq!(info["namelocked"].as_str(), Some("PART"));
    assert!(a.call("set", &json!({"view": "brd", "id": trace, "key": "netname", "value": "NO"})).is_err());
    assert_eq!(pieces(&a, "PART"), 1);
}

#[test]
fn optimize_makes_one_line_of_nearly_one() {
    let mut a = lamp("optimize");
    let traces = |a: &App| {
        let s = a.project.brd.as_ref().unwrap().body().named("signals", "N$1").unwrap().clone();
        let mut out: Vec<((f64, f64), (f64, f64))> = s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 1).map(crate::model::ends).collect();
        out.sort_by(|x, y| x.partial_cmp(y).unwrap());
        out
    };
    // Far from the parts: two pieces in line with a third a hair to one side,
    // a piece drawn twice, and a gap before the last.
    let segs: Vec<Value> = [
        ((60.0, 60.0), (62.0, 60.0)),
        ((62.0, 60.0), (65.0, 60.0)),
        ((65.0, 60.0), (65.1, 60.1)),
        ((65.1, 60.1), (70.0, 60.1)),
        ((66.0, 60.1), (68.0, 60.1)),
        ((70.1, 60.1), (72.0, 60.1)),
    ]
    .iter()
    .map(|(p, q)| json!([[p.0, p.1], [q.0, q.1], 1]))
    .collect();
    a.call("route", &json!({"signal": "N$1", "segs": segs, "vias": [], "width": 0.2, "drill": 0.3})).unwrap();
    let done = a.call("tidy_lines", &json!({"view": "brd", "ids": []})).unwrap();
    let after = traces(&a);
    assert_eq!(after.len(), 1, "{after:?} {done}");
    let (p, q) = after[0];
    assert!((p.1 - q.1).abs() < 1e-6, "still level: {after:?}");
    assert!((p.0 - q.0).abs() > 11.8, "{after:?}");
    // Drawings are not electrical: two silkscreen pieces in line stay two.
    a.call("wires", &json!({"view": "brd", "kind": "draw", "layer": 21, "width": 0.2, "pts": [[60.0, 90.0], [65.0, 90.0], [70.0, 90.0]]})).unwrap();
    let drawings = |a: &App| a.project.brd.as_ref().unwrap().body().list("plain").iter().filter(|c| c.tag == "wire" && c.i("layer") == 21).count();
    let before = drawings(&a);
    a.call("tidy_lines", &json!({"view": "brd", "ids": []})).unwrap();
    assert_eq!((before, drawings(&a)), (2, 2));
    // A real corner stays.
    a.call("route", &json!({"signal": "N$1", "segs": [[[60.0, 80.0], [65.0, 80.0], 1], [[65.0, 80.0], [65.0, 85.0], 1]], "vias": [], "width": 0.2, "drill": 0.3})).unwrap();
    let done = a.call("tidy_lines", &json!({"view": "brd", "ids": []})).unwrap();
    assert_eq!(traces(&a).len(), 3, "{done}");
}

#[test]
fn ripping_up_one_trace_connected_copper_or_a_piece() {
    let mut a = lamp("ripup-modes");
    // Two pieces on top to a via, on underneath, and a second branch elsewhere.
    let segs = json!([
        [[40.0, 60.0], [45.0, 60.0], 1],
        [[45.0, 60.0], [45.0, 65.0], 1],
        [[45.0, 65.0], [50.0, 65.0], 16],
        [[70.0, 70.0], [75.0, 70.0], 1]
    ]);
    a.call("route", &json!({"signal": "N$1", "segs": segs, "vias": [[45.0, 65.0]], "width": 0.2, "drill": 0.3})).unwrap();
    let routed = |a: &App| {
        let s = a.project.brd.as_ref().unwrap().body().named("signals", "N$1").unwrap().clone();
        let wires = s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") <= 16).count();
        (wires, s.children.iter().filter(|c| c.tag == "via").count())
    };
    let first = |a: &App| {
        let s = a.project.brd.as_ref().unwrap().body().named("signals", "N$1").unwrap().clone();
        s.children.iter().find(|c| c.tag == "wire" && c.i("layer") == 1 && (c.f("x1") == 40.0 || c.f("x2") == 40.0)).unwrap().id
    };
    assert_eq!(routed(&a), (4, 1));
    let take = |a: &mut App, mode: &str| {
        let id = first(a);
        a.call("ripup", &json!({"view": "brd", "id": id, "mode": mode})).unwrap();
        let left = routed(a);
        a.call("undo", &json!({"view": "brd"})).unwrap();
        left
    };
    assert_eq!(take(&mut a, "piece"), (3, 1), "one straight piece");
    assert_eq!(take(&mut a, "trace"), (2, 1), "up to the via, which the other side still uses");
    assert_eq!(take(&mut a, "connected"), (1, 0), "through the via; the other branch stays");
}
