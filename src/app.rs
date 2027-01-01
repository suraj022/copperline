//! Everything the window can ask for, by name. No window code here, so it can
//! be tested directly.

use crate::models3d;
use crate::board::{self, Kind};
use crate::cam;
use crate::check;
use crate::edit::{self, Project, View};
use crate::geom::*;
use crate::library::{self, Entry};
use crate::model::*;
use crate::scene::{self, Scene};
use crate::{extra, libedit, pour, print, script, tools};
use crate::xml::Node;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct App {
    pub project: Project,
    pub data: PathBuf,
    /// Where the person's own choices go, such as the 3D models they add.
    pub config: PathBuf,
    pub home: PathBuf,
    pub index: Arc<Mutex<(Vec<Entry>, bool)>>,
    libs: HashMap<String, Arc<Node>>,
    /// The last drawn scene, used for picking.
    shown: Option<(View, usize, Scene)>,
    pub clip: tools::Clip,
    lib_clip: (Pt, Vec<Node>),
    /// Grid chosen in the library editor, per kind of drawing.
    lib_grid: HashMap<String, f64>,
}

fn f(a: &Value, k: &str) -> f64 {
    a[k].as_f64().unwrap_or(0.0)
}
fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a[k].as_str().unwrap_or("")
}
fn ids(a: &Value) -> Vec<u64> {
    a["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}
fn pt(v: &Value) -> Pt {
    (v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0))
}
fn points(a: &Value, k: &str) -> Vec<Pt> {
    a[k].as_array().map(|v| v.iter().map(pt).collect()).unwrap_or_default()
}
fn view(a: &Value) -> View {
    match s(a, "view") {
        "brd" => View::Brd,
        "lib" => View::Lib,
        _ => View::Sch,
    }
}

pub const COLOURS: [&str; 44] = [
    "#000000", "#0696d7", "#3ddc97", "#32c8c8", "#c90d0c", "#ffba08", "#c8c832", "#c8c8c8", "#282828", "#0000ff",
    "#00ff00", "#00ffff", "#ff0000", "#ff00ff", "#ffcd07", "#afd134", "#ffe74c", "#91d178", "#ffdda1", "#5fad56",
    "#00bfb2", "#65def1", "#c55ea3", "#f56416", "#eec643", "#5e897c", "#6f45b4", "#516363", "#d6a2ad", "#ef476f",
    "#d4dcff", "#afd134", "#996699", "#cc9999", "#cc6666", "#660033", "#663366", "#996666", "#336699", "#339999",
    "#cc99cc", "#ffcccc", "#ff9999", "#990033",
];

fn layer_list(doc: &Doc) -> Value {
    doc.layers()
        .iter()
        .map(|l| {
            json!({
                "n": l.i("number"),
                "name": l.s("name"),
                "color": COLOURS.get(l.i("color") as usize).copied().unwrap_or("#999999"),
                "fill": l.i("fill"),
                "visible": l.s("visible") != "no",
            })
        })
        .collect()
}

fn stem(p: &Path) -> String {
    p.file_stem().and_then(|s| s.to_str()).unwrap_or("untitled").to_string()
}

impl App {
    pub fn new(data: PathBuf, home: PathBuf) -> App {
        let app = App {
            project: Project::default(),
            config: data.join("config"),
            data,
            home,
            index: Arc::new(Mutex::new((vec![], false))),
            libs: HashMap::new(),
            shown: None,
            clip: Default::default(),
            lib_clip: Default::default(),
            lib_grid: HashMap::new(),
        };
        app.use_prefs();
        app
    }

    /// The board as it is now, to work on apart from the design.
    pub fn board_copy(&mut self) -> Result<Node, String> {
        Ok(self.project.doc(View::Brd)?.body().clone())
    }

    /// The settings page's choices, defaults filled in.
    pub fn prefs(&self) -> Value {
        crate::prefs::merge(&self.settings()["prefs"])
    }

    pub fn pref(&self, key: &str) -> f64 {
        self.prefs()[key].as_f64().unwrap_or(0.0)
    }

    /// Puts the choices the saving code needs where it reads them.
    fn use_prefs(&self) {
        let copies = self.pref("backups") as u8;
        crate::model::BACKUPS.store(copies, std::sync::atomic::Ordering::Relaxed);
    }

    /// The settings and the folders searched, for the settings page.
    fn prefs_view(&self) -> Value {
        let st = self.settings();
        let added: Vec<&str> = st["folders"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let others: Vec<String> = self.library_folders().iter().map(|p| p.to_string_lossy().into()).filter(|p: &String| !added.contains(&p.as_str())).collect();
        let projects = st["projectFolders"].as_array().cloned().unwrap_or_default();
        json!({"prefs": self.prefs(), "libraryFolders": added, "otherFolders": others, "projectFolders": projects})
    }

    /// The list in settings.json that holds one kind of folder.
    fn folder_key(kind: &str) -> &'static str {
        if kind == "projects" { "projectFolders" } else { "folders" }
    }

    /// Downloaded models stay with the program's data; what the person adds
    /// or lines up is kept in their config folder.
    pub fn models(&self) -> models3d::Store {
        models3d::Store { downloads: self.data.join("models3d"), own: self.config.join("models3d") }
    }

    fn settings(&self) -> Value {
        std::fs::read_to_string(self.data.join("settings.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| json!({"recent": [], "folders": []}))
    }

    fn save_settings(&self, v: &Value) {
        let _ = std::fs::create_dir_all(&self.data);
        let _ = std::fs::write(self.data.join("settings.json"), serde_json::to_string_pretty(v).unwrap_or_default());
    }

    fn remember(&self, path: &Path) {
        let mut st = self.settings();
        let p = path.to_string_lossy().to_string();
        let mut list: Vec<Value> = st["recent"].as_array().cloned().unwrap_or_default();
        list.retain(|v| v.as_str() != Some(p.as_str()));
        list.insert(0, json!(p));
        list.truncate(8);
        st["recent"] = json!(list);
        self.save_settings(&st);
    }

    pub fn user_library(&self) -> PathBuf {
        self.data.join("libraries").join("my-parts.lbr")
    }

    pub fn library_folders(&self) -> Vec<PathBuf> {
        let mut out = vec![self.data.join("libraries")];
        if let Some(a) = self.settings()["folders"].as_array() {
            out.extend(a.iter().filter_map(|v| v.as_str()).map(PathBuf::from));
        }
        out.push(self.home.join("Documents/EAGLE/libraries"));
        for i in library::old_installs(&self.home) {
            out.push(i.join("lbr"));
            out.push(i.join("cache/lbr"));
        }
        out.retain(|p| p.is_dir());
        out
    }

    /// Rebuilds the part search in the background.
    pub fn reindex(&mut self) {
        let folders = self.library_folders();
        self.libs.clear();
        let starter = library::starter();
        // A fresh list, so a reading still under way cannot add everything twice.
        let first = library::entries_of(&starter, library::BUILTIN, "starter");
        self.index = Arc::new(Mutex::new((first, false)));
        let index = self.index.clone();
        self.libs.insert(library::BUILTIN.into(), Arc::new(starter));
        std::thread::spawn(move || {
            for file in library::find_libraries(&folders) {
                let found = library::index_file(&file);
                index.lock().unwrap().0.extend(found);
            }
            index.lock().unwrap().1 = true;
        });
    }

    fn library(&mut self, path: &str) -> Result<(Arc<Node>, String), String> {
        let name = if path == library::BUILTIN { "starter".to_string() } else { stem(Path::new(path)) };
        if let Some(l) = self.libs.get(path) {
            return Ok((l.clone(), name));
        }
        let node = if path == library::BUILTIN {
            library::starter()
        } else {
            Doc::load(Path::new(path))?.body().clone()
        };
        let l = Arc::new(node);
        self.libs.insert(path.into(), l.clone());
        Ok((l, name))
    }

    pub fn open(&mut self, path: &str) -> Result<Value, String> {
        let p = PathBuf::from(path);
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let (sch_path, brd_path) = (p.with_extension("sch"), p.with_extension("brd"));
        if ext == "lbr" {
            self.lib_open(&p)?;
            return Ok(json!({"view": "lib", "note": ""}));
        }
        if ext != "sch" && ext != "brd" {
            return Err("Choose a schematic (.sch) or board (.brd) file.".into());
        }
        let first = Doc::load(&p)?;
        let mut note = String::new();
        let partner_path = if ext == "sch" { &brd_path } else { &sch_path };
        let partner = if partner_path.exists() {
            match Doc::load(partner_path) {
                Ok(d) => Some(d),
                Err(e) => {
                    note = e;
                    None
                }
            }
        } else {
            None
        };
        let (sch, brd) = if ext == "sch" { (Some(first), partner) } else { (partner, Some(first)) };
        if sch.as_ref().is_some_and(|d| d.drawing().child("schematic").is_none())
            || brd.as_ref().is_some_and(|d| d.drawing().child("board").is_none())
        {
            return Err("The file's contents don't match its ending.".into());
        }
        self.set_design(sch, brd);
        self.remember(&p);
        Ok(json!({"view": if ext == "sch" { "sch" } else { "brd" }, "note": note}))
    }

    /// Replaces the design being edited; an open library stays open.
    fn set_design(&mut self, sch: Option<Doc>, brd: Option<Doc>) {
        let old = std::mem::take(&mut self.project);
        self.project = Project {
            sch,
            brd,
            lib: old.lib,
            target: old.target,
            lib_undo: old.lib_undo,
            lib_redo: old.lib_redo,
            lib_dirty: old.lib_dirty,
            ..Default::default()
        };
        self.shown = None;
    }

    fn set_library(&mut self, doc: Doc) {
        let first = doc
            .body()
            .list("symbols")
            .first()
            .map(|n| ("symbols".to_string(), n.s("name").to_string()))
            .or_else(|| doc.body().list("packages").first().map(|n| ("packages".to_string(), n.s("name").to_string())))
            .unwrap_or_default();
        self.project.lib = Some(doc);
        self.project.target = first;
        self.project.lib_undo.clear();
        self.project.lib_redo.clear();
        self.project.lib_dirty = false;
        self.shown = None;
    }

    pub fn lib_open(&mut self, path: &Path) -> Result<(), String> {
        let doc = Doc::load(path)?;
        if doc.drawing().child("library").is_none() {
            return Err("That file is not a library.".into());
        }
        self.set_library(doc);
        self.remember(path);
        Ok(())
    }

    pub fn lib_save(&mut self, path: Option<&str>) -> Result<Value, String> {
        let doc = self.project.lib.as_mut().ok_or("No library is open")?;
        if let Some(p) = path {
            doc.path = Some(PathBuf::from(p).with_extension("lbr"));
        }
        let Some(file) = doc.path.clone() else { return Ok(json!({"need_path": true})) };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        doc.save()?;
        self.project.lib_dirty = false;
        // Make the parts findable from now on.
        if let Some(dir) = file.parent() {
            if !self.library_folders().iter().any(|f| f == dir) {
                let mut st = self.settings();
                let mut list: Vec<Value> = st["folders"].as_array().cloned().unwrap_or_default();
                list.push(json!(dir.to_string_lossy()));
                st["folders"] = json!(list);
                self.save_settings(&st);
            }
        }
        self.remember(&file);
        self.reindex();
        Ok(json!({"saved": [file.to_string_lossy()]}))
    }

    pub fn save(&mut self, path: Option<&str>) -> Result<Value, String> {
        if let Some(path) = path {
            let p = PathBuf::from(path);
            if let Some(d) = &mut self.project.sch {
                d.path = Some(p.with_extension("sch"));
            }
            if let Some(d) = &mut self.project.brd {
                d.path = Some(p.with_extension("brd"));
            }
        }
        let docs: Vec<&Doc> = [&self.project.sch, &self.project.brd].into_iter().flatten().collect();
        if docs.is_empty() {
            return Err("Nothing to save".into());
        }
        if docs.iter().any(|d| d.path.is_none()) {
            return Ok(json!({"need_path": true}));
        }
        for d in &docs {
            d.save()?;
        }
        let first = docs[0].path.clone().unwrap();
        self.remember(&first);
        self.project.dirty = false;
        Ok(json!({"saved": docs.iter().filter_map(|d| d.path.as_ref()).map(|p| p.to_string_lossy()).collect::<Vec<_>>()}))
    }

    pub fn name(&self) -> String {
        self.project
            .sch
            .as_ref()
            .or(self.project.brd.as_ref())
            .and_then(|d| d.path.as_deref())
            .map(stem)
            .unwrap_or_else(|| "untitled".into())
    }

    fn state(&self) -> Value {
        let p = &self.project;
        json!({
            "sch": p.sch.is_some(),
            "brd": p.brd.is_some(),
            "name": self.name(),
            "dirty": p.dirty,
            "undo": !p.undo.is_empty(),
            "redo": !p.redo.is_empty(),
            // How far the schematic and board disagree; nothing with only one open.
            "differences": p.sch.as_ref().zip(p.brd.as_ref()).map(|(s, b)| crate::fb::check(s.body(), b.body()).len()),
            "lib": p.lib.as_ref().map(|d| json!({
                "name": d.path.as_deref().map(stem).unwrap_or_else(|| "new library".into()),
                "dirty": p.lib_dirty,
                "undo": !p.lib_undo.is_empty(),
                "redo": !p.lib_redo.is_empty(),
                "target": [p.target.0, p.target.1],
                "contents": libedit::overview(d.body()),
            })),
            "sheets": p.sch.as_ref().map(|d| d.body().list("sheets").len()).unwrap_or(0),
            "sheet_names": p.sch.as_ref().map(|d| d.body().list("sheets").iter().map(|s| s.child("description").map(|d| d.text.clone()).unwrap_or_default()).collect::<Vec<_>>()),
        })
    }

    /// `corners` shows the board with that SMD pad roundness without changing it.
    fn scene(&mut self, v: View, sheet: usize, corners: Option<f64>) -> Result<Value, String> {
        let name = self.name();
        // Bring calculated polygons up to date before the document is borrowed.
        let pours = match (v, &self.project.brd) {
            (View::Brd, Some(brd)) => pour::shown(brd.body(), &mut self.project.filled),
            _ => vec![],
        };
        let mut doc = self.project.doc(v)?;
        let trial;
        if let (View::Brd, Some(percent)) = (v, corners) {
            let mut copy = doc.clone();
            tools::put_corners(copy.body_mut(), Some(percent));
            trial = copy;
            doc = &trial;
        }
        // Polygons that were calculated and came out with no copper at all.
        let mut gone = vec![];
        let mut copper = vec![];
        let sc = match v {
            View::Sch => scene::schematic(doc, sheet, &name),
            View::Brd => {
                gone = pours.iter().filter(|p| p.empty).map(|p| json!({"signal": p.signal, "layer": p.layer})).collect();
                copper = board::copper_layers(doc.body());
                scene::board_scene(doc, &pours)
            }
            View::Lib => scene::library_scene(doc.body(), &self.project.target.0, &self.project.target.1),
        };
        let grid = doc.drawing().child("grid");
        let grid_mm = grid
            .and_then(|g| {
                let unit = g.get("unitdist").unwrap_or("mm");
                crate::model::length(&format!("{}{}", g.get("distance")?, if unit == "mic" { "mic" } else { unit }))
            })
            .filter(|g| *g > 0.001)
            .unwrap_or(if v == View::Sch { SCH_GRID } else { BRD_GRID });
        let grid_mm = if v == View::Lib {
            let kind = &self.project.target.0;
            self.lib_grid.get(kind).copied().unwrap_or(if kind == "packages" { 0.635 } else { 2.54 })
        } else {
            grid_mm
        };
        let airwires = if v == View::Brd {
            doc.body().list("signals").iter().flat_map(|s| &s.children).filter(|c| c.tag == "wire" && c.i("layer") == 19).count()
        } else {
            0
        };
        let names = if v == View::Brd { scene::names(doc.body()) } else { Value::Null };
        let out = json!({"prims": sc.prims, "layers": layer_list(doc), "grid": grid_mm, "airwires": airwires, "pins": sc.pins, "anchors": sc.anchors, "gone": gone, "copper": copper, "names": names});
        self.shown = Some((v, sheet, sc));
        Ok(out)
    }

    /// Objects under a point, the most specific first.
    fn pick(&self, x: f64, y: f64, tol: f64, hidden: &[u64]) -> Vec<u64> {
        let Some((_, _, sc)) = &self.shown else { return vec![] };
        let p = (x, y);
        let mut found: HashMap<u64, f64> = HashMap::new();
        // Which copper layer each one is on, to take the uppermost of a stack.
        let mut copper: HashMap<u64, u16> = HashMap::new();
        for pr in &sc.prims {
            if pr.o == 0 || hidden.contains(&(pr.l as u64)) || pr.k == "g" {
                continue;
            }
            let pts: Vec<Pt> = pr.p.chunks_exact(2).map(|c| (c[0], c[1])).collect();
            let d = match pr.k {
                "p" => Shape { pts, r: pr.w / 2.0 }.point_dist(p),
                "h" => (dist(p, pts[0]) - pr.w / 2.0).max(0.0),
                _ => pts.windows(2).map(|s| seg_point(s[0], s[1], p)).fold(f64::MAX, f64::min) - pr.w / 2.0,
            }
            .max(0.0);
            if d <= tol {
                // Lines and small things win over filled areas.
                let score = d + if pr.k == "p" { tol * 0.4 } else { 0.0 } + if pr.l == 19 { tol * 0.6 } else { 0.0 };
                let e = found.entry(pr.o).or_insert(f64::MAX);
                *e = e.min(score);
                if (1..=16).contains(&pr.l) {
                    copper.insert(pr.o, pr.l);
                }
            }
        }
        // Otherwise anywhere inside a part's outline, smallest first.
        for b in &sc.boxes {
            if x >= b.1 && x <= b.3 && y >= b.2 && y <= b.4 {
                let area = (b.3 - b.1) * (b.4 - b.2);
                found.entry(b.0).or_insert(tol + 1.0 + area * 1e-3);
            }
        }
        let mut v: Vec<(u64, f64)> = found.into_iter().collect();
        let level = |id: &u64| copper.get(id).copied().unwrap_or(u16::MAX);
        v.sort_by(|a, b| a.1.total_cmp(&b.1).then(level(&a.0).cmp(&level(&b.0))).then(a.0.cmp(&b.0)));
        v.into_iter().map(|x| x.0).collect()
    }

    /// Objects lying completely inside a rectangle.
    /// Applies the selection filter: only the kinds of object asked for.
    fn only(&self, a: &Value, v: View, mut found: Vec<u64>) -> Vec<u64> {
        let kinds: Vec<&str> = a["only"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if let (false, Ok(doc)) = (kinds.is_empty(), self.project.doc(v)) {
            found.retain(|id| doc.body().find(*id).is_some_and(|n| kinds.contains(&n.tag.as_str())));
        }
        found
    }

    fn pick_box(&self, a: Pt, b: Pt, hidden: &[u64]) -> Vec<u64> {
        let Some((_, _, sc)) = &self.shown else { return vec![] };
        let (lo, hi) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
        let mut all: HashMap<u64, bool> = HashMap::new();
        for pr in sc.prims.iter().filter(|p| p.o != 0 && p.k != "g" && p.l != 19 && !hidden.contains(&(p.l as u64))) {
            let inside = pr.p.chunks_exact(2).all(|c| c[0] >= lo.0 && c[0] <= hi.0 && c[1] >= lo.1 && c[1] <= hi.1);
            let e = all.entry(pr.o).or_insert(true);
            *e &= inside;
        }
        let mut v: Vec<u64> = all.into_iter().filter(|x| x.1).map(|x| x.0).collect();
        v.sort_unstable();
        v
    }

    /// What one object is and which of its settings can be changed.
    fn info(&self, v: View, sheet: usize, id: u64) -> Result<Value, String> {
        let body = self.project.doc(v)?.body();
        let n = body.find(id).ok_or("That object is gone")?;
        let mut extra = json!({});
        let mut fields: Vec<Value> = vec![];
        let mut add = |k: &str, label: &str, value: String, kind: &str| {
            fields.push(json!({"key": k, "label": label, "value": value, "kind": kind}))
        };
        let mut title = n.tag.clone();
        match n.tag.as_str() {
            "instance" => {
                let part = body.named("parts", n.s("part")).ok_or("Missing part")?;
                let info = PartInfo::of(body, part).ok_or("Missing library entry")?;
                title = format!("Part {}", n.s("part"));
                add("name", "Name", n.s("part").into(), "text");
                add("value", "Value", info.value(), "text");
                let variants: Vec<String> =
                    info.deviceset.list("devices").iter().map(|d| d.s("name").to_string()).collect();
                if variants.len() > 1 {
                    fields.push(json!({"key": "device", "label": "Package choice", "value": part.s("device"), "kind": "choice", "choices": variants}));
                }
                let technologies: Vec<String> = info
                    .device
                    .map(|d| d.list("technologies").iter().map(|t| t.s("name").to_string()).collect())
                    .unwrap_or_default();
                if technologies.len() > 1 {
                    fields.push(json!({"key": "technology", "label": "Technology", "value": part.s("technology"), "kind": "choice", "choices": technologies}));
                }
                if let Some(current) = body.list("variantdefs").iter().find(|v| v.s("current") == "yes") {
                    let left_out = part.children.iter().any(|c| c.tag == "variant" && c.s("name") == current.s("name") && c.s("populate") == "no");
                    let label = format!("Fitted in {}", current.s("name"));
                    fields.push(json!({"key": "fitted", "label": label, "value": if left_out { "no" } else { "yes" }, "kind": "choice", "choices": ["yes", "no"]}));
                }
                let mut add = |k: &str, label: &str, value: String, kind: &str| {
                    fields.push(json!({"key": k, "label": label, "value": value, "kind": kind}))
                };
                add("", "Device", info.deviceset.s("name").into(), "fixed");
                add("", "Footprint", info.package_name().into(), "fixed");
                add("", "Library", part.s("library").into(), "fixed");
                add("x", "X (mm)", crate::xml::num(n.f("x")), "number");
                add("y", "Y (mm)", crate::xml::num(n.f("y")), "number");
                add("rot", "Rotation", n.get("rot").unwrap_or("R0").into(), "text");
                extra = json!({
                    "part": n.s("part"),
                    "attributes": tools::attributes(body, n),
                    "gates": tools::free_gates(body, n.s("part")),
                    "smashed": n.s("smashed") == "yes",
                });
            }
            "element" => {
                title = format!("Part {}", n.s("name"));
                add("name", "Name", n.s("name").into(), "text");
                add("value", "Value", n.s("value").into(), "text");
                add("", "Footprint", n.s("package").into(), "fixed");
                add("", "Side", if Rot::parse(n.s("rot")).mirror { "Bottom" } else { "Top" }.into(), "fixed");
                add("x", "X (mm)", crate::xml::num(n.f("x")), "number");
                add("y", "Y (mm)", crate::xml::num(n.f("y")), "number");
                add("rot", "Rotation", n.get("rot").unwrap_or("R0").into(), "text");
                let locked = if n.s("locked") == "yes" { "yes" } else { "no" };
                fields.push(json!({"key": "locked", "label": "Locked", "value": locked, "kind": "choice", "choices": ["no", "yes"]}));
                extra = json!({"part": n.s("name"), "attributes": tools::attributes(body, n), "smashed": n.s("smashed") == "yes"});
            }
            tag => {
                // Is it part of a net or signal?
                let owner = match v {
                    View::Brd => body.list("signals").iter().find(|s| s.children.iter().any(|c| c.id == id)),
                    View::Sch => body.list("sheets").get(sheet).and_then(|sh| {
                        sh.list("nets").iter().find(|x| x.children.iter().any(|seg| seg.children.iter().any(|c| c.id == id)))
                    }),
                    View::Lib => None,
                };
                if let Some(o) = owner {
                    let locked = v == View::Brd && edit::name_from_schematic(self.project.sch.as_ref().map(|d| d.body()), o);
                    if locked {
                        extra["namelocked"] = json!(o.s("name"));
                    }
                    add("netname", if v == View::Brd { "Signal" } else { "Net" }, o.s("name").into(), if locked { "fixed" } else { "text" });
                    title = format!("{tag} of {}", o.s("name"));
                    let classes = tools::classes(&self.project);
                    if classes.len() > 1 && tag == "wire" {
                        let numbers: Vec<String> = classes.iter().map(|c| c["number"].to_string()).collect();
                        let labels: Vec<Value> = classes.iter().map(|c| c["name"].clone()).collect();
                        let current = o.get("class").unwrap_or("0");
                        fields.push(json!({"key": "class", "label": "Net class", "value": current, "kind": "choice", "choices": numbers, "labels": labels}));
                    }
                    if v == View::Brd {
                        // Adding zero keeps "-0.000" off the panel.
                        let total = format!("{:.3}", tools::signal_length(o) + 0.0);
                        fields.push(json!({"key": "", "label": "Routed length (mm)", "value": total, "kind": "fixed"}));
                    }
                }
                let num = |k: &str| crate::xml::num(n.f(k));
                let mut add = |k: &str, label: &str, value: String, kind: &str| {
                    fields.push(json!({"key": k, "label": label, "value": value, "kind": kind}))
                };
                match tag {
                    "wire" => {
                        add("width", "Width (mm)", num("width"), "number");
                        add("layer", "Layer", n.i("layer").to_string(), "layer");
                        add("curve", "Curve (degrees)", num("curve"), "number");
                        let (a, b) = ends(n);
                        add("", "Length (mm)", format!("{:.3}", dist(a, b)), "fixed");
                    }
                    "via" => {
                        add("drill", "Drill (mm)", num("drill"), "number");
                        add("diameter", "Outer diameter (0 = auto)", num("diameter"), "number");
                        add("extent", "Joins layers (1-16 = right through)", n.get("extent").unwrap_or("1-16").into(), "text");
                    }
                    "text" => {
                        add("text", "Text", n.text.clone(), "text");
                        add("size", "Size (mm)", num("size"), "number");
                        add("ratio", "Line thickness (%)", crate::xml::num(n.fd("ratio", 8.0)), "number");
                        add("rot", "Rotation", n.get("rot").unwrap_or("R0").into(), "text");
                        add("layer", "Layer", n.i("layer").to_string(), "layer");
                    }
                    "label" | "attribute" => add("size", "Size (mm)", num("size"), "number"),
                    "circle" => {
                        add("radius", "Radius (mm)", num("radius"), "number");
                        add("width", "Line width (mm)", num("width"), "number");
                        add("layer", "Layer", n.i("layer").to_string(), "layer");
                    }
                    "rectangle" | "dimension" => add("layer", "Layer", n.i("layer").to_string(), "layer"),
                    "polygon" => {
                        // Say which side it is on: areas are often stacked.
                        let side = match n.i("layer") {
                            1 => Some("top copper".to_string()),
                            16 => Some("bottom copper".to_string()),
                            l @ 2..=15 => Some(format!("inner copper (layer {l})")),
                            _ => None,
                        };
                        if let Some(side) = side {
                            title = format!("{side} {title}");
                        }
                        add("width", "Line width (mm)", num("width"), "number");
                        add("isolate", "Extra clearance (mm)", num("isolate"), "number");
                        add("rank", "Priority (1 first)", crate::xml::num(n.fd("rank", 1.0)), "number");
                        add("layer", "Layer", n.i("layer").to_string(), "layer");
                        let choice = |k: &str, label: &str, d: &str, list: &[&str]| {
                            json!({"key": k, "label": label, "value": n.get(k).unwrap_or(d), "kind": "choice", "choices": list})
                        };
                        fields.push(choice("pour", "Fill", "solid", &["solid", "hatch", "cutout"]));
                        fields.push(choice("thermals", "Thermal pads", "yes", &["yes", "no"]));
                        fields.push(choice("orphans", "Keep islands", "no", &["no", "yes"]));
                        if n.get("pour") == Some("hatch") {
                            fields.push(json!({"key": "spacing", "label": "Hatch spacing (mm)", "value": crate::xml::num(n.fd("spacing", 1.27)), "kind": "number"}));
                        }
                        if let Some(signal) = body.parent_of(n.id).filter(|p| p.tag == "signal") {
                            let mut names: Vec<&str> = body.list("signals").iter().map(|s| s.s("name")).collect();
                            names.sort_by_key(|x| crate::tools::natural(x));
                            fields.insert(0, json!({"key": "polysignal", "label": "Signal", "value": signal.s("name"), "kind": "choice", "choices": names}));
                            // The signal is chosen above, not typed as a new name for the net.
                            fields.retain(|f| f["key"] != "netname" && f["label"] != "Routed length (mm)");
                        }
                        extra = json!({"vertices": n.children.iter().filter(|c| c.tag == "vertex").map(|c| [c.f("x"), c.f("y")]).collect::<Vec<_>>()});
                    }
                    "hole" => add("drill", "Drill (mm)", num("drill"), "number"),
                    "pin" | "pad" | "smd" => {
                        title = format!("{tag} {}", n.s("name"));
                        add("name", "Name", n.s("name").into(), "text");
                        add("x", "X (mm)", num("x"), "number");
                        add("y", "Y (mm)", num("y"), "number");
                        add("rot", "Rotation", n.get("rot").unwrap_or("R0").into(), "text");
                        if tag == "pad" {
                            add("drill", "Drill (mm)", num("drill"), "number");
                            add("diameter", "Outer diameter (0 = auto)", num("diameter"), "number");
                        }
                        if tag == "smd" {
                            add("dx", "Width (mm)", num("dx"), "number");
                            add("dy", "Height (mm)", num("dy"), "number");
                            add("roundness", "Roundness (%)", num("roundness"), "number");
                            add("layer", "Layer", n.i("layer").to_string(), "layer");
                        }
                        let choice = |k: &str, label: &str, d: &str, list: &[&str]| {
                            json!({"key": k, "label": label, "value": n.get(k).unwrap_or(d), "kind": "choice", "choices": list})
                        };
                        if tag == "pad" {
                            fields.push(choice("shape", "Shape", "round", &["round", "square", "octagon", "long", "offset"]));
                        }
                        if tag == "pin" {
                            fields.push(choice("length", "Length", "long", &["point", "short", "middle", "long"]));
                            fields.push(choice("direction", "Type", "io", &["nc", "in", "out", "io", "oc", "pwr", "pas", "hiz", "sup"]));
                            fields.push(choice("function", "Marking", "none", &["none", "dot", "clk", "dotclk"]));
                            fields.push(choice("visible", "Show names", "both", &["both", "pin", "pad", "off"]));
                            fields.push(json!({"key": "swaplevel", "label": "Swap group (0 = none)", "value": num("swaplevel"), "kind": "number"}));
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut title_chars = title.chars();
        let title = title_chars.next().map(|c| c.to_uppercase().collect::<String>() + title_chars.as_str()).unwrap_or_default();
        let mut out = json!({"id": id, "tag": n.tag, "title": title, "fields": fields});
        if let (Some(o), Some(e)) = (out.as_object_mut(), extra.as_object()) {
            o.extend(e.clone());
        }
        Ok(out)
    }

    /// Which signal a board point belongs to, for starting and ending routes.
    fn signal_at(&self, x: f64, y: f64, tol: f64, layer: u16) -> Result<Value, String> {
        let body = self.project.doc(View::Brd)?.body();
        let rules = Rules::of(Some(body));
        let p = (x, y);
        let copper = board::copper(body, &rules);
        let mut best: Option<(f64, Value)> = None;
        let mut offer = |d: f64, v: Value| {
            if d <= tol && best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, v));
            }
        };
        for c in &copper {
            let Some(sig) = &c.signal else { continue };
            let d = c.shape.point_dist(p);
            if d > tol {
                continue;
            }
            let anchor = match c.kind {
                Kind::Pad | Kind::Smd | Kind::Via => c.anchors[0],
                _ => {
                    // Snap to a wire end when close to one, else stay on the wire.
                    let near = c.anchors.iter().copied().find(|a| dist(*a, p) <= tol.max(c.shape.r));
                    near.unwrap_or_else(|| {
                        let (a, b) = (c.anchors[0], c.anchors[1]);
                        let v = sub(b, a);
                        let t = (((p.0 - a.0) * v.0 + (p.1 - a.1) * v.1) / (v.0 * v.0 + v.1 * v.1).max(1e-12)).clamp(0.0, 1.0);
                        (a.0 + v.0 * t, a.1 + v.1 * t)
                    })
                }
            };
            let on = if c.layers & board::layer_bit(layer) != 0 { layer } else { c.layers.trailing_zeros() as u16 + 1 };
            // Prefer copper on the current layer.
            let score = d + if on == layer { 0.0 } else { tol * 0.5 };
            offer(score.min(tol), json!({"signal": sig, "at": [anchor.0, anchor.1], "layer": on, "pad": matches!(c.kind, Kind::Pad | Kind::Smd)}));
        }
        if best.is_none() {
            // An airwire: start from whichever end is nearer.
            for s in body.list("signals") {
                for w in s.children.iter().filter(|c| c.tag == "wire" && c.i("layer") == 19) {
                    let (a, b) = ends(w);
                    if seg_point(a, b, p) <= tol {
                        let e = if dist(a, p) < dist(b, p) { a } else { b };
                        let on = copper
                            .iter()
                            .find(|c| c.anchors.iter().any(|q| same(*q, e)))
                            .map(|c| if c.layers & board::layer_bit(layer) != 0 { layer } else { c.layers.trailing_zeros() as u16 + 1 })
                            .unwrap_or(layer);
                        return Ok(json!({"signal": s.s("name"), "at": [e.0, e.1], "layer": on, "pad": false}));
                    }
                }
            }
        }
        let mut hit = best.map(|b| b.1).unwrap_or(Value::Null);
        // The track and drill the signal's net class asks for, if it asks.
        if let Some(signal) = hit["signal"].as_str().and_then(|name| body.named("signals", name)) {
            let number = signal.get("class").unwrap_or("0");
            hit["class"] = json!(number);
            if let Some(class) = body.list("classes").iter().find(|c| c.s("number") == number) {
                let (width, drill) = (class.f("width"), class.f("drill"));
                hit["width"] = json!(width);
                hit["drill"] = json!(drill);
            }
        }
        Ok(hit)
    }

    pub fn call(&mut self, cmd: &str, a: &Value) -> Result<Value, String> {
        let v = view(a);
        let sheet = a["sheet"].as_u64().unwrap_or(0) as usize;
        let hidden: Vec<u64> = a["hidden"].as_array().map(|x| x.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        let done = || Ok(Value::Null);
        match cmd {
            "state" => Ok(self.state()),
            "home" => {
                let st = self.settings();
                let recent: Vec<Value> = st["recent"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .filter(|p| Path::new(p).exists())
                            .map(|p| json!({"path": p, "name": stem(Path::new(p))}))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut found = vec![];
                let mut roots = vec![self.home.join("Documents/EAGLE/projects")];
                if let Some(a) = st["projectFolders"].as_array() {
                    roots.extend(a.iter().filter_map(Value::as_str).map(PathBuf::from));
                }
                roots.extend(library::old_installs(&self.home).into_iter().map(|i| i.join("examples/projects")));
                for r in roots {
                    collect_projects(&r, 3, &mut found);
                }
                found.sort();
                found.dedup();
                let found: Vec<Value> =
                    found.iter().take(60).map(|p| json!({"path": p.to_string_lossy(), "name": stem(p)})).collect();
                let folders: Vec<String> = self.library_folders().iter().map(|p| p.to_string_lossy().into()).collect();
                Ok(json!({"recent": recent, "found": found, "folders": folders}))
            }
            "new" => {
                let (mut sch, mut brd) = (new_schematic(), new_board(self.pref("boardWidth"), self.pref("boardHeight")));
                // Untouched defaults are written the way the original writes them.
                if self.pref("schGrid") != SCH_GRID {
                    crate::model::set_grid(&mut sch, self.pref("schGrid"));
                }
                if self.pref("brdGrid") != BRD_GRID {
                    crate::model::set_grid(&mut brd, self.pref("brdGrid"));
                }
                self.set_design(Some(sch), Some(brd));
                done()
            }
            "prefs" => Ok(self.prefs_view()),
            "set_prefs" => {
                let mut st = self.settings();
                let mut kept = st["prefs"].as_object().cloned().unwrap_or_default();
                for k in a["reset"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    kept.remove(k);
                }
                let mut wanted = self.prefs();
                for (k, v) in a["prefs"].as_object().into_iter().flatten() {
                    wanted[k.as_str()] = v.clone();
                    let checked = crate::prefs::merge(&wanted);
                    // Only what was asked for is written, so later defaults still arrive.
                    if let Some(c) = checked.get(k) {
                        kept.insert(k.clone(), c.clone());
                    }
                }
                st["prefs"] = Value::Object(kept);
                self.save_settings(&st);
                self.use_prefs();
                Ok(self.prefs_view())
            }
            "autosave" => {
                let mut written = vec![];
                let p = &self.project;
                let design = [&p.sch, &p.brd].into_iter().flatten().filter(|_| p.dirty);
                let library = p.lib.iter().filter(|_| p.lib_dirty);
                for d in design.chain(library) {
                    written.extend(d.save_aside()?.map(|f| f.to_string_lossy().into_owned()));
                }
                Ok(json!(written))
            }
            "open" => self.open(s(a, "path")),
            "save" => self.save(a["path"].as_str()),
            "scene" => self.scene(v, sheet, a["corners"].as_f64()),
            "pad_corners" => Ok(tools::corners(self.project.doc(View::Brd)?.body())),
            "set_pad_corners" => {
                tools::set_corners(&mut self.project, a["percent"].as_f64())?;
                done()
            }
            "pick" => Ok(json!(self.only(a, v, self.pick(f(a, "x"), f(a, "y"), f(a, "tol"), &hidden)))),
            "pick_box" => Ok(json!(self.only(a, v, self.pick_box(pt(&a["a"]), pt(&a["b"]), &hidden)))),
            "info" => self.info(v, sheet, a["id"].as_u64().unwrap_or(0)),
            "signal_at" => self.signal_at(f(a, "x"), f(a, "y"), f(a, "tol"), a["layer"].as_u64().unwrap_or(1) as u16),
            "drag" => {
                let d = crate::drag::Drag {
                    ids: ids(a),
                    at: pt(&a["at"]),
                    from: pt(&a["from"]),
                    to: pt(&a["to"]),
                    tol: f(a, "tol"),
                    mode: crate::drag::Mode::parse(s(a, "mode")),
                    arc: a["arc"].as_bool().unwrap_or(false),
                    whole: a["whole"].as_bool().unwrap_or(false),
                };
                if a["preview"].as_bool().unwrap_or(false) {
                    return crate::drag::preview(&mut self.project, v, sheet, &d);
                }
                crate::drag::commit(&mut self.project, v, sheet, &d)?;
                done()
            }
            "corner_add" => {
                crate::drag::add_corner(&mut self.project, v, sheet, a["id"].as_u64().unwrap_or(0), pt(&a["at"]), pt(&a["to"]))?;
                done()
            }
            "corner_delete" => Ok(json!(crate::drag::delete_corner(&mut self.project, v, sheet, a["id"].as_u64().unwrap_or(0), pt(&a["at"]), f(a, "tol"))?)),
            "route_path" => {
                let body = self.project.doc(View::Brd)?.body();
                let layer = a["layer"].as_u64().unwrap_or(1) as u16;
                let style = a["style"].as_u64().unwrap_or(1) as u8;
                let walk = a["walk"].as_bool().unwrap_or(true);
                let step = crate::drag::route_path(body, s(a, "signal"), pt(&a["from"]), pt(&a["to"]), layer, f(a, "width"), style, walk);
                // How large a via of this drill comes out under the board's rules.
                let via = Rules::of(Some(body)).via_diameter(&crate::xml::Node::new("via").withf("drill", f(a, "drill")));
                Ok(json!({"pts": step.pts.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>(), "clear": step.clear, "via": via}))
            }
            "route_check" => {
                // The live rule check of a route that is not on the board yet.
                let body = self.project.doc(View::Brd)?.body();
                let rules = Rules::of(Some(body));
                let signal = s(a, "signal");
                let (width, drill) = (f(a, "width"), f(a, "drill"));
                let mut new = vec![];
                let mut wires = vec![];
                let empty = vec![];
                for seg in a["segs"].as_array().unwrap_or(&empty) {
                    let (from, to, layer) = (pt(&seg[0]), pt(&seg[1]), seg[2].as_u64().unwrap_or(1) as u16);
                    wires.push((from, to, width));
                    new.push(board::Copper::new(board::Kind::Wire, Shape::capsule(from, to, width), board::layer_bit(layer), signal, format!("trace of {signal}")));
                }
                let mut vias = vec![];
                for at in a["vias"].as_array().unwrap_or(&empty) {
                    let at = pt(at);
                    let via = crate::xml::Node::new("via").withf("x", at.0).withf("y", at.1).withf("drill", drill);
                    vias.push((at, drill));
                    new.push(board::Copper::new(board::Kind::Via, board::via_shape(&via, &rules), board::ALL_COPPER, signal, format!("via of {signal}")));
                }
                let copper = board::copper(body, &rules);
                let standing = check::standing_signals(&copper);
                Ok(json!(check::check_new(body, &copper, &standing, signal, &new, &wires, &vias)))
            }
            "route_anchors" => {
                // What the pointer can snap to while routing: pads and vias
                // with their size, and the ends of traces.
                let body = self.project.doc(View::Brd)?.body();
                let rules = Rules::of(Some(body));
                let mut out = vec![];
                for c in board::copper(body, &rules) {
                    let Some(signal) = &c.signal else { continue };
                    let b = c.shape.bbox();
                    match c.kind {
                        Kind::Pad | Kind::Smd | Kind::Via => {
                            let at = c.anchors[0];
                            out.push(json!([at.0, at.1, (b.2 - b.0) / 2.0, (b.3 - b.1) / 2.0, c.layers, signal]));
                        }
                        Kind::Wire => out.extend(c.anchors.iter().map(|at| json!([at.0, at.1, 0.0, 0.0, c.layers, signal]))),
                        _ => {}
                    }
                }
                Ok(json!(out))
            }
            "route_air" => {
                let brd = self.project.brd.as_ref().ok_or("There is no board")?.body();
                let pours = pour::current(brd, &self.project.filled);
                let layer = a["layer"].as_u64().unwrap_or(1) as u16;
                let r = crate::rats::reach(brd, s(a, "signal"), &pours, pt(&a["start"]), layer);
                let groups: Vec<Vec<[f64; 2]>> = r.groups.iter().map(|g| g.iter().map(|p| [p.0, p.1]).collect()).collect();
                Ok(json!({"groups": groups, "from": r.from, "airwires": r.airwires}))
            }
            "airwires" => {
                // Only the airwires: copper areas stay as they were last poured.
                let filled = &self.project.filled;
                let brd = self.project.brd.as_mut().ok_or("There is no board")?.body_mut();
                let pours = pour::current(brd, filled);
                Ok(json!(crate::rats::ratsnest_using(brd, &pours)))
            }
            "route_target" => {
                let body = self.project.doc(View::Brd)?.body();
                let to = crate::drag::route_target(body, s(a, "signal"), pt(&a["start"]), pt(&a["last"]));
                Ok(json!(to.map(|p| [p.0, p.1])))
            }
            "move" | "rotate" | "mirror" => {
                edit::apply(&mut self.project, v, sheet, &ids(a), cmd, f(a, "dx"), f(a, "dy"))?;
                done()
            }
            "delete" => {
                edit::delete(&mut self.project, v, sheet, &ids(a))?;
                done()
            }
            "duplicate" => Ok(json!(edit::duplicate(&mut self.project, v, sheet, &ids(a), f(a, "dx"), f(a, "dy"))?)),
            "set" => {
                edit::set_property(&mut self.project, v, sheet, a["id"].as_u64().unwrap_or(0), s(a, "key"), s(a, "value"))?;
                done()
            }
            "lib_new" => {
                self.set_library(new_library());
                done()
            }
            "lib_mine" => {
                let path = self.user_library();
                if path.exists() {
                    self.lib_open(&path)?;
                } else {
                    let mut d = new_library();
                    d.path = Some(path);
                    self.set_library(d);
                }
                done()
            }
            "lib_save" => self.lib_save(a["path"].as_str()),
            "lib_canvas" => {
                self.project.target = (s(a, "container").to_string(), s(a, "name").to_string());
                self.shown = None;
                done()
            }
            "lib_add" => {
                let kind = s(a, "kind");
                let name = libedit::add(&mut self.project, kind, s(a, "name"))?;
                if kind != "devicesets" {
                    self.project.target = (kind.to_string(), name.clone());
                }
                Ok(json!(name))
            }
            "lib_remove" => {
                libedit::remove(&mut self.project, s(a, "kind"), s(a, "name"))?;
                done()
            }
            "lib_rename" => Ok(json!(libedit::rename(&mut self.project, s(a, "kind"), s(a, "from"), s(a, "to"))?)),
            "device_get" => libedit::device_get(self.project.doc(View::Lib)?.body(), s(a, "name")),
            "device_set" => {
                libedit::device_set(&mut self.project, s(a, "name"), &a["spec"])?;
                done()
            }
            "lib_copy" => {
                let (lib, _) = self.library(s(a, "lib"))?;
                libedit::copy_from(&mut self.project, &lib, s(a, "deviceset"))?;
                done()
            }
            "copy" | "cut" => {
                let at = (f(a, "x"), f(a, "y"));
                if v == View::Lib {
                    let nodes = libedit::copy(&mut self.project, &ids(a))?;
                    self.lib_clip = (at, nodes);
                } else {
                    self.clip = tools::copy(&self.project, v, sheet, &ids(a), at)?;
                }
                if cmd == "cut" {
                    edit::delete(&mut self.project, v, sheet, &ids(a))?;
                }
                done()
            }
            "paste" => {
                let at = (f(a, "x"), f(a, "y"));
                Ok(json!(if v == View::Lib {
                    let (from, nodes) = self.lib_clip.clone();
                    libedit::paste(&mut self.project, &nodes, at.0 - from.0, at.1 - from.1)?
                } else {
                    tools::paste(&mut self.project, v, sheet, &self.clip.clone(), at)?
                }))
            }
            "smash" => {
                tools::smash(&mut self.project, v, sheet, &ids(a))?;
                done()
            }
            "split" => {
                tools::split(&mut self.project, v, sheet, a["id"].as_u64().unwrap_or(0), (f(a, "x"), f(a, "y")))?;
                done()
            }
            "miter" => {
                let size = f(a, "size").max(0.05);
                tools::miter(&mut self.project, v, sheet, (f(a, "x"), f(a, "y")), size, a["round"].as_bool().unwrap_or(false))?;
                done()
            }
            "align" => {
                tools::align(&mut self.project, v, sheet, &ids(a), s(a, "how"))?;
                done()
            }
            "change" => {
                let drill = a["drill"].as_f64().unwrap_or_else(|| self.pref("viaDrill"));
                Ok(json!(tools::change_many(&mut self.project, v, sheet, &ids(a), s(a, "key"), s(a, "value"), drill)?))
            }
            "relayer" => {
                let drill = a["drill"].as_f64().filter(|d| *d > 0.0).unwrap_or_else(|| self.pref("viaDrill"));
                let to = a["to"].as_u64().unwrap_or(0) as u16;
                let id = a["id"].as_u64().unwrap_or(0);
                Ok(json!(tools::relayer(&mut self.project, id, to, a["whole"].as_bool().unwrap_or(true), drill)?))
            }
            "attribute" => {
                tools::set_attribute(&mut self.project, v, a["id"].as_u64().unwrap_or(0), s(a, "name"), a["value"].as_str())?;
                done()
            }
            "classes" => Ok(json!(tools::classes(&self.project))),
            "set_classes" => {
                tools::set_classes(&mut self.project, a["list"].as_array().map(Vec::as_slice).unwrap_or(&[]))?;
                done()
            }
            "rules" => Ok(json!(tools::rules(Some(self.project.doc(View::Brd)?.body())))),
            "set_rules" => {
                let values: Vec<(String, String)> = a["values"]
                    .as_object()
                    .map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect())
                    .unwrap_or_default();
                tools::set_rules(&mut self.project, &values)?;
                done()
            }
            "rules_load" => {
                let text = std::fs::read_to_string(s(a, "path")).map_err(|e| format!("Could not read the rules file: {e}"))?;
                let mut values = tools::read_dru(&text);
                if values.is_empty() {
                    return Err("That file holds no design rules".into());
                }
                let count = values.len();
                // The file's own rounding takes over from the slider's.
                if !values.iter().any(|v| v.0 == "srExactRoundness") {
                    values.push(("srExactRoundness".into(), "no".into()));
                }
                tools::set_rules(&mut self.project, &values)?;
                Ok(json!(count))
            }
            "rules_save" => {
                let text = tools::write_dru(self.project.doc(View::Brd)?.body());
                let text = if text.is_empty() {
                    DEFAULT_RULES.iter().map(|r| format!("{} = {}\n", r.0, r.1)).collect()
                } else {
                    text
                };
                std::fs::write(Path::new(s(a, "path")).with_extension("dru"), text).map_err(|e| e.to_string())?;
                done()
            }
            "set_layer" => {
                tools::set_layer(&mut self.project, a["n"].as_i64().unwrap_or(0), s(a, "name"), a["color"].as_i64().unwrap_or(7))?;
                done()
            }
            "colors" => Ok(json!(COLOURS.to_vec())),
            "replace" => {
                let (lib, name) = self.library(s(a, "lib"))?;
                tools::replace(&mut self.project, a["id"].as_u64().unwrap_or(0), &lib, &name, s(a, "deviceset"), s(a, "device"))?;
                done()
            }
            "update_libs" => {
                let used: std::collections::HashSet<String> = [&self.project.sch, &self.project.brd]
                    .into_iter()
                    .flatten()
                    .flat_map(|d| d.body().list("libraries"))
                    .map(|l| l.s("name").to_string())
                    .collect();
                let mut fresh = HashMap::new();
                for file in library::find_libraries(&self.library_folders()) {
                    let name = stem(&file);
                    if used.contains(&name) && !fresh.contains_key(&name) {
                        if let Ok(d) = Doc::load(&file) {
                            fresh.insert(name, d.body().clone());
                        }
                    }
                }
                let changed = tools::update(&mut self.project, &fresh)?;
                Ok(json!({"changed": changed, "found": fresh.len(), "used": used.len()}))
            }
            "invoke" => Ok(json!(tools::invoke(&mut self.project, sheet, s(a, "part"), s(a, "gate"), (f(a, "x"), f(a, "y")))?)),
            "gates" => Ok(json!(tools::free_gates(self.project.doc(View::Sch)?.body(), s(a, "part")))),
            "pinswap" => {
                tools::pinswap(&mut self.project, sheet, pt(&a["a"]), pt(&a["b"]))?;
                done()
            }
            "gateswap" => {
                tools::gateswap(&mut self.project, sheet, a["a"].as_u64().unwrap_or(0), a["b"].as_u64().unwrap_or(0))?;
                done()
            }
            "show" => Ok(json!(tools::named_ids(self.project.doc(v)?.body(), v == View::Brd, sheet, s(a, "name")))),
            "pads_on" => {
                // The pads of a signal, as shapes to draw: points and the width round them.
                let body = self.project.doc(View::Brd)?.body();
                let rules = Rules::of(Some(body));
                let name = s(a, "name");
                let (top, bottom) = (board::layer_bit(1), board::layer_bit(16));
                let pads: Vec<Value> = board::copper(body, &rules)
                    .iter()
                    .filter(|c| matches!(c.kind, Kind::Pad | Kind::Smd) && c.signal.as_deref().is_some_and(|sig| sig.eq_ignore_ascii_case(name)))
                    .map(|c| {
                        let layer = match (c.layers & top != 0, c.layers & bottom != 0) {
                            (true, true) => 17,
                            (true, false) => 1,
                            _ => 16,
                        };
                        json!({"l": layer, "w": c.shape.r * 2.0, "p": c.shape.pts.iter().flat_map(|p| [p.0, p.1]).collect::<Vec<_>>()})
                    })
                    .collect();
                Ok(json!(pads))
            }
            "rename_info" => {
                let id = a["id"].as_u64().unwrap_or(0);
                let body = self.project.doc(v)?.body();
                let has = |n: &Node| n.children.iter().any(|c| c.id == id);
                if v == View::Brd {
                    let signal = body.list("signals").iter().find(|s| has(s)).ok_or("Pick a trace")?;
                    let sch = self.project.sch.as_ref().map(|d| d.body());
                    let name = signal.s("name");
                    // The sheet to go to, for renaming it there.
                    let at = sch.and_then(|s| s.list("sheets").iter().position(|x| x.list("nets").iter().any(|n| n.s("name") == name)));
                    Ok(json!({"name": name, "locked": edit::name_from_schematic(sch, signal), "sheet": at, "pieces": 1, "pins": []}))
                } else {
                    let (name, segment) = body
                        .list("sheets")
                        .get(sheet)
                        .into_iter()
                        .flat_map(|s| s.list("nets"))
                        .find_map(|n| n.children.iter().find(|s| has(s)).map(|s| (n.s("name"), s)))
                        .ok_or("Pick a net wire")?;
                    let pieces: usize = body
                        .list("sheets")
                        .iter()
                        .flat_map(|s| s.list("nets"))
                        .filter(|n| n.s("name") == name)
                        .map(|n| n.children.len())
                        .sum();
                    let pins: Vec<String> = segment
                        .children
                        .iter()
                        .filter(|c| c.tag == "pinref")
                        .map(|c| format!("{} {}", c.s("part"), c.s("pin")))
                        .collect();
                    Ok(json!({"name": name, "locked": false, "sheet": sheet, "pieces": pieces, "pins": pins}))
                }
            }
            "name_of" =>Ok(json!(tools::name_of(self.project.doc(v)?.body(), v == View::Brd, sheet, a["id"].as_u64().unwrap_or(0)))),
            "browse" => Ok(tools::browse(self.project.doc(v)?.body(), v == View::Brd)),
            "optimize" => Ok(json!(tools::optimize(&mut self.project, v, sheet)?)),
            // The toolbar button: more than the original's OPTIMIZE does.
            "tidy_lines" => {
                let ids: Vec<u64> = a["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                let reach = self.pref("optimizeReach");
                Ok(json!(crate::optimize::lines(&mut self.project, v, sheet, reach, &ids)?))
            }
            "fanout" => Ok(json!(tools::fanout(&mut self.project, a["id"].as_u64().unwrap_or(0), f(a, "width").max(0.1), f(a, "drill").max(0.2))?)),
            "meander" => {
                tools::meander(&mut self.project, a["id"].as_u64().unwrap_or(0), f(a, "length"))?;
                done()
            }
            "signal" => Ok(json!(tools::signal(&mut self.project, &points(a, "pts"), s(a, "name"))?)),
            "script" => {
                let body = match a["path"].as_str() {
                    Some(p) => std::fs::read_to_string(p).map_err(|e| format!("Could not read the script: {e}"))?,
                    None => s(a, "text").to_string(),
                };
                let unit = if s(a, "unit").is_empty() { "mm" } else { s(a, "unit") };
                script::run(self, v, sheet, &body, unit)
            }
            "pdf" => {
                let name = self.name();
                let doc = self.project.doc(v)?;
                let opts = print::Options { mono: a["mono"].as_bool().unwrap_or(false), scale: f(a, "scale"), mirror: a["mirror"].as_bool().unwrap_or(false) };
                let path = Path::new(s(a, "path")).with_extension("pdf");
                let bytes = print::pdf(doc, v == View::Brd, &name, &hidden, &opts)?;
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                Ok(json!(path.to_string_lossy()))
            }
            "list" => {
                let kind = s(a, "kind");
                let text = print::list(&self.project, kind)?;
                if let Some(p) = a["path"].as_str() {
                    std::fs::write(p, &text).map_err(|e| e.to_string())?;
                }
                Ok(json!(text))
            }
            "add_part" => {
                let (lib, name) = self.library(s(a, "lib"))?;
                let at = (f(a, "x"), f(a, "y"));
                let rot = if s(a, "rot").is_empty() { "R0" } else { s(a, "rot") };
                let id = if v == View::Sch {
                    edit::add_part(&mut self.project, sheet, &lib, &name, s(a, "deviceset"), s(a, "device"), at, rot)?
                } else {
                    edit::add_element(&mut self.project, &lib, &name, s(a, "deviceset"), s(a, "device"), at, rot)?
                };
                Ok(json!(id))
            }
            "wires" => {
                let layer = a["layer"].as_u64().unwrap_or(91) as u16;
                let kind = s(a, "kind");
                let width = match kind {
                    "net" => NET_WIDTH,
                    "bus" => BUS_WIDTH,
                    _ => f(a, "width"),
                };
                edit::add_wires(&mut self.project, v, sheet, kind, &points(a, "pts"), width, layer)?;
                done()
            }
            "route" => {
                let segs: Vec<(Pt, Pt, u16)> = a["segs"]
                    .as_array()
                    .map(|x| x.iter().map(|s| (pt(&s[0]), pt(&s[1]), s[2].as_u64().unwrap_or(1) as u16)).collect())
                    .unwrap_or_default();
                edit::route(&mut self.project, s(a, "signal"), &segs, &points(a, "vias"), f(a, "width"), f(a, "drill"), a["loop"].as_bool().unwrap_or(false))?;
                done()
            }
            "ripup" => {
                // From one picked trace: a piece, the trace, or all joined to it.
                if let Some(mode) = a["mode"].as_str() {
                    return Ok(json!(tools::ripup_from(&mut self.project, a["id"].as_u64().unwrap_or(0), mode)?));
                }
                // Ripping up a polygon turns it back into an outline.
                let ids = ids(a);
                let n = edit::ripup(&mut self.project, &ids)?;
                self.project.filled.retain(|id, _| !ids.is_empty() && !ids.contains(id));
                Ok(json!(n))
            }
            "place" if v == View::Lib => Ok(json!(libedit::place(
                &mut self.project,
                s(a, "what"),
                &points(a, "pts"),
                s(a, "text"),
                a["layer"].as_u64().unwrap_or(94) as u16,
                f(a, "width"),
                &a["extra"]
            )?)),
            "place" => Ok(json!(edit::place(
                &mut self.project,
                v,
                sheet,
                s(a, "what"),
                &points(a, "pts"),
                s(a, "text"),
                a["layer"].as_u64().unwrap_or(21) as u16,
                f(a, "width")
            )?)),
            "outline" => {
                edit::set_outline(&mut self.project, f(a, "w"), f(a, "h"))?;
                done()
            }
            "board" => {
                // Make a board for a schematic that has none.
                if self.project.brd.is_none() {
                    let sch = self.project.sch.as_ref().ok_or("Open a schematic first")?;
                    let mut brd = crate::nets::board_from(sch.body(), (self.pref("boardWidth"), self.pref("boardHeight")));
                    if self.pref("brdGrid") != BRD_GRID {
                        crate::model::set_grid(&mut brd, self.pref("brdGrid"));
                    }
                    brd.path = sch.path.as_ref().map(|p| p.with_extension("brd"));
                    crate::rats::ratsnest(brd.body_mut());
                    self.project.brd = Some(brd);
                    self.project.undo.clear();
                    self.project.redo.clear();
                    self.project.dirty = true;
                }
                done()
            }
            "sheet_add" => {
                self.project.change(|p| {
                    p.doc_mut(View::Sch)?.body_mut().ensure("sheets").children.push(new_sheet());
                    Ok(())
                })?;
                done()
            }
            "sheet_delete" => {
                self.project.change(|p| {
                    let body = p.doc_mut(View::Sch)?.body_mut();
                    let sh = body.list("sheets").get(sheet).ok_or("No such sheet")?;
                    if !sh.list("instances").is_empty() || !sh.list("nets").is_empty() {
                        return Err("Delete the parts and nets on this sheet first".into());
                    }
                    let id = sh.id;
                    if body.list("sheets").len() < 2 {
                        return Err("A schematic keeps at least one sheet".into());
                    }
                    body.remove(id);
                    Ok(())
                })?;
                done()
            }
            "undo" => Ok(json!(self.project.step(v, false))),
            "redo" => Ok(json!(self.project.step(v, true))),
            "layer" => {
                let n = a["n"].as_i64().unwrap_or(0);
                let on = a["visible"].as_bool().unwrap_or(true);
                let doc = self.project.doc_mut(v)?;
                if let Some(ls) = doc.drawing_mut().child_mut("layers") {
                    for l in ls.children.iter_mut().filter(|l| l.i("number") == n) {
                        l.set("visible", if on { "yes" } else { "no" });
                    }
                }
                done()
            }
            "grid" => {
                let mm = f(a, "mm");
                if v == View::Lib {
                    if mm > 0.001 && mm < 100.0 {
                        self.lib_grid.insert(self.project.target.0.clone(), mm);
                    }
                } else if mm > 0.001 && mm < 100.0 {
                    let doc = self.project.doc_mut(v)?;
                    if let Some(g) = doc.drawing_mut().child_mut("grid") {
                        g.setf("distance", mm);
                        g.set("unitdist", "mm");
                        g.set("unit", "mm");
                    }
                }
                done()
            }
            "board_preview" => Ok(cam::preview(self.project.doc(View::Brd)?)),
            "preview_color" => {
                // Kept in the board file, where the original keeps them too.
                let (name, hex) = (s(a, "name"), s(a, "color").trim_start_matches('#'));
                let known = ["soldermaskcolor", "silkscreencolor", "coppercolor", "substratecolor", "backgroundcolor"];
                if !known.contains(&name) || hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err("That is not a preview colour".into());
                }
                let alpha = if name == "soldermaskcolor" { "C8" } else { "FF" };
                let value = format!("0x{alpha}{}", hex.to_ascii_uppercase());
                let list = self.project.doc_mut(View::Brd)?.body_mut().ensure("mfgpreviewcolors");
                match list.children.iter_mut().find(|c| c.s("name") == name) {
                    Some(c) => c.set("color", &value),
                    None => list.children.push(Node::new("mfgpreviewcolor").with("name", name).with("color", &value)),
                }
                self.project.dirty = true;
                done()
            }
            "ratsnest" => {
                let brd = self.project.doc_mut(View::Brd)?;
                let filled = pour::calculate(brd.body());
                let pours = pour::current(brd.body(), &filled);
                let left = crate::rats::ratsnest_using(brd.body_mut(), &pours);
                self.project.filled = filled;
                Ok(json!(left))
            }
            "unpour" => {
                // Back to outlines, as RIPUP does to a polygon: all of them,
                // those named, or those of one signal.
                let (ids, signal) = (ids(a), s(a, "signal"));
                let named: Vec<u64> = match self.project.doc(View::Brd) {
                    Ok(brd) if !signal.is_empty() => brd
                        .body()
                        .list("signals")
                        .iter()
                        .filter(|g| g.s("name").eq_ignore_ascii_case(signal))
                        .flat_map(|g| g.children.iter().filter(|c| c.tag == "polygon").map(|c| c.id))
                        .collect(),
                    _ => ids.clone(),
                };
                let all = ids.is_empty() && signal.is_empty();
                let before = self.project.filled.len();
                self.project.filled.retain(|id, _| !all && !named.contains(id));
                Ok(json!(before - self.project.filled.len()))
            }
            "drc_fix" => {
                // The findings that have one right answer: too thin and too small.
                let (what, id) = (s(a, "fix").to_string(), a["id"].as_u64().unwrap_or(0));
                self.project.change(|p| {
                    let body = p.doc_mut(View::Brd)?.body_mut();
                    let rules = Rules::of(Some(body));
                    let (tag, key, rule) = match what.as_str() {
                        "width" => ("wire", "width", "msWidth"),
                        "drill" => ("via", "drill", "msDrill"),
                        _ => return Err("That has to be put right by hand.".into()),
                    };
                    let found = body
                        .ensure("signals")
                        .children
                        .iter_mut()
                        .flat_map(|g| &mut g.children)
                        .find(|c| c.id == id && c.tag == tag)
                        .ok_or("That object is gone")?;
                    found.setf(key, rules.len(rule));
                    Ok(())
                })?;
                done()
            }
            "autoroute" => {
                let opt = crate::route::Options {
                    width: f(a, "width").max(0.1),
                    drill: f(a, "drill").max(0.2),
                    grid: f(a, "grid").max(0.1),
                    only: None,
                };
                let (mut routed, mut open) = (0, 0);
                self.project.change(|p| {
                    let body = p.doc_mut(View::Brd)?.body_mut();
                    crate::rats::ratsnest(body);
                    (routed, open) = crate::route::autoroute(body, opt);
                    Ok(())
                })?;
                Ok(json!({"routed": routed, "open": open}))
            }
            "erc" => {
                let sch = self.project.doc(View::Sch)?;
                let mut issues = check::erc(sch.body());
                if let Some(brd) = &self.project.brd {
                    for m in crate::nets::consistency(sch.body(), brd.body()).into_iter().take(100) {
                        issues.push(check::Issue::new("error", "Board mismatch", m, (0.0, 0.0), 0));
                    }
                }
                Ok(json!(check::approvals(self.project.doc(View::Sch)?.body(), issues)))
            }
            "drc" => {
                let brd = self.project.doc(View::Brd)?;
                Ok(json!(check::approvals(brd.body(), check::drc(brd.body()))))
            }
            "overlaps" => {
                let body = self.project.doc(View::Brd)?.body();
                let rules = Rules::of(Some(body));
                let pours = pour::all(body);
                let found: Vec<String> = pour::clashes(body, &rules, &pours)
                    .into_iter()
                    .map(|(a, b, layer, _)| format!("{a} and {b} (layer {layer})"))
                    .collect();
                Ok(json!(found))
            }
            "export" => {
                let brd = self.project.doc(View::Brd)?;
                let files = cam::export(brd, Path::new(s(a, "folder")), &self.name())?;
                Ok(json!(files.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()))
            }
            "parts" => {
                let idx = self.index.lock().unwrap();
                let (hits, total) = library::search(&idx.0, s(a, "q"), 150);
                Ok(json!({"parts": hits, "total": total, "ready": idx.1, "all": idx.0.len()}))
            }
            "preview" => {
                let (lib, _) = self.library(s(a, "lib"))?;
                let (sym, pkg) = scene::preview(&lib, s(a, "deviceset"), s(a, "device"));
                let layers = layer_list(&new_library());
                Ok(json!({"symbol": sym.prims, "package": pkg.prims, "layers": layers}))
            }
            "make_part" => {
                let spec: library::PartSpec = serde_json::from_value(a["spec"].clone()).map_err(|e| e.to_string())?;
                let path = self.user_library();
                let mut doc = if path.exists() {
                    Doc::load(&path)?
                } else {
                    let mut d = new_library();
                    d.path = Some(path.clone());
                    d
                };
                library::make_part(doc.body_mut(), &spec)?;
                std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
                doc.save()?;
                self.reindex();
                Ok(json!(path.to_string_lossy()))
            }
            "add_folder" | "remove_folder" => {
                let (folder, key) = (s(a, "path"), App::folder_key(s(a, "kind")));
                let mut st = self.settings();
                let mut list: Vec<Value> = st[key].as_array().cloned().unwrap_or_default();
                list.retain(|x| x.as_str() != Some(folder));
                if cmd == "add_folder" {
                    list.push(json!(folder));
                }
                st[key] = json!(list);
                self.save_settings(&st);
                if key == "folders" {
                    self.reindex();
                }
                Ok(self.prefs_view())
            }
            _ => extra::call(self, cmd, a, v, sheet),
        }
    }
}

fn collect_projects(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                collect_projects(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x == "sch") || (p.extension().is_some_and(|x| x == "brd") && !p.with_extension("sch").exists()) {
            out.push(p);
        }
    }
}
