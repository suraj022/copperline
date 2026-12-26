//! An original single-stroke font used on screen and in the factory files.
//! Each glyph is a list of polylines on a grid 4 wide and 6 tall
//! (baseline 0; a leading "v" drops a letter 2). Points are digit pairs; a space starts a new stroke.

use crate::geom::{Place, Pt, Rot};

fn glyph(c: char) -> &'static str {
    match c {
        'A' => "0004264440 0242",
        'B' => "00063645443303 33424130",
        'C' => "4536160501103041",
        'D' => "00062644422000",
        'E' => "46060040 0333",
        'F' => "460600 0333",
        'G' => "45361605011030414323",
        'H' => "0006 4046 0343",
        'I' => "1030 2026 1636",
        'J' => "0110304146",
        'K' => "0006 4602 2440",
        'L' => "060040",
        'M' => "0006234640",
        'N' => "00064046",
        'O' => "103041453616050110",
        'P' => "00063645443303",
        'Q' => "103041453616050110 2240",
        'R' => "00063645443303 2340",
        'S' => "453616050413334241301001",
        'T' => "0646 2620",
        'U' => "060110304146",
        'V' => "062046",
        'W' => "0610233046",
        'X' => "0046 0640",
        'Y' => "062346 2320",
        'Z' => "06460040",
        'a' => "0314344340 421201103041",
        'b' => "0600 0314344341301001",
        'c' => "4334140301103041",
        'd' => "4640 4334140301103041",
        'e' => "02424334140301103041",
        'f' => "4536261510 0434",
        'g' => "v4536160503123243 4641301001",
        'h' => "0600 0314344340",
        'i' => "2024 2526 1030",
        'j' => "v3631201001 3738",
        'k' => "0600 3401 1230",
        'l' => "16262130",
        'm' => "0004 03142320 23344340",
        'n' => "0004 0314344340",
        'o' => "103041433414030110",
        'p' => "v0600 0516364543321203",
        'q' => "v4640 4536160503123243",
        'r' => "0004 03143443",
        's' => "43341403123241301001",
        't' => "1611203041 0434",
        'u' => "0401103041 4440",
        'v' => "042044",
        'w' => "0410233044",
        'x' => "0044 0440",
        'y' => "v0603123243 4641301001",
        'z' => "04440040",
        '0' => "103041453616050110 1135",
        '1' => "152620 1030",
        '2' => "05163645440040",
        '3' => "05163645443323 334241301001",
        '4' => "30360242",
        '5' => "460603334241301001",
        '6' => "4536160501103041423303",
        '7' => "064610",
        '8' => "1333444536160504133342413010010213",
        '9' => "0110304145361605041343",
        '-' => "0333",
        '+' => "0343 2125",
        '_' => "0040",
        '.' => "2021",
        ',' => "2110",
        ':' => "2122 2425",
        ';' => "2110 2425",
        '/' => "0046",
        '\\' => "0640",
        '(' => "36242230",
        ')' => "16242210",
        '[' => "36161030",
        ']' => "16363010",
        '{' => "36252413222130",
        '}' => "16252433222110",
        '<' => "440340",
        '>' => "044300",
        '=' => "0242 0444",
        '*' => "0145 0541 2125",
        '#' => "1016 3036 0242 0444",
        '$' => "453616050413334241301001 2620",
        '%' => "0046 05151405 31414030",
        '&' => "4013152635240201103042",
        '!' => "2622 2120",
        '?' => "05163645442322 2120",
        '\'' => "2624",
        '"' => "1614 3634",
        '@' => "32121434324245361605011030",
        '^' => "042644",
        '|' => "2620",
        '~' => "02133243",
        '`' => "1625",
        'µ' => "0004 01103041 4440",
        'Ω' => "001001040516364544313040",
        '°' => "1526352415",
        ' ' => "",
        _ => "0006464000",
    }
}

fn strokes_of(c: char) -> Vec<Vec<Pt>> {
    let g = glyph(c);
    // A leading "v" drops the letter two units, for tails below the line.
    let drop = if g.starts_with('v') { 2.0 } else { 0.0 };
    g.split(' ')
        .filter_map(|run| {
            let d: Vec<f64> = run.bytes().filter(|b| b.is_ascii_digit()).map(|b| (b - b'0') as f64).collect();
            if d.len() < 4 {
                return None;
            }
            Some(d.chunks_exact(2).map(|p| (p[0], p[1] - drop)).collect())
        })
        .collect()
}

/// World polylines for a block of text. `align` is e.g. "bottom-left";
/// `distance` is the line spacing in percent of the text size.
pub fn layout(text: &str, size: f64, align: &str, place: Place, distance: f64) -> Vec<Vec<Pt>> {
    let mut place = place;
    let (mut v, mut h) = match align {
        "center" => ("center", "center"),
        a => a.split_once('-').unwrap_or(("bottom", "left")),
    };
    // Text is never shown upside down unless it is marked "spin".
    if !place.rot.spin {
        let a = place.rot.angle.rem_euclid(360.0);
        if a > 90.0 && a <= 270.0 {
            place.rot = Rot { angle: a - 180.0, ..place.rot };
            v = match v {
                "top" => "bottom",
                "bottom" => "top",
                o => o,
            };
            h = match h {
                "left" => "right",
                "right" => "left",
                o => o,
            };
        }
    }
    let unit = size / 6.0;
    let lines: Vec<&str> = text.split('\n').collect();
    let pitch = size * (1.0 + distance / 100.0);
    let block = size + pitch * (lines.len() as f64 - 1.0);
    let top = match v {
        "top" => 0.0,
        "center" => block / 2.0,
        _ => block,
    };
    let mut out = vec![];
    for (n, line) in lines.iter().enumerate() {
        let count = line.chars().count() as f64;
        let width = if count > 0.0 { count * 5.5 * unit - 1.5 * unit } else { 0.0 };
        let x0 = match h {
            "right" => -width,
            "center" => -width / 2.0,
            _ => 0.0,
        };
        let y0 = top - size - pitch * n as f64;
        for (i, c) in line.chars().enumerate() {
            let cx = x0 + i as f64 * 5.5 * unit;
            for s in strokes_of(c) {
                out.push(s.iter().map(|p| place.pt((cx + p.0 * unit, y0 + p.1 * unit))).collect());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stroke_is_whole() {
        for c in (' '..='~').chain(['µ', 'Ω', '°']) {
            for run in glyph(c).split(' ') {
                let digits = run.bytes().filter(|b| b.is_ascii_digit()).count();
                // A lone pair or an odd count means a leg of the letter is lost.
                assert!(digits % 2 == 0 && digits != 2, "{c:?}: {run:?}");
            }
        }
    }
}
