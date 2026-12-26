//! A small XML tree that keeps everything a design file holds, so that saving
//! never drops settings this app does not understand.

use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn new_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone)]
pub struct Node {
    pub id: u64,
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
}

/// Order the file format requires for the children of each container.
fn child_order(tag: &str) -> &'static [&'static str] {
    match tag {
        "drawing" => &["settings", "grid", "filters", "layers", "library", "schematic", "board"],
        "library" => &["description", "packages", "packages3d", "symbols", "devicesets"],
        "schematic" => &[
            "description", "libraries", "attributes", "variantdefs", "classes", "modules", "groups",
            "parts", "sheets", "errors",
        ],
        "board" => &[
            "description", "fusionsync", "fusionteam", "plain", "libraries", "attributes",
            "variantdefs", "classes", "designrules", "autorouter", "groups", "elements", "signals",
            "mfgpreviewcolors", "errors",
        ],
        "sheet" => &["description", "plain", "moduleinsts", "instances", "busses", "nets"],
        "deviceset" => &["description", "gates", "devices", "spice"],
        "device" => &["connects", "package3dinstances", "technologies"],
        _ => &[],
    }
}

pub fn num(v: f64) -> String {
    let v = (v * 1_000_000.0).round() / 1_000_000.0;
    if v == 0.0 {
        return "0".into();
    }
    let s = format!("{:.6}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Node {
    pub fn new(tag: &str) -> Node {
        Node { id: new_id(), tag: tag.to_string(), attrs: vec![], children: vec![], text: String::new() }
    }
    pub fn with(mut self, k: &str, v: impl ToString) -> Node {
        self.set(k, v);
        self
    }
    pub fn withf(mut self, k: &str, v: f64) -> Node {
        self.set(k, num(v));
        self
    }
    pub fn child_node(mut self, c: Node) -> Node {
        self.children.push(c);
        self
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
    pub fn s(&self, k: &str) -> &str {
        self.get(k).unwrap_or("")
    }
    pub fn f(&self, k: &str) -> f64 {
        self.get(k).and_then(|v| v.parse().ok()).unwrap_or(0.0)
    }
    pub fn fd(&self, k: &str, d: f64) -> f64 {
        self.get(k).and_then(|v| v.parse().ok()).unwrap_or(d)
    }
    pub fn i(&self, k: &str) -> i64 {
        self.get(k).and_then(|v| v.parse().ok()).unwrap_or(0)
    }
    pub fn set(&mut self, k: &str, v: impl ToString) {
        let v = v.to_string();
        if let Some(a) = self.attrs.iter_mut().find(|a| a.0 == k) {
            a.1 = v;
        } else {
            self.attrs.push((k.to_string(), v));
        }
    }
    pub fn setf(&mut self, k: &str, v: f64) {
        self.set(k, num(v));
    }
    pub fn child(&self, tag: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.tag == tag)
    }
    pub fn child_mut(&mut self, tag: &str) -> Option<&mut Node> {
        self.children.iter_mut().find(|c| c.tag == tag)
    }
    /// The child with this tag, created at the position the format requires.
    pub fn ensure(&mut self, tag: &str) -> &mut Node {
        if let Some(i) = self.children.iter().position(|c| c.tag == tag) {
            return &mut self.children[i];
        }
        let order = child_order(&self.tag);
        let rank = |t: &str| order.iter().position(|o| *o == t).unwrap_or(usize::MAX);
        let mine = rank(tag);
        let at = self
            .children
            .iter()
            .position(|c| rank(&c.tag) > mine)
            .unwrap_or(self.children.len());
        self.children.insert(at, Node::new(tag));
        &mut self.children[at]
    }
    /// Children of the named container child, e.g. `list("parts")`.
    pub fn list(&self, container: &str) -> &[Node] {
        self.child(container).map(|c| c.children.as_slice()).unwrap_or(&[])
    }
    pub fn named(&self, container: &str, name: &str) -> Option<&Node> {
        self.list(container).iter().find(|c| c.s("name") == name)
    }
    pub fn find(&self, id: u64) -> Option<&Node> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }
    pub fn find_mut(&mut self, id: u64) -> Option<&mut Node> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| c.find_mut(id))
    }
    pub fn parent_of(&self, id: u64) -> Option<&Node> {
        if self.children.iter().any(|c| c.id == id) {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.parent_of(id))
    }
    pub fn remove(&mut self, id: u64) -> bool {
        if let Some(i) = self.children.iter().position(|c| c.id == id) {
            self.children.remove(i);
            return true;
        }
        self.children.iter_mut().any(|c| c.remove(id))
    }
    pub fn renew_ids(&mut self) {
        self.id = new_id();
        for c in &mut self.children {
            c.renew_ids();
        }
    }

    pub fn parse(src: &str) -> Result<Node, String> {
        let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
        let doc = roxmltree::Document::parse_with_options(src, opt).map_err(|e| e.to_string())?;
        Ok(Node::from_rox(doc.root_element()))
    }

    fn from_rox(n: roxmltree::Node) -> Node {
        let mut out = Node::new(n.tag_name().name());
        for a in n.attributes() {
            out.attrs.push((a.name().to_string(), a.value().to_string()));
        }
        for c in n.children() {
            if c.is_element() {
                out.children.push(Node::from_rox(c));
            }
        }
        if out.children.is_empty() {
            out.text = n.text().unwrap_or("").to_string();
        }
        out
    }

    fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.tag);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            escape(v, true, out);
            out.push('"');
        }
        if self.children.is_empty() && self.text.is_empty() {
            out.push_str("/>\n");
            return;
        }
        out.push('>');
        if self.children.is_empty() {
            escape(&self.text, false, out);
        } else {
            out.push('\n');
            for c in &self.children {
                c.write(out);
            }
        }
        out.push_str("</");
        out.push_str(&self.tag);
        out.push_str(">\n");
    }

    pub fn to_document(&self) -> String {
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE eagle SYSTEM \"eagle.dtd\">\n");
        self.write(&mut s);
        s
    }
}

fn escape(v: &str, attr: bool, out: &mut String) {
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\n' if attr => out.push_str("&#10;"),
            _ => out.push(c),
        }
    }
}
