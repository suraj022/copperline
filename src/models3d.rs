//! Which 3D model each footprint shows and how it is lined up: STEP files the
//! person added, from their computer or from library.io, models taken away, and
//! nudges. Kept in the config folder, so a choice made once applies in every
//! design.

use crate::autodesk;
use crate::xml::Node;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Choice {
    /// The key of a STEP file the person added, and what it was called.
    pub file: Option<String>,
    pub name: String,
    /// The added file came from library.io.
    pub library: bool,
    /// The added file was downloaded from SnapEDA.
    pub snapeda: bool,
    /// Show no model here, only the plain block.
    pub removed: bool,
    /// Millimetres, then degrees about X, Y and Z, in the footprint's own space.
    pub offset: [f64; 3],
    pub rotate: [f64; 3],
}

pub type Choices = BTreeMap<String, Choice>;

/// The two folders models are read from.
pub struct Store {
    /// Autodesk models fetched for the parts that name them.
    pub downloads: PathBuf,
    /// The person's choices and the STEP files they added.
    pub own: PathBuf,
}

impl Store {
    pub fn file(&self, key: &str) -> PathBuf {
        // Added files are numbered from zero, which no Autodesk package is.
        let folder = if key.starts_with("0-") { &self.own } else { &self.downloads };
        folder.join(format!("{key}.step"))
    }

    /// Choices and added files made by earlier versions sat with the
    /// downloads; they move to the config folder once.
    pub fn move_earlier(&self) {
        let old = self.downloads.join("choices.json");
        if self.own.join("choices.json").exists() || !old.exists() || std::fs::create_dir_all(&self.own).is_err() {
            return;
        }
        let shift = |from: &Path| {
            let Some(name) = from.file_name() else { return };
            let to = self.own.join(name);
            // A rename cannot cross disks, so fall back to copying.
            if std::fs::rename(from, &to).is_err() && std::fs::copy(from, &to).is_ok() {
                let _ = std::fs::remove_file(from);
            }
        };
        for file in std::fs::read_dir(&self.downloads).into_iter().flatten().flatten().map(|e| e.path()) {
            if file.file_name().is_some_and(|n| n.to_string_lossy().starts_with("0-")) {
                shift(&file);
            }
        }
        // Last, so that a move cut short is taken up again.
        shift(&old);
    }
}

/// What a choice is filed under: the footprint and the library it is from.
pub fn footprint(element: &Node) -> String {
    format!("{}|{}|{}", element.s("library"), element.s("library_urn"), element.s("package"))
}

pub fn load(cache: &Path) -> Choices {
    std::fs::read_to_string(cache.join("choices.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(cache: &Path, choices: &Choices) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Could not keep the 3D model settings: {e}");
    std::fs::create_dir_all(cache).map_err(failed)?;
    let part = cache.join("choices.part");
    std::fs::write(&part, serde_json::to_string_pretty(choices).unwrap_or_default()).and_then(|()| std::fs::rename(&part, cache.join("choices.json"))).map_err(failed)
}

/// The key of the model a part shows, whether or not its file is there.
pub fn key_of(brd: &Node, element: &Node, choice: Option<&Choice>) -> Option<String> {
    match choice {
        Some(c) if c.removed => None,
        Some(Choice { file: Some(key), .. }) => Some(key.clone()),
        _ => autodesk::package_of(brd, element).map(|p| format!("{}-{}", p.id, p.version)),
    }
}

/// Changes one footprint's choice. A file that is no longer chosen is deleted.
fn change(cache: &Path, footprint: &str, edit: impl FnOnce(&mut Choice)) -> Result<(), String> {
    let mut choices = load(cache);
    let mut choice = choices.remove(footprint).unwrap_or_default();
    let old = choice.file.clone();
    edit(&mut choice);
    let new = choice.file.clone();
    if choice != Choice::default() {
        choices.insert(footprint.into(), choice);
    }
    save(cache, &choices)?;
    if let Some(old) = old.filter(|o| Some(o) != new.as_ref()) {
        let _ = std::fs::remove_file(cache.join(format!("{old}.step")));
    }
    Ok(())
}

/// Copies a STEP file in and shows it on this footprint.
pub fn add(cache: &Path, footprint: &str, from: &Path) -> Result<(), String> {
    let size = std::fs::metadata(from).map_err(|e| format!("Could not read the file: {e}"))?.len();
    if size > 100_000_000 {
        return Err("That file is over 100 MB, too large for a part model".into());
    }
    let body = std::fs::read(from).map_err(|e| format!("Could not read the file: {e}"))?;
    let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    keep(cache, footprint, &body, name, false)
}

/// Keeps the contents of a STEP file and shows it on this footprint.
pub fn keep(cache: &Path, footprint: &str, body: &[u8], name: String, library: bool) -> Result<(), String> {
    let start = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body).trim_ascii_start();
    if !start.starts_with(b"ISO-10303-21") {
        return Err("That is not a STEP file".into());
    }
    let text = String::from_utf8(start.to_vec()).unwrap_or_else(|_| String::from_utf8_lossy(start).into_owned());
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros());
    let key = format!("0-{stamp}");
    std::fs::create_dir_all(cache).map_err(|e| format!("Could not make the model folder: {e}"))?;
    std::fs::write(cache.join(format!("{key}.step")), text).map_err(|e| format!("Could not keep the model: {e}"))?;
    change(cache, footprint, |c| *c = Choice { file: Some(key), name, library, ..Choice::default() })
}

/// The same for a model the person downloaded from SnapEDA.
pub fn keep_from_snapeda(cache: &Path, footprint: &str, body: &[u8], name: String) -> Result<(), String> {
    keep(cache, footprint, body, name, false)?;
    change(cache, footprint, |c| c.snapeda = true)
}

pub fn remove(cache: &Path, footprint: &str) -> Result<(), String> {
    change(cache, footprint, |c| *c = Choice { removed: true, ..Choice::default() })
}

/// Back to the Autodesk model, as downloaded.
pub fn reset(cache: &Path, footprint: &str) -> Result<(), String> {
    change(cache, footprint, |c| *c = Choice::default())
}

pub fn adjust(cache: &Path, footprint: &str, offset: [f64; 3], rotate: [f64; 3]) -> Result<(), String> {
    if offset.iter().chain(&rotate).any(|v| !v.is_finite() || v.abs() > 10_000.0) {
        return Err("That position is out of range".into());
    }
    change(cache, footprint, |c| {
        c.offset = offset;
        c.rotate = rotate;
    })
}

/// A point of the model turned about X, then Y, then Z.
pub fn turned(rotate: [f64; 3], p: [f64; 3]) -> [f64; 3] {
    let [mut x, mut y, mut z] = p;
    let (s, c) = rotate[0].to_radians().sin_cos();
    (y, z) = (c * y - s * z, s * y + c * z);
    let (s, c) = rotate[1].to_radians().sin_cos();
    (z, x) = (c * z - s * x, s * z + c * x);
    let (s, c) = rotate[2].to_radians().sin_cos();
    (x, y) = (c * x - s * y, s * x + c * y);
    [x, y, z]
}
