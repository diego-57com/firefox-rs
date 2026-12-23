//! Árvore de Frames do Gecko (`nsIFrame`) e Reflow.
//!
//! O Reflow transforma DOM + estilos computados numa árvore de frames com
//! geometria. Esta é a base para a DisplayList e para futuras melhorias
//! (flexbox, grid, fragmentação de linhas, incremental reflow).

use crate::dom::{Dom, NodeId, NodeKind};
use crate::layout::{LayoutBox, StyleMap, parse_length};
use crate::style::{self, Element, Stylesheet};

pub type FrameId = usize;

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub id: FrameId,
    pub node: Option<NodeId>,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub style: StyleMap,
    pub text: Option<String>,
    pub children: Vec<FrameId>,
}

#[derive(Debug, Clone)]
pub struct FrameTree {
    pub frames: Vec<Frame>,
    pub root: FrameId,
}

impl FrameTree {
    pub fn frame(&self, id: FrameId) -> &Frame {
        &self.frames[id]
    }

    pub fn find_by_name(&self, name: &str) -> Option<&Frame> {
        self.frames.iter().find(|f| f.name == name)
    }

    /// Converte para `LayoutBox` para reutilizar a display list existente.
    pub fn to_layout_box(&self, id: FrameId) -> LayoutBox {
        let f = &self.frames[id];
        LayoutBox {
            name: f.name.clone(),
            x: f.x,
            y: f.y,
            width: f.width,
            height: f.height,
            style: f.style.clone(),
            text: f.text.clone(),
            children: f.children.iter().map(|&c| self.to_layout_box(c)).collect(),
        }
    }

    pub fn dump(&self, out: &mut String) {
        fn walk(tree: &FrameTree, id: FrameId, depth: usize, out: &mut String) {
            let f = tree.frame(id);
            out.push_str(&"  ".repeat(depth));
            out.push_str(&format!(
                "{} @ ({:.0}, {:.0}) {:.0}x{:.0}\n",
                f.name, f.x, f.y, f.width, f.height
            ));
            for &c in &f.children {
                walk(tree, c, depth + 1, out);
            }
        }
        walk(self, self.root, 0, out);
    }

    /// Constrói a árvore de frames fazendo reflow de todo o documento.
    pub fn reflow(dom: &Dom, sheet: &Stylesheet, viewport: f32) -> Self {
        let mut tree = FrameTree {
            frames: Vec::new(),
            root: 0,
        };
        let root = tree.build(dom, sheet, dom.root(), &StyleMap::new(), 0.0, 0.0, viewport, 16.0, None, viewport);
        tree.root = root;
        tree
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        &mut self,
        dom: &Dom,
        sheet: &Stylesheet,
        node: NodeId,
        parent_style: &StyleMap,
        x: f32,
        y: f32,
        width: f32,
        parent_font: f32,
        prev_sibling: Option<Element<'_>>,
        viewport: f32,
    ) -> FrameId {
        let id = self.frames.len();
        self.frames.push(Frame {
            id,
            node: Some(node),
            name: String::new(),
            x,
            y,
            width,
            height: 0.0,
            style: StyleMap::new(),
            text: None,
            children: Vec::new(),
        });

        match dom.kind(node) {
            NodeKind::Comment(_) => {
                self.frames[id].name = "#comment".into();
                return id;
            }
            NodeKind::Text(text) => {
                // Frames anónimos de texto herdam apenas propriedades de texto/pintura,
                // não background/border do elemento contentor.
                let mut text_style = StyleMap::new();
                for key in ["color", "font-size", "line-height", "font-family", "font-weight"] {
                    if let Some(v) = parent_style.get(key) {
                        text_style.insert(key.to_string(), v.clone());
                    }
                }
                let font = parent_style
                    .get("font-size")
                    .and_then(|v| parse_length(v, parent_font, parent_font))
                    .unwrap_or(parent_font)
                    .max(4.0);
                let line_height = parent_style
                    .get("line-height")
                    .and_then(|v| parse_length(v, font, font))
                    .unwrap_or(font * 1.4);
                let words: Vec<&str> = text.split_whitespace().collect();
                let mut cursor_x = x;
                let mut cursor_y = y;
                let mut line_w = 0.0;
                for word in words {
                    let w = crate::layout::approximate_text_width(word, font);
                    if line_w > 0.0 && line_w + w > width && width > 0.0 {
                        cursor_x = x;
                        cursor_y += line_height;
                        line_w = 0.0;
                    }
                    let fid = self.frames.len();
                    self.frames.push(Frame {
                        id: fid,
                        node: Some(node),
                        name: "#text".into(),
                        x: cursor_x,
                        y: cursor_y,
                        width: w,
                        height: line_height,
                        style: text_style.clone(),
                        text: Some(word.to_string()),
                        children: Vec::new(),
                    });
                    self.frames[id].children.push(fid);
                    cursor_x += w + font * 0.3;
                    line_w += w + font * 0.3;
                }
                let height = if cursor_y == y { line_height } else { cursor_y + line_height - y };
                self.frames[id].name = "#lines".into();
                self.frames[id].style = text_style;
                self.frames[id].x = x;
                self.frames[id].y = y;
                self.frames[id].width = width;
                self.frames[id].height = height;
                return id;
            }
            NodeKind::Document => self.frames[id].name = "#document".into(),
            NodeKind::Element { tag, .. } => self.frames[id].name = tag.clone(),
        }

        let (tag, attrs) = match dom.kind(node) {
            NodeKind::Element { tag, attrs } => (tag.as_str(), attrs),
            _ => {
                // Document: construir filhos sequencialmente
                let mut cursor = y;
                let children: Vec<NodeId> = dom.children(node).to_vec();
                for (i, &child) in children.iter().enumerate() {
                    let prev = if i > 0 { dom.tag(children[i - 1]) } else { None };
                    let prev_elem = prev.map(|t| Element {
                        tag: t,
                        attrs: dom.attrs(children[i - 1]).unwrap(),
                    });
                    let cf = self.build(dom, sheet, child, parent_style, x, cursor, width, parent_font, prev_elem, viewport);
                    let f = &self.frames[cf];
                    cursor = f.y + f.height;
                    self.frames[id].children.push(cf);
                }
                self.frames[id].height = cursor - y;
                return id;
            }
        };

        let chain_ids = dom.ancestor_chain(node);
        let chain: Vec<Element<'_>> = chain_ids
            .iter()
            .filter_map(|&n| match dom.kind(n) {
                NodeKind::Element { tag, attrs } => Some(Element { tag, attrs }),
                _ => None,
            })
            .collect();
        let style = style::compute_style(sheet, &chain, prev_sibling, Some(parent_style));

        if style.get("display").map(String::as_str) == Some("none")
            || matches!(tag, "head" | "title" | "meta" | "link" | "script" | "style")
        {
            self.frames[id].name = "#none".into();
            return id;
        }

        let font = style
            .get("font-size")
            .and_then(|v| parse_length(v, parent_font, parent_font))
            .unwrap_or(parent_font)
            .max(4.0);
        let basis = if width > 0.0 { width } else { viewport };
        let edge = |prop: &str| {
            let shorthand = style
                .get(prop)
                .and_then(|v| parse_length(v, basis, font))
                .unwrap_or(0.0);
            let side = |p: &str| {
                style
                    .get(p)
                    .and_then(|v| parse_length(v, basis, font))
                    .unwrap_or(shorthand)
            };
            (side(&format!("{prop}-top")), side(&format!("{prop}-right")),
             side(&format!("{prop}-bottom")), side(&format!("{prop}-left")))
        };
        let (mt, mr, _mb, ml) = edge("margin");
        let (pt, pr, pb, pl) = edge("padding");
        let (bt, br, bb, bl) = edge("border-width");

        let outer_x = x + ml;
        let outer_y = y + mt;
        let content_x = outer_x + bl + pl;
        let content_y = outer_y + bt + pt;
        let content_width = style
            .get("width")
            .and_then(|v| parse_length(v, basis, font))
            .unwrap_or_else(|| (basis - ml - mr - bl - br - pl - pr).max(0.0))
            .max(0.0);

        let child_nodes: Vec<NodeId> = dom.children(node).to_vec();
        let mut cursor = content_y;
        for (i, &child) in child_nodes.iter().enumerate() {
            let prev = if i > 0 {
                match dom.kind(child_nodes[i - 1]) {
                    NodeKind::Element { tag, attrs } => Some(Element { tag, attrs }),
                    _ => None,
                }
            } else {
                None
            };
            let cf = self.build(dom, sheet, child, &style, content_x, cursor, content_width, font, prev, viewport);
            let f = &self.frames[cf];
            cursor = f.y + f.height;
            self.frames[id].children.push(cf);
        }
        let _ = attrs;

        let explicit_h = style
            .get("height")
            .and_then(|v| parse_length(v, cursor - content_y, font));
        let height = explicit_h.unwrap_or(cursor - content_y) + pt + pb + bt + bb;
        let width_total = content_width + pl + pr + bl + br;
        let frame = &mut self.frames[id];
        frame.x = outer_x;
        frame.y = outer_y;
        frame.width = width_total;
        frame.height = height;
        frame.style = style;
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    #[test]
    fn reflow_produces_frame_geometry() {
        let dom = Dom::from_parser(&parser::parse("<div><p>Olá</p></div>"));
        let sheet = style::parse("div { width: 400px; padding: 10px; } p { height: 20px; }");
        let tree = FrameTree::reflow(&dom, &sheet, 800.0);
        let div = tree.find_by_name("div").unwrap();
        assert_eq!(div.width, 420.0);
        let p = tree.find_by_name("p").unwrap();
        assert_eq!(p.x, 10.0);
        assert_eq!(p.y, 10.0);
        assert_eq!(p.height, 20.0);
    }
}
