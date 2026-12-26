//! Points, placements and the one shape kind used for hit tests, checks and
//! export: a convex outline grown by a radius.

pub type Pt = (f64, f64);

pub fn add(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}
pub fn sub(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}
pub fn dist(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
pub fn same(a: Pt, b: Pt) -> bool {
    (a.0 - b.0).abs() < 0.0006 && (a.1 - b.1).abs() < 0.0006
}
pub fn key(p: Pt) -> (i64, i64) {
    // The offset keeps everyday values such as 0.0005 away from a rounding edge.
    ((p.0 * 1000.0 + 0.3713).floor() as i64, (p.1 * 1000.0 + 0.3713).floor() as i64)
}

/// A rotation value such as "R90", "MR270" or "SR0": turn counterclockwise,
/// then mirror about the vertical axis.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rot {
    pub angle: f64,
    pub mirror: bool,
    pub spin: bool,
}

impl Rot {
    pub fn parse(s: &str) -> Rot {
        let mut r = Rot::default();
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            match c {
                'M' => r.mirror = true,
                'S' => r.spin = true,
                'R' => {}
                _ => break,
            }
            rest = &rest[1..];
        }
        r.angle = rest.parse().unwrap_or(0.0);
        r
    }
    pub fn text(&self) -> String {
        format!(
            "{}{}R{}",
            if self.spin { "S" } else { "" },
            if self.mirror { "M" } else { "" },
            crate::xml::num(self.angle.rem_euclid(360.0))
        )
    }
    pub fn apply(&self, p: Pt) -> Pt {
        let q = rotate(p, self.angle);
        if self.mirror {
            (-q.0, q.1)
        } else {
            q
        }
    }
}

pub fn rotate(p: Pt, deg: f64) -> Pt {
    let d = deg.rem_euclid(360.0);
    if d == 0.0 {
        p
    } else if d == 90.0 {
        (-p.1, p.0)
    } else if d == 180.0 {
        (-p.0, -p.1)
    } else if d == 270.0 {
        (p.1, -p.0)
    } else {
        let (s, c) = d.to_radians().sin_cos();
        (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
    }
}

/// Where something sits: an origin plus a rotation value.
#[derive(Debug, Clone, Copy, Default)]
pub struct Place {
    pub at: Pt,
    pub rot: Rot,
}

impl Place {
    pub fn new(x: f64, y: f64, rot: &str) -> Place {
        Place { at: (x, y), rot: Rot::parse(rot) }
    }
    pub fn pt(&self, p: Pt) -> Pt {
        add(self.at, self.rot.apply(p))
    }
    /// The placement of something drawn inside this one.
    pub fn then(&self, x: f64, y: f64, inner: Rot) -> Place {
        let angle = if inner.mirror { inner.angle - self.rot.angle } else { self.rot.angle + inner.angle };
        Place {
            at: self.pt((x, y)),
            rot: Rot {
                angle: angle.rem_euclid(360.0),
                mirror: self.rot.mirror ^ inner.mirror,
                spin: self.rot.spin || inner.spin,
            },
        }
    }
}

/// Points along a wire whose `curve` is the swept angle in degrees.
pub fn arc_points(a: Pt, b: Pt, curve: f64) -> Vec<Pt> {
    if curve.abs() < 0.01 || dist(a, b) < 1e-9 {
        return vec![a, b];
    }
    let sweep = curve.to_radians();
    let chord = dist(a, b);
    let r = chord / (2.0 * (sweep.abs() / 2.0).sin());
    let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let h = r * (sweep.abs() / 2.0).cos();
    let n = (-(b.1 - a.1) / chord, (b.0 - a.0) / chord);
    let s = if curve > 0.0 { 1.0 } else { -1.0 };
    let c = (mid.0 + n.0 * h * s, mid.1 + n.1 * h * s);
    let start = (a.1 - c.1).atan2(a.0 - c.0);
    let rad = dist(a, c);
    let steps = ((curve.abs() / 7.5).ceil() as usize).max(2);
    let mut out: Vec<Pt> = (0..=steps)
        .map(|i| {
            let t = start + sweep * i as f64 / steps as f64;
            (c.0 + rad * t.cos(), c.1 + rad * t.sin())
        })
        .collect();
    out[0] = a;
    *out.last_mut().unwrap() = b;
    out
}

pub fn circle_points(c: Pt, r: f64, n: usize) -> Vec<Pt> {
    (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            (c.0 + r * t.cos(), c.1 + r * t.sin())
        })
        .collect()
}

pub fn seg_point(a: Pt, b: Pt, p: Pt) -> f64 {
    let d = sub(b, a);
    let l = d.0 * d.0 + d.1 * d.1;
    let t = if l < 1e-18 { 0.0 } else { (((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / l).clamp(0.0, 1.0) };
    dist(p, (a.0 + d.0 * t, a.1 + d.1 * t))
}

fn cross(o: Pt, a: Pt, b: Pt) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn segs_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let d1 = cross(c, d, a);
    let d2 = cross(c, d, b);
    let d3 = cross(a, b, c);
    let d4 = cross(a, b, d);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Even-odd rule, for any polygon.
pub fn inside(poly: &[Pt], p: Pt) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
        j = i;
    }
    c
}

/// A convex outline (one point, a segment or a polygon) grown by `r`.
#[derive(Debug, Clone)]
pub struct Shape {
    pub pts: Vec<Pt>,
    pub r: f64,
}

impl Shape {
    pub fn disc(c: Pt, d: f64) -> Shape {
        Shape { pts: vec![c], r: d / 2.0 }
    }
    pub fn capsule(a: Pt, b: Pt, w: f64) -> Shape {
        Shape { pts: vec![a, b], r: w / 2.0 }
    }
    fn edges(&self) -> impl Iterator<Item = (Pt, Pt)> + '_ {
        let n = self.pts.len();
        let count = match n {
            0 => 0,
            1 | 2 => 1,
            _ => n,
        };
        (0..count).map(move |i| (self.pts[i], self.pts[(i + 1) % n]))
    }
    pub fn bbox(&self) -> (f64, f64, f64, f64) {
        let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in &self.pts {
            b = (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1));
        }
        (b.0 - self.r, b.1 - self.r, b.2 + self.r, b.3 + self.r)
    }
    pub fn point_dist(&self, p: Pt) -> f64 {
        if self.pts.len() > 2 && inside(&self.pts, p) {
            return 0.0;
        }
        let d = self.edges().map(|(a, b)| seg_point(a, b, p)).fold(f64::MAX, f64::min);
        (d - self.r).max(0.0)
    }
    /// Gap between two shapes; zero when they touch or overlap.
    pub fn gap(&self, o: &Shape) -> f64 {
        if o.pts.len() > 2 && self.pts.iter().any(|p| inside(&o.pts, *p)) {
            return 0.0;
        }
        if self.pts.len() > 2 && o.pts.iter().any(|p| inside(&self.pts, *p)) {
            return 0.0;
        }
        let mut best = f64::MAX;
        for (a, b) in self.edges() {
            for (c, d) in o.edges() {
                if segs_cross(a, b, c, d) {
                    return 0.0;
                }
                best = best
                    .min(seg_point(a, b, c))
                    .min(seg_point(a, b, d))
                    .min(seg_point(c, d, a))
                    .min(seg_point(c, d, b));
            }
        }
        (best - self.r - o.r).max(0.0)
    }
}
