//! Running a CAM job file (.cam) of the original: each output it lists becomes
//! a file of the layers it names, under the job's own file name. Gerber and
//! drill files lie at the top of the zip, as in the original's zips.

use crate::board;
use crate::cam::{self, Board, Gerber};
use crate::model::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct Made {
    /// Place in the zip and text.
    pub files: Vec<(String, String)>,
    /// Outputs of the job that were not made, by name.
    pub left_out: Vec<String>,
}

/// The CAM job in the board's own folder: the one with the board's name, or
/// else the only one there.
pub fn beside(board: &Path) -> Option<String> {
    let same = board.with_extension("cam");
    if same.is_file() {
        return Some(same.to_string_lossy().into());
    }
    let jobs: Vec<PathBuf> = std::fs::read_dir(board.parent()?)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cam")))
        .collect();
    match jobs.as_slice() {
        [only] => Some(only.to_string_lossy().into()),
        _ => None,
    }
}

pub fn run(doc: &Doc, job: &Path, board_name: &str) -> Result<Made, String> {
    let text = std::fs::read_to_string(job).map_err(|e| format!("Could not read the CAM job: {e}"))?;
    if text.trim_start().starts_with('[') {
        return Err("This CAM job is in the old style (from before version 9), which isn't supported.".into());
    }
    let job: Value = serde_json::from_str(&text).map_err(|_| "That file is not a CAM job.".to_string())?;
    make(doc, &job, board_name)
}

/// The job's name for a file, with the board's name put in. Only the last part
/// is used: a job cannot place files outside the zip.
fn file_name(format: &str, board_name: &str) -> String {
    let full = format.replace("%N", board_name);
    full.rsplit(['/', '\\']).find(|p| !p.is_empty() && *p != ".." && *p != ".").unwrap_or("output").to_string()
}

fn folder_name(prefix: &str) -> String {
    prefix.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".." && *p != ".").map(|p| format!("{p}/")).collect()
}

/// Outputs that are turned, shifted or mirrored are not made: a file that
/// looks right and is not would be worse than none.
fn moved(out: &Value) -> bool {
    let o = &out["advanced_options"];
    ["mirror", "rotate", "upside_down"].iter().any(|k| o[*k].as_bool() == Some(true))
        || ["offset_x", "offset_y"].iter().any(|k| o[*k].as_f64().is_some_and(|v| v != 0.0))
        || out["polarity"].as_str() == Some("negative")
}

/// What a Gerber file says it is, from the layers in it.
fn function(layers: &[u16], copper_layers: &[u16]) -> String {
    if let Some(l) = layers.iter().find(|l| (1..=16).contains(*l)) {
        let n = copper_layers.iter().position(|c| c == l).map_or(1, |i| i + 1);
        let side = match l {
            1 => "Top",
            16 => "Bot",
            _ => "Inr",
        };
        return format!("Copper,L{n},{side}");
    }
    let has = |want: &[u16]| layers.iter().any(|l| want.contains(l));
    match () {
        _ if has(&[29]) => "Soldermask,Top",
        _ if has(&[30]) => "Soldermask,Bot",
        _ if has(&[31]) => "Paste,Top",
        _ if has(&[32]) => "Paste,Bot",
        _ if has(&[21, 25]) => "Legend,Top",
        _ if has(&[22, 26]) => "Legend,Bot",
        _ if has(&[20, 46]) => "Profile,NP",
        _ => "Other",
    }
    .to_string()
}

fn make(doc: &Doc, job: &Value, board_name: &str) -> Result<Made, String> {
    let brd = doc.body();
    let shapes = Board::of(doc);
    let copper_layers = board::copper_layers(brd);
    let mut made = Made { files: vec![], left_out: vec![] };
    let sections = job["outputs"].as_array().ok_or("That file is not a CAM job.")?;
    for section in sections {
        let outputs = section["outputs"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        match section["output_type"].as_str().unwrap_or("") {
            "gerber" => {
                for out in outputs {
                    let called = out["name"].as_str().unwrap_or("a layer").to_string();
                    let layers: Vec<u16> = out["layers"].as_array().into_iter().flatten().filter_map(|l| l.as_u64().and_then(|l| u16::try_from(l).ok())).collect();
                    let copper = layers.iter().copied().find(|l| (1..=16).contains(l));
                    // A job for more layers than the board has names some it lacks.
                    if moved(out) || copper.is_some_and(|l| !copper_layers.contains(&l)) {
                        made.left_out.push(called);
                        continue;
                    }
                    let mut g = Gerber::new();
                    if let Some(l) = copper {
                        shapes.copper_into(&mut g, brd, l);
                    }
                    for (layer, top, paste) in [(29, true, false), (30, false, false), (31, true, true), (32, false, true)] {
                        if layers.contains(&layer) {
                            shapes.openings_into(&mut g, brd, top, paste);
                        }
                    }
                    // Copper, pads, vias, masks and paste are done; the rest is drawing.
                    let drawn: Vec<u16> = layers.iter().copied().filter(|l| *l > 18 && !(29..=32).contains(l)).collect();
                    shapes.drawn_into(&mut g, &drawn);
                    let name = file_name(out["filename_format"].as_str().unwrap_or("%N.gbr"), board_name);
                    made.files.push((name, g.finish(&function(&layers, &copper_layers))));
                }
            }
            "drill" => {
                for out in outputs {
                    let kind = |k: &str| out["drills"][k].as_bool().unwrap_or(true);
                    let found = cam::drills_of(brd, kind("PTH"), kind("NPTH"), kind("VIA"));
                    let span = (out["layers"]["from"].as_u64().unwrap_or(1) as u16, out["layers"]["to"].as_u64().unwrap_or(16) as u16);
                    let name = file_name(out["filename_format"].as_str().unwrap_or("%N.TXT"), board_name);
                    for (at, text) in cam::excellon(found) {
                        // Holes that only join some layers get a file of their own.
                        let name = match name.rsplit_once('.') {
                            _ if at == span => name.clone(),
                            Some((stem, end)) => format!("{stem}_{}_{}.{end}", at.0, at.1),
                            None => format!("{name}_{}_{}", at.0, at.1),
                        };
                        made.files.push((name, text));
                    }
                }
            }
            "assembly" => {
                let folder = folder_name(section["filename_prefix"].as_str().unwrap_or("Assembly"));
                made.files.push((format!("{folder}bill_of_materials.csv"), cam::bom(brd)));
                made.files.push((format!("{folder}pick_and_place_front.csv"), cam::placement(brd, false)));
                made.files.push((format!("{folder}pick_and_place_back.csv"), cam::placement(brd, true)));
            }
            "drawing" => made.left_out.push("PDF drawings".into()),
            other => made.left_out.push(format!("{other} output")),
        }
    }
    if made.files.is_empty() {
        return Err("That CAM job lists nothing this app can make.".into());
    }
    let mut names: Vec<&String> = made.files.iter().map(|f| &f.0).collect();
    names.sort();
    if let Some(twice) = names.windows(2).find(|w| w[0] == w[1]) {
        return Err(format!("The CAM job gives two files the name {}.", twice[0]));
    }
    Ok(made)
}
