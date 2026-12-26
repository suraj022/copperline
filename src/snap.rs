//! STEP files from SnapEDA (SnapMagic). Their terms do not allow programs to
//! fetch from the site, so the person browses it in a window and downloads
//! there; all this does is build the search address and find the model in
//! whatever arrives.

use std::io::Read;

pub const SITE: &str = "https://www.snapeda.com";
/// Larger than any model of a single part.
pub const LIMIT: u64 = 100_000_000;

/// The address of the site's search for some words.
pub fn search_url(words: &str) -> String {
    let mut q = String::new();
    for b in words.trim().bytes().take(120) {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => q.push(b as char),
            b' ' => q.push('+'),
            _ => q.push_str(&format!("%{b:02X}")),
        }
    }
    format!("{SITE}/search/?q={q}")
}

/// Whether an address is that of a model or an archive, whatever its query.
pub fn is_file_address(address: &str) -> bool {
    let path = address.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    [".step", ".stp", ".zip"].iter().any(|end| path.ends_with(end))
}

fn is_step(body: &[u8]) -> bool {
    body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body).trim_ascii_start().starts_with(b"ISO-10303-21")
}

/// The STEP model a download is, or holds: its name and contents. Nothing is
/// unpacked to disk, so names inside an archive are only ever shown.
pub fn step_in(name: &str, body: Vec<u8>) -> Result<Option<(String, Vec<u8>)>, String> {
    if is_step(&body) {
        return Ok(Some((name.to_string(), body)));
    }
    if !body.starts_with(b"PK") {
        return Ok(None);
    }
    let broken = |e: &dyn std::fmt::Display| format!("Could not open the downloaded archive: {e}");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(body)).map_err(|e| broken(&e))?;
    for i in 0..archive.len().min(2000) {
        let entry = archive.by_index(i).map_err(|e| broken(&e))?;
        let inside = entry.name().map_err(|e| broken(&e))?.into_owned();
        let lower = inside.to_ascii_lowercase();
        if !(lower.ends_with(".step") || lower.ends_with(".stp")) {
            continue;
        }
        let mut model = vec![];
        entry.take(LIMIT + 1).read_to_end(&mut model).map_err(|e| broken(&e))?;
        if model.len() as u64 > LIMIT {
            return Err("The model in that archive is over 100 MB, too large for a part".into());
        }
        if is_step(&model) {
            let short = inside.rsplit(['/', '\\']).next().unwrap_or(&inside).to_string();
            return Ok(Some((short, model)));
        }
    }
    Ok(None)
}
