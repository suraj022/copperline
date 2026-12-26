//! STEP (ISO 10303-21, AP214) export: every prism as a closed solid, with round
//! holes as true cylinders, named after its part and coloured.

use crate::geom::*;
use crate::region::{self, Corner};
use crate::three::Solid;
use std::fmt::Write;

#[derive(Default)]
struct File {
    data: String,
    next: usize,
    /// Directions and vectors already written, to be shared: most sides of a
    /// board's copper run the same few ways.
    shared: std::collections::HashMap<String, usize>,
}

impl File {
    fn once(&mut self, entity: String) -> usize {
        if let Some(&id) = self.shared.get(&entity) {
            return id;
        }
        let id = self.add(&entity);
        self.shared.insert(entity, id);
        id
    }
    fn vector(&mut self, d: [f64; 3]) -> usize {
        let direction = self.direction(d);
        self.once(format!("VECTOR('',#{direction},1.0)"))
    }
    fn add(&mut self, entity: impl AsRef<str>) -> usize {
        self.next += 1;
        let _ = writeln!(self.data, "#{}={};", self.next, entity.as_ref());
        self.next
    }
    fn point(&mut self, p: [f64; 3]) -> usize {
        self.add(format!("CARTESIAN_POINT('',({},{},{}))", real(p[0]), real(p[1]), real(p[2])))
    }
    fn direction(&mut self, d: [f64; 3]) -> usize {
        self.once(format!("DIRECTION('',({},{},{}))", real(d[0]), real(d[1]), real(d[2])))
    }
    fn placement(&mut self, at: [f64; 3], normal: [f64; 3], along: [f64; 3]) -> usize {
        let (p, n, a) = (self.point(at), self.direction(normal), self.direction(along));
        self.add(format!("AXIS2_PLACEMENT_3D('',#{p},#{n},#{a})"))
    }
}

fn real(v: f64) -> String {
    format!("{:.5}", if v.abs() < 5e-6 { 0.0 } else { v })
}

fn text(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() && c != '\\' { c } else { '_' }).collect::<String>().replace('\'', "''")
}

fn refs(ids: &[usize]) -> String {
    ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")
}

fn colour(kind: &str) -> [f64; 3] {
    match kind {
        "board" => [0.05, 0.35, 0.15],
        "chip" => [0.12, 0.13, 0.14],
        "resistor" => [0.08, 0.08, 0.09],
        "capacitor" => [0.66, 0.52, 0.32],
        "electrolytic" => [0.18, 0.29, 0.47],
        "led" => [0.78, 0.2, 0.2],
        "connector" => [0.22, 0.23, 0.26],
        "inductor" => [0.3, 0.3, 0.3],
        "metal" => [0.72, 0.74, 0.78],
        "plating" => [0.8, 0.64, 0.22],
        _ => [0.38, 0.4, 0.43],
    }
}

/// An edge between two vertices, as a straight line.
fn edge(f: &mut File, a: (usize, [f64; 3]), b: (usize, [f64; 3])) -> usize {
    let d = [b.1[0] - a.1[0], b.1[1] - a.1[1], b.1[2] - a.1[2]];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
    let from = f.point(a.1);
    let vector = f.vector([d[0] / length, d[1] / length, d[2] / length]);
    let line = f.add(format!("LINE('',#{from},#{vector})"));
    f.add(format!("EDGE_CURVE('',#{},#{},#{line},.T.)", a.0, b.0))
}

/// A loop of edges, each taken forwards or backwards.
fn ring_of(f: &mut File, edges: &[(usize, bool)]) -> usize {
    let oriented: Vec<usize> = edges
        .iter()
        .map(|&(e, forward)| f.add(format!("ORIENTED_EDGE('',*,*,#{e},.{}.)", if forward { "T" } else { "F" })))
        .collect();
    f.add(format!("EDGE_LOOP('',({}))", refs(&oriented)))
}

fn face(f: &mut File, loops: &[usize], at: [f64; 3], normal: [f64; 3], along: [f64; 3]) -> usize {
    let bounds: Vec<usize> = loops
        .iter()
        .enumerate()
        .map(|(i, l)| f.add(format!("{}('',#{l},.T.)", if i == 0 { "FACE_OUTER_BOUND" } else { "FACE_BOUND" })))
        .collect();
    let placement = f.placement(at, normal, along);
    let plane = f.add(format!("PLANE('',#{placement})"));
    f.add(format!("ADVANCED_FACE('',({}),#{plane},.T.)", refs(&bounds)))
}

/// The side from one corner to the next: straight, or a clockwise arc, which
/// is an anticlockwise circle run backwards. Says which way round the edge
/// goes from the first corner to the second.
fn side(f: &mut File, corner: &Corner, a: (usize, [f64; 3]), b: (usize, [f64; 3])) -> (usize, bool) {
    let Some((c, r)) = corner.bend else { return (edge(f, a, b), true) };
    let placement = f.placement([c.0, c.1, a.1[2]], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let circle = f.add(format!("CIRCLE('',#{placement},{})", real(r)));
    (f.add(format!("EDGE_CURVE('',#{},#{},#{circle},.T.)", b.0, a.0)), false)
}

/// One closed solid; every edge is shared by exactly the two faces it joins.
/// Also returns the walls of its plated holes.
fn solid(f: &mut File, s: &Solid) -> (usize, Vec<usize>) {
    let (mut faces, mut top, mut bottom, mut plated) = (vec![], vec![], vec![], vec![]);
    for ring in &s.rings {
        let n = ring.len();
        let corner = |f: &mut File, p: Pt, z: f64| {
            let at = [p.0, p.1, z];
            let point = f.point(at);
            (f.add(format!("VERTEX_POINT('',#{point})")), at)
        };
        let low: Vec<_> = ring.iter().map(|k| corner(f, k.at, s.z0)).collect();
        let high: Vec<_> = ring.iter().map(|k| corner(f, k.at, s.z1)).collect();
        let under: Vec<_> = (0..n).map(|i| side(f, &ring[i], low[i], low[(i + 1) % n])).collect();
        let over: Vec<_> = (0..n).map(|i| side(f, &ring[i], high[i], high[(i + 1) % n])).collect();
        let upright: Vec<usize> = (0..n).map(|i| edge(f, low[i], high[i])).collect();
        for i in 0..n {
            let j = (i + 1) % n;
            let wall = ring_of(f, &[under[i], (upright[j], true), (over[i].0, !over[i].1), (upright[i], false)]);
            let made = match ring[i].bend {
                None => {
                    let (a, b) = (ring[i].at, ring[j].at);
                    let l = dist(a, b).max(1e-9);
                    let along = [(b.0 - a.0) / l, (b.1 - a.1) / l, 0.0];
                    // To the right of an anticlockwise edge is outwards.
                    face(f, &[wall], low[i].1, [along[1], -along[0], 0.0], along)
                }
                Some((c, r)) => {
                    let bound = f.add(format!("FACE_OUTER_BOUND('',#{wall},.T.)"));
                    let placement = f.placement([c.0, c.1, s.z0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
                    let cylinder = f.add(format!("CYLINDRICAL_SURFACE('',#{placement},{})", real(r)));
                    // The material is outside the cylinder: it faces inwards.
                    f.add(format!("ADVANCED_FACE('',(#{bound}),#{cylinder},.F.)"))
                }
            };
            if ring[i].kind == region::PLATED {
                plated.push(made);
            }
            faces.push(made);
        }
        top.push(ring_of(f, &over));
        bottom.push(ring_of(f, &under.iter().rev().map(|&(e, forward)| (e, !forward)).collect::<Vec<_>>()));
    }
    let first = s.rings[0][0].at;
    faces.push(face(f, &top, [first.0, first.1, s.z1], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]));
    faces.push(face(f, &bottom, [first.0, first.1, s.z0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]));
    let shell = f.add(format!("CLOSED_SHELL('',({}))", refs(&faces)));
    (f.add(format!("MANIFOLD_SOLID_BREP('{}',#{shell})", text(&s.name))), plated)
}

/// A solid of no height: one flat face, in a shell of its own, facing away from
/// the board it lies on. Returns the shell and the face.
fn sheet(f: &mut File, s: &Solid) -> (usize, usize) {
    let down = s.z0 < 0.0;
    let loops: Vec<usize> = s
        .rings
        .iter()
        .map(|ring| {
            let corners: Vec<_> = ring
                .iter()
                .map(|k| {
                    let at = [k.at.0, k.at.1, s.z0];
                    let point = f.point(at);
                    (f.add(format!("VERTEX_POINT('',#{point})")), at)
                })
                .collect();
            let n = corners.len();
            let mut sides: Vec<_> = (0..n).map(|i| (edge(f, corners[i], corners[(i + 1) % n]), true)).collect();
            // Seen from underneath the ring runs the other way.
            if down {
                sides = sides.into_iter().rev().map(|(e, _)| (e, false)).collect();
            }
            ring_of(f, &sides)
        })
        .collect();
    let first = s.rings[0][0].at;
    let made = face(f, &loops, [first.0, first.1, s.z0], [0.0, 0.0, if down { -1.0 } else { 1.0 }], [1.0, 0.0, 0.0]);
    (f.add(format!("OPEN_SHELL('',(#{made}))")), made)
}

/// Gives a solid or a face its colour.
fn style(f: &mut File, paint: &[(&str, [f64; 3])], kind: &str, item: usize) -> usize {
    let c = paint.iter().find(|p| p.0 == kind).map_or_else(|| colour(kind), |p| p.1);
    let rgb = f.add(format!("COLOUR_RGB('',{},{},{})", real(c[0]), real(c[1]), real(c[2])));
    let fill = f.add(format!("FILL_AREA_STYLE_COLOUR('',#{rgb})"));
    let area = f.add(format!("FILL_AREA_STYLE('',(#{fill}))"));
    let surface = f.add(format!("SURFACE_STYLE_FILL_AREA(#{area})"));
    let side = f.add(format!("SURFACE_SIDE_STYLE('',(#{surface}))"));
    let usage = f.add(format!("SURFACE_STYLE_USAGE(.BOTH.,#{side})"));
    let style = f.add(format!("PRESENTATION_STYLE_ASSIGNMENT((#{usage}))"));
    f.add(format!("STYLED_ITEM('color',(#{style}),#{item})"))
}

/// A downloaded model standing somewhere on the board. `z` and `x` are the
/// directions its own upward and rightward axes point.
pub struct Placed<'a> {
    pub name: String,
    pub key: String,
    pub text: &'a str,
    pub at: [f64; 3],
    pub z: [f64; 3],
    pub x: [f64; 3],
}

/// The entities of a STEP file's data section.
fn entities(text: &str) -> Vec<(usize, String)> {
    let Some(from) = text.find("DATA;") else { return vec![] };
    let mut out = vec![];
    let (mut current, mut quoted, mut comment) = (String::new(), false, false);
    let mut chars = text[from + 5..].chars().peekable();
    while let Some(c) = chars.next() {
        if comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                comment = false;
            }
        } else if quoted {
            current.push(c);
            quoted = c != '\'';
        } else if c == '/' && chars.peek() == Some(&'*') {
            comment = true;
        } else if c == ';' {
            if current.trim() == "ENDSEC" {
                break;
            }
            if let Some((id, body)) = current.trim().strip_prefix('#').and_then(|e| e.split_once('=')) {
                if let Ok(id) = id.trim().parse() {
                    out.push((id, body.trim().to_string()));
                }
            }
            current.clear();
        } else {
            quoted = c == '\'';
            current.push(c);
        }
    }
    out
}

/// The body with every reference outside text raised by `by`, and the
/// references themselves in order.
fn shifted(body: &str, by: usize) -> (String, Vec<usize>) {
    let (mut out, mut refs, mut quoted) = (String::new(), vec![], false);
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\'' {
            quoted = !quoted;
        } else if c == '#' && !quoted {
            let mut n = 0;
            while let Some(d) = chars.peek().and_then(|d| d.to_digit(10)) {
                n = n * 10 + d as usize;
                chars.next();
            }
            refs.push(n + by);
            out.push_str(&(n + by).to_string());
        }
    }
    (out, refs)
}

/// Copies a model's entities into the file and returns its top product
/// definition and that product's shape.
fn include(f: &mut File, text: &str) -> Option<(usize, usize)> {
    let by = f.next;
    let found: Vec<(usize, String, Vec<usize>)> = entities(text)
        .into_iter()
        .map(|(id, body)| {
            let (body, refs) = shifted(&body, by);
            (id + by, body, refs)
        })
        .collect();
    let kind = |id: usize| found.iter().find(|e| e.0 == id).map(|e| e.1.split('(').next().unwrap_or("").trim().to_string());
    let children: Vec<usize> = found
        .iter()
        .filter(|e| e.1.starts_with("NEXT_ASSEMBLY_USAGE_OCCURRENCE"))
        .filter_map(|e| e.2.get(1).copied())
        .collect();
    let top = found.iter().filter(|e| e.1.starts_with("SHAPE_DEFINITION_REPRESENTATION")).find_map(|e| {
        let (shape, representation) = (*e.2.first()?, *e.2.get(1)?);
        let definition = *found.iter().find(|x| x.0 == shape)?.2.first()?;
        (kind(definition)?.starts_with("PRODUCT_DEFINITION") && !children.contains(&definition)).then_some((definition, representation))
    })?;
    for (id, body, _) in &found {
        let _ = writeln!(f.data, "#{id}={body};");
        f.next = f.next.max(*id);
    }
    Some(top)
}

/// Whether a model file can be merged into an assembly.
pub fn usable(text: &str) -> bool {
    include(&mut File::default(), text).is_some()
}

/// A product with its definition and shape; returns the definition.
fn product(f: &mut File, app: usize, name: &str, representation: usize) -> usize {
    let context = f.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let product = f.add(format!("PRODUCT('{name}','{name}','',(#{context}))"));
    let formation = f.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let stage = f.add(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
    let definition = f.add(format!("PRODUCT_DEFINITION('design','',#{formation},#{stage})"));
    let shape = f.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
    f.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"));
    definition
}

/// Puts one component into the assembly: `from` in the child's own space is
/// carried onto `to` in the assembly's.
#[allow(clippy::too_many_arguments)]
fn component(f: &mut File, name: &str, parent: (usize, usize), child: (usize, usize), from: usize, to: usize) {
    let usage = f.add(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('{name}','{name}','',#{},#{},$)", parent.0, child.0));
    let shape = f.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{usage})"));
    let transform = f.add(format!("ITEM_DEFINED_TRANSFORMATION('','',#{from},#{to})"));
    let relation = f.add(format!(
        "(REPRESENTATION_RELATIONSHIP('','',#{},#{})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{transform})SHAPE_REPRESENTATION_RELATIONSHIP())",
        child.1, parent.1
    ));
    f.add(format!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{relation},#{shape})"));
}

/// `paint` gives the colour of some kinds of solid; the rest have their own.
/// Those of no height are flat faces, one component for each of their names.
pub fn write(name: &str, solids: &[Solid], models: &[Placed], paint: &[(&str, [f64; 3])]) -> String {
    let mut f = File::default();
    let name = text(name);
    let app = f.add("APPLICATION_CONTEXT('automotive design')");
    f.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"));
    let length = f.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let angle = f.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let steradian = f.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
    let fuzz = f.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.001),#{length},'distance_accuracy_value','')"));
    let space = f.add(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{fuzz}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle},#{steradian}))REPRESENTATION_CONTEXT('',''))"
    ));
    let origin = f.placement([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);

    let (mut items, mut styles) = (vec![origin], vec![]);
    let flat = |s: &&Solid| s.z1 == s.z0;
    for s in solids.iter().filter(|s| !flat(s)) {
        let (body, plated) = solid(&mut f, s);
        items.push(body);
        styles.push(style(&mut f, paint, s.kind, body));
        for wall in plated {
            styles.push(style(&mut f, paint, "plating", wall));
        }
    }
    let representation = f.add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('{name}',({}),#{space})", refs(&items)));
    let mut sheets: Vec<(&str, Vec<usize>)> = vec![];
    for s in solids.iter().filter(flat) {
        let (shell, made) = sheet(&mut f, s);
        styles.push(style(&mut f, paint, s.kind, made));
        match sheets.iter_mut().find(|found| found.0 == s.name) {
            Some(found) => found.1.push(shell),
            None => sheets.push((&s.name, vec![shell])),
        }
    }
    if models.is_empty() && sheets.is_empty() {
        product(&mut f, app, &name, representation);
    } else {
        // An assembly: the board (with any plain blocks), its copper and each
        // model.
        let top = f.placement([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let whole = f.add(format!("SHAPE_REPRESENTATION('{name}',(#{top}),#{space})"));
        let assembly = (product(&mut f, app, &name, whole), whole);
        let board = (product(&mut f, app, &format!("{name} board"), representation), representation);
        component(&mut f, "board", assembly, board, origin, top);
        for (called, shells) in &sheets {
            let called = text(called);
            let zero = f.placement([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
            let surfaces = f.add(format!("SHELL_BASED_SURFACE_MODEL('{called}',({}))", refs(shells)));
            let shape = f.add(format!("MANIFOLD_SURFACE_SHAPE_REPRESENTATION('{called}',(#{zero},#{surfaces}),#{space})"));
            let part = (product(&mut f, app, &called, shape), shape);
            component(&mut f, &called, assembly, part, zero, top);
        }
        // Each different model is included once and placed as often as used.
        let mut included: Vec<(&str, Option<((usize, usize), usize)>)> = vec![];
        for m in models {
            let known = match included.iter().find(|i| i.0 == m.key) {
                Some(i) => i.1,
                None => {
                    let made = include(&mut f, m.text).map(|child| {
                        // The model's own origin, in its own units.
                        let zero = f.placement([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
                        (child, zero)
                    });
                    included.push((&m.key, made));
                    made
                }
            };
            let Some((child, zero)) = known else { continue };
            let to = f.placement(m.at, m.z, m.x);
            component(&mut f, &text(&m.name), assembly, child, zero, to);
        }
    }
    f.add(format!("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),#{space})", refs(&styles)));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Circuit board'),'2;1');\nFILE_NAME('{name}.step','',(''),(''),'Copperline','Copperline','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        f.data
    )
}
