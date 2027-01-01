//! The choices made on the settings page: their defaults and what each may be.
//! Where a default is the original's, app/MECHANICS.md says where it came from.

use crate::model::{BOARD_SIZE, BRD_GRID, SCH_GRID, TRACK_WIDTH, VIA_DRILL};
use serde_json::{json, Value};

pub fn defaults() -> Value {
    json!({
        // Mouse and touchpad.
        "wheelStep": 10.0, "wheelReverse": false, "pinchSpeed": 2.5,
        // Appearance.
        "boardBackground": "theme", "schematicBackground": "theme",
        "gridShow": true, "gridStyle": "lines", "gridSpacing": 9.0, "cursor": "small",
        // Editing and routing.
        "reach": 7.0, "optimizeReach": 0.254, "snapLength": 0.508, "snapPads": true,
        "moveMode": "keep", "obstacles": "walk", "loops": "yes",
        "routeBend": 1, "wireBend": 0, "bends": [0, 1, 4, 2, 3],
        "liveDrc": true,
        "checkUpdates": true,
        // New designs.
        "schGrid": SCH_GRID, "brdGrid": BRD_GRID, "boardWidth": BOARD_SIZE, "boardHeight": BOARD_SIZE,
        "trackWidth": TRACK_WIDTH, "viaDrill": VIA_DRILL,
        // Backup.
        "backups": 9, "autoSave": 5,
    })
}

/// The value to keep for one setting, or None when what was asked makes no sense.
fn accept(key: &str, v: &Value) -> Option<Value> {
    let within = |low: f64, high: f64| v.as_f64().filter(|n| n.is_finite()).map(|n| json!(n.clamp(low, high)));
    let whole = |low: f64, high: f64| v.as_f64().filter(|n| n.is_finite()).map(|n| json!(n.round().clamp(low, high) as i64));
    let one_of = |list: &[&str]| v.as_str().filter(|s| list.contains(s)).map(|s| json!(s));
    let bend = |n: &Value| n.as_u64().filter(|n| *n <= 4);
    match key {
        "wheelStep" => within(0.0, 60.0),
        "pinchSpeed" => within(0.5, 5.0),
        "wheelReverse" | "gridShow" | "snapPads" | "liveDrc" | "checkUpdates" => v.as_bool().map(|b| json!(b)),
        "boardBackground" | "schematicBackground" => one_of(&["theme", "dark", "light"]),
        "gridStyle" => one_of(&["lines", "dots"]),
        "gridSpacing" => within(4.0, 40.0),
        "cursor" => one_of(&["small", "large"]),
        "reach" => within(3.0, 30.0),
        "snapLength" => within(0.0, 5.0),
        "optimizeReach" => within(0.0, 2.0),
        "moveMode" => one_of(&["keep", "free", "off"]),
        "obstacles" => one_of(&["walk", "ignore"]),
        "loops" => one_of(&["yes", "no"]),
        "routeBend" | "wireBend" => bend(v).map(|n| json!(n)),
        "bends" => {
            let list: Vec<u64> = v.as_array()?.iter().filter_map(bend).collect();
            (!list.is_empty()).then(|| json!(list))
        }
        "schGrid" | "brdGrid" => within(0.001, 25.4),
        "boardWidth" | "boardHeight" => within(1.0, 1600.0),
        "trackWidth" => within(0.01, 25.0),
        "viaDrill" => within(0.05, 10.0),
        "backups" => whole(0.0, 9.0),
        "autoSave" => whole(0.0, 60.0),
        _ => None,
    }
}

/// The defaults, with whatever of `stored` still makes sense put over them.
pub fn merge(stored: &Value) -> Value {
    let mut out = defaults();
    if let Some(map) = stored.as_object() {
        for (k, v) in map {
            if let Some(v) = accept(k, v) {
                out[k.as_str()] = v;
            }
        }
    }
    out
}
