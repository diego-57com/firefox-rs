//! Árvore de Frames do Gecko (`nsIFrame`) e Reflow.
//!
//! Suporta: fluxo em bloco, fluxo inline com quebra de linha, flexbox
//! (`row`/`column`, `justify-content`, `align-items`, `gap`), box model,
//! `display: none` e herança de estilos. Base para DisplayList e pintura.

use crate::dom::{Dom, NodeId, NodeKind};
use crate::layout::{LayoutBox, StyleMap, approximate_text_width, parse_length};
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

#[derive(Debug, Clone, Copy, Default)]
struct Edges {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}

impl Edges {
    fn horizontal(&self) -> f32 {
        self.left + self.right
    }
    fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
}

fn edges_of(style: &StyleMap, prop: &str, basis: f32, font: f32) -> Edges {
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
    Edges {
        top: side(&format!("{prop}-top")),
        right: side(&format!("{prop}-right")),
        bottom: side(&format!("{prop}-bottom")),
        left: side(&format!("{prop}-left")),
    }
}

fn font_of(style: &StyleMap, parent: f32) -> f32 {
    style
        .get("font-size")
        .and_then(|v| parse_length(v, parent, parent))
        .unwrap_or(parent)
        .max(4.0)
}

fn is_inline(tag: &str, style: &StyleMap) -> bool {
    match style.get("display").map(String::as_str) {
        Some("none") | Some("block") | Some("flex") | Some("inline-flex") => return false,
        Some("inline") | Some("inline-block") => return true,
        _ => {}
    }
    matches!(
        tag,
        "span"
            | "a"
            | "b"
            | "strong"
            | "i"
            | "em"
            | "u"
            | "small"
            | "code"
            | "mark"
            | "sub"
            | "sup"
    )
}

fn is_ignored(tag: &str, style: &StyleMap) -> bool {
    style.get("display").map(String::as_str) == Some("none")
        || matches!(
            tag,
            "head" | "title" | "meta" | "link" | "script" | "style" | "base"
        )
}

fn text_style_of(parent_style: &StyleMap) -> StyleMap {
    let mut s = StyleMap::new();
    for key in [
        "color",
        "font-size",
        "line-height",
        "font-family",
        "font-weight",
    ] {
        if let Some(v) = parent_style.get(key) {
            s.insert(key.to_string(), v.clone());
        }
    }
    s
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
        let root = tree.build(
            dom,
            sheet,
            dom.root(),
            &StyleMap::new(),
            0.0,
            0.0,
            viewport,
            16.0,
            None,
            viewport,
            false,
            false,
        );
        tree.root = root;
        tree
    }

    fn child_element(dom: &Dom, child: NodeId) -> Option<Element<'_>> {
        match dom.kind(child) {
            NodeKind::Element { tag, attrs, .. } => Some(Element { tag, attrs }),
            _ => None,
        }
    }

    fn child_style(
        dom: &Dom,
        sheet: &Stylesheet,
        child: NodeId,
        parent_style: &StyleMap,
        prev: Option<Element<'_>>,
    ) -> StyleMap {
        let chain_ids = dom.ancestor_chain(child);
        let chain: Vec<Element<'_>> = chain_ids
            .iter()
            .filter_map(|&n| Self::child_element(dom, n))
            .collect();
        style::compute_style(sheet, &chain, prev, Some(parent_style))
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
        inline_mode: bool,
        flex_item: bool,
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
            NodeKind::ProcessingInstruction { .. } => {
                self.frames[id].name = "#processing-instruction".into();
                return id;
            }
            NodeKind::Text(text) => {
                let tstyle = text_style_of(parent_style);
                let font = font_of(parent_style, parent_font);
                let line_height = parent_style
                    .get("line-height")
                    .and_then(|v| parse_length(v, font, font))
                    .unwrap_or(font * 1.4);
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    self.frames[id].name = "#text".into();
                    self.frames[id].height = 0.0;
                    self.frames[id].width = 0.0;
                    return id;
                }
                if inline_mode {
                    // Um único frame inline, medido pelo conteúdo.
                    self.frames[id].name = "#text".into();
                    self.frames[id].style = tstyle;
                    self.frames[id].text = Some(trimmed.to_string());
                    self.frames[id].width = approximate_text_width(trimmed, font);
                    self.frames[id].height = line_height;
                    return id;
                }
                // Fluxo de palavras com quebra de linha.
                let mut cursor_x = x;
                let mut cursor_y = y;
                let mut line_w = 0.0;
                for word in trimmed.split_whitespace() {
                    let w = approximate_text_width(word, font);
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
                        style: tstyle.clone(),
                        text: Some(word.to_string()),
                        children: Vec::new(),
                    });
                    self.frames[id].children.push(fid);
                    cursor_x += w + font * 0.3;
                    line_w += w + font * 0.3;
                }
                let height = if cursor_y == y {
                    line_height
                } else {
                    cursor_y + line_height - y
                };
                self.frames[id].name = "#lines".into();
                self.frames[id].style = tstyle;
                self.frames[id].x = x;
                self.frames[id].y = y;
                self.frames[id].width = width;
                self.frames[id].height = height;
                return id;
            }
            NodeKind::Document => self.frames[id].name = "#document".into(),
            NodeKind::Element { tag, .. } => self.frames[id].name = tag.clone(),
        }

        if matches!(dom.kind(node), NodeKind::Document) {
            let mut cursor = y;
            let children: Vec<NodeId> = dom.children(node).to_vec();
            for (i, &child) in children.iter().enumerate() {
                let prev = if i > 0 {
                    Self::child_element(dom, children[i - 1])
                } else {
                    None
                };
                let cf = self.build(
                    dom,
                    sheet,
                    child,
                    parent_style,
                    x,
                    cursor,
                    width,
                    parent_font,
                    prev,
                    viewport,
                    false,
                    false,
                );
                let f = &self.frames[cf];
                cursor = f.y + f.height;
                self.frames[id].children.push(cf);
            }
            self.frames[id].height = cursor - y;
            return id;
        }

        let (tag, _) = match dom.kind(node) {
            NodeKind::Element { tag, attrs, .. } => (tag.as_str(), attrs),
            _ => unreachable!(),
        };
        let style = Self::child_style(dom, sheet, node, parent_style, prev_sibling);

        if is_ignored(tag, &style) {
            self.frames[id].name = "#none".into();
            return id;
        }

        let font = font_of(&style, parent_font);
        let basis = if width > 0.0 { width } else { viewport };
        let margin = edges_of(&style, "margin", basis, font);
        let padding = edges_of(&style, "padding", basis, font);
        let border = edges_of(&style, "border-width", basis, font);

        let outer_x = x + margin.left;
        let outer_y = y + margin.top;
        let content_x = outer_x + border.left + padding.left;
        let content_y = outer_y + border.top + padding.top;
        let content_width = style
            .get("width")
            .and_then(|v| parse_length(v, basis, font))
            .unwrap_or_else(|| {
                (basis - margin.horizontal() - border.horizontal() - padding.horizontal()).max(0.0)
            })
            .max(0.0);

        let display = style.get("display").map(String::as_str).unwrap_or("");
        let is_flex = matches!(display, "flex" | "inline-flex");
        let child_inline_mode = !flex_item && (is_inline(tag, &style) || inline_mode);

        let child_nodes: Vec<NodeId> = dom.children(node).to_vec();
        let mut cursor = content_y;
        let mut prev_elem: Option<Element<'_>> = None;

        if is_flex {
            self.build_flex_children(
                dom,
                sheet,
                id,
                &child_nodes,
                &style,
                content_x,
                content_y,
                content_width,
                font,
                viewport,
            );
        } else if child_inline_mode {
            // Elemento inline: medir filhos numa linha e devolver largura do conteúdo.
            let mut cx = content_x;
            let mut max_h = 0.0_f32;
            for &child in &child_nodes {
                let cstyle = Self::child_style(dom, sheet, child, &style, prev_elem);
                let cf = self.build(
                    dom,
                    sheet,
                    child,
                    &style,
                    cx,
                    content_y,
                    (content_x + content_width - cx).max(0.0),
                    font,
                    prev_elem,
                    viewport,
                    true,
                    false,
                );
                let f = &self.frames[cf];
                cx = f.x + f.width;
                max_h = max_h.max(f.height);
                self.frames[id].children.push(cf);
                prev_elem = Self::child_element(dom, child);
                let _ = cstyle;
            }
            let hint = font * 0.3;
            let used_w = (cx - content_x + hint).min(content_width);
            self.frames[id].x = outer_x;
            self.frames[id].y = outer_y;
            self.frames[id].width =
                used_w + margin.horizontal() + border.horizontal() + padding.horizontal();
            self.frames[id].height =
                max_h.max(font * 1.2) + margin.vertical() + border.vertical() + padding.vertical();
            self.frames[id].style = style;
            return id;
        } else {
            // Fluxo em bloco com agrupamento de filhos inline numa linha.
            let mut line_x = content_x;
            let mut line_y = content_y;
            let mut line_h = 0.0_f32;
            let line_limit = content_x + content_width;

            let flush_line =
                |line_x: &mut f32, line_y: &mut f32, line_h: &mut f32, cursor: &mut f32| {
                    if *line_h > 0.0 {
                        *cursor = (*line_y + *line_h).max(*cursor);
                    }
                    *line_x = content_x;
                    *line_h = 0.0;
                    *line_y = *cursor;
                };

            for &child in &child_nodes {
                let cstyle = Self::child_style(dom, sheet, child, &style, prev_elem);
                let child_inline = match dom.kind(child) {
                    NodeKind::Text(t) => !t.trim().is_empty(),
                    NodeKind::Element { tag: ct, .. } => is_inline(ct, &cstyle),
                    _ => false,
                };
                // Medir texto antes de construir o frame para decidir a quebra.
                let measured = match dom.kind(child) {
                    NodeKind::Text(t) => approximate_text_width(t.trim(), font),
                    _ => 0.0,
                };
                if child_inline && line_x > content_x && line_x + measured > line_limit {
                    flush_line(&mut line_x, &mut line_y, &mut line_h, &mut cursor);
                }
                if !child_inline {
                    flush_line(&mut line_x, &mut line_y, &mut line_h, &mut cursor);
                }
                let avail = if child_inline {
                    (line_limit - line_x).max(0.0)
                } else {
                    content_width
                };
                let cf = self.build(
                    dom,
                    sheet,
                    child,
                    &style,
                    if child_inline { line_x } else { content_x },
                    if child_inline { line_y } else { cursor },
                    avail,
                    font,
                    prev_elem,
                    viewport,
                    child_inline,
                    false,
                );
                let f = &self.frames[cf];
                if child_inline {
                    if f.x + f.width > line_limit {
                        flush_line(&mut line_x, &mut line_y, &mut line_h, &mut cursor);
                        self.frames[cf].x = line_x;
                        self.frames[cf].y = line_y;
                    }
                    let f = &self.frames[cf];
                    line_x = f.x + f.width + font * 0.3;
                    line_h = line_h.max(f.height);
                } else {
                    cursor = f.y + f.height;
                }
                self.frames[id].children.push(cf);
                prev_elem = Self::child_element(dom, child);
            }
            flush_line(&mut line_x, &mut line_y, &mut line_h, &mut cursor);
        }

        let explicit_h = style
            .get("height")
            .and_then(|v| parse_length(v, cursor - content_y, font));
        let content_height = explicit_h.unwrap_or(cursor - content_y);
        let frame = &mut self.frames[id];
        frame.x = outer_x;
        frame.y = outer_y;
        frame.width = content_width + padding.horizontal() + border.horizontal();
        frame.height = content_height + padding.vertical() + border.vertical();
        frame.style = style;
        id
    }

    /// Layout flexbox (`display: flex` / `inline-flex`).
    #[allow(clippy::too_many_arguments)]
    fn build_flex_children(
        &mut self,
        dom: &Dom,
        sheet: &Stylesheet,
        parent: FrameId,
        children: &[NodeId],
        style: &StyleMap,
        content_x: f32,
        content_y: f32,
        content_width: f32,
        font: f32,
        viewport: f32,
    ) {
        let column = style.get("flex-direction").map(String::as_str) == Some("column");
        let gap = style
            .get("gap")
            .and_then(|v| parse_length(v, content_width, font))
            .unwrap_or(0.0);
        let justify = style
            .get("justify-content")
            .map(String::as_str)
            .unwrap_or("flex-start");
        let align = style
            .get("align-items")
            .map(String::as_str)
            .unwrap_or("stretch");

        let mut items: Vec<FrameId> = Vec::new();
        let mut prev_elem: Option<Element<'_>> = None;
        for &child in children {
            let cstyle = Self::child_style(dom, sheet, child, style, prev_elem);
            if cstyle.get("display").map(String::as_str) == Some("none") {
                prev_elem = Self::child_element(dom, child);
                continue;
            }
            let cf = self.build(
                dom,
                sheet,
                child,
                style,
                content_x,
                content_y,
                if column {
                    content_width
                } else {
                    (content_width * 0.5).max(100.0)
                },
                font,
                prev_elem,
                viewport,
                false,
                true,
            );
            items.push(cf);
            prev_elem = Self::child_element(dom, child);
        }
        if items.is_empty() {
            return;
        }

        let main_total: f32 = items
            .iter()
            .map(|&i| {
                if column {
                    self.frames[i].height
                } else {
                    self.frames[i].width
                }
            })
            .sum::<f32>()
            + gap * (items.len() - 1) as f32;
        let main_container = if column {
            style
                .get("height")
                .and_then(|v| parse_length(v, content_width, font))
        } else {
            Some(content_width)
        };
        let free = main_container.unwrap_or(main_total) - main_total;
        let (mut offset, extra_gap) = match justify {
            "center" => (free / 2.0, 0.0),
            "flex-end" => (free, 0.0),
            "space-between" if items.len() > 1 => (0.0, free / (items.len() - 1) as f32),
            "space-around" if !items.is_empty() => {
                (free / (2.0 * items.len() as f32), free / items.len() as f32)
            }
            _ => (0.0, 0.0),
        };
        if offset < 0.0 {
            offset = 0.0;
        }

        let cross_max = items
            .iter()
            .map(|&i| {
                if column {
                    self.frames[i].width
                } else {
                    self.frames[i].height
                }
            })
            .fold(0.0_f32, f32::max);

        for &i in &items {
            let item_main = if column {
                self.frames[i].height
            } else {
                self.frames[i].width
            };
            let item_cross = if column {
                self.frames[i].width
            } else {
                self.frames[i].height
            };
            let cross_space = if column { content_width } else { cross_max };
            let cross_offset = match align {
                "center" => (cross_space - item_cross) / 2.0,
                "flex-end" => cross_space - item_cross,
                _ => 0.0,
            };
            if column {
                self.frames[i].x = content_x + cross_offset.max(0.0);
                self.frames[i].y = content_y + offset;
                if align == "stretch" && self.frames[i].width < content_width {
                    self.frames[i].width = content_width;
                }
                offset += item_main + gap + extra_gap;
            } else {
                self.frames[i].x = content_x + offset;
                self.frames[i].y = content_y + cross_offset.max(0.0);
                if align == "stretch" && self.frames[i].height < cross_max {
                    self.frames[i].height = cross_max;
                }
                offset += item_main + gap + extra_gap;
            }
            self.frames[parent].children.push(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parser, style};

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

    #[test]
    fn flex_row_positions_children() {
        let dom = Dom::from_parser(&parser::parse("<div><b>A</b><b>B</b></div>"));
        let sheet = style::parse(
            "div { display: flex; width: 300px; gap: 10px; } b { width: 50px; height: 20px; }",
        );
        let tree = FrameTree::reflow(&dom, &sheet, 800.0);
        let bs: Vec<_> = tree.frames.iter().filter(|f| f.name == "b").collect();
        assert_eq!(bs.len(), 2);
        assert_eq!(bs[0].x, 0.0);
        assert_eq!(bs[1].x, 60.0);
        assert_eq!(bs[0].y, bs[1].y);
    }

    #[test]
    fn flex_justify_center() {
        let dom = Dom::from_parser(&parser::parse("<div><b>A</b></div>"));
        let sheet = style::parse(
            "div { display: flex; width: 300px; justify-content: center; } b { width: 50px; height: 20px; }",
        );
        let tree = FrameTree::reflow(&dom, &sheet, 800.0);
        let b = tree.find_by_name("b").unwrap();
        assert!((b.x - 125.0).abs() < 0.5);
    }

    #[test]
    fn inline_elements_share_a_line() {
        let dom = Dom::from_parser(&parser::parse("<p>Olá <b>mundo</b></p>"));
        let sheet = style::parse("b { font-weight: bold; }");
        let tree = FrameTree::reflow(&dom, &sheet, 800.0);
        let b = tree.find_by_name("b").unwrap();
        assert!(b.x > 10.0, "o elemento inline deve começar depois do texto");
    }
}
