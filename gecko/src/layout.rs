//! Fase 4: layout (box model + fluxo normal) em Rust.
//!
//! Liga o DOM (Fase 2) aos estilos computados (Fase 3) e produz uma árvore
//! de caixas com posições e tamanhos. Base para a futura pintura (Fase 5).
//!
//! Limitações da Fase 4 (a completar): margin collapse, flexbox, grid,
//! floats, posicionamento absoluto, bidirecionalidade e shape de texto.

#![allow(dead_code)]

use std::collections::HashMap;

use crate::parser::Node;
use crate::style::{self, Element, Stylesheet};

pub type StyleMap = HashMap<String, String>;

#[derive(Debug, Clone, PartialEq)]
pub struct LayoutBox {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub style: StyleMap,
    pub text: Option<String>,
    pub children: Vec<LayoutBox>,
}

impl LayoutBox {
    pub fn find(&self, name: &str) -> Option<&LayoutBox> {
        if self.name == name {
            return Some(self);
        }
        for child in &self.children {
            if let Some(found) = child.find(name) {
                return Some(found);
            }
        }
        None
    }

    pub fn dump(&self, indent: usize, out: &mut String) {
        out.push_str(&"  ".repeat(indent));
        out.push_str(&format!(
            "{} @ ({:.0}, {:.0}) {:.0}x{:.0}\n",
            self.name, self.x, self.y, self.width, self.height
        ));
        for child in &self.children {
            child.dump(indent + 1, out);
        }
    }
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

/// Interpreta um comprimento CSS (`px`, `%`, `em`, `rem` ou numero sem unidade).
pub fn parse_length(value: &str, parent_size: f32, font_size: f32) -> Option<f32> {
    let v = value.trim();
    if let Some(px) = v.strip_suffix("px") {
        return px.trim().parse().ok();
    }
    if let Some(percent) = v.strip_suffix('%') {
        return percent
            .trim()
            .parse::<f32>()
            .ok()
            .map(|n| parent_size * n / 100.0);
    }
    if let Some(em) = v.strip_suffix("em") {
        return em.trim().parse::<f32>().ok().map(|n| n * font_size);
    }
    if let Some(rem) = v.strip_suffix("rem") {
        return rem.trim().parse::<f32>().ok().map(|n| n * 16.0);
    }
    v.parse().ok()
}

fn edge_value(style: &StyleMap, prop: &str, fallback: &str, basis: f32, font: f32) -> Edges {
    let parse_side = |p: &str, default: f32| {
        style
            .get(p)
            .and_then(|v| parse_length(v, basis, font))
            .unwrap_or(default)
    };
    let shorthand = style
        .get(prop)
        .and_then(|v| parse_length(v, basis, font))
        .unwrap_or_else(|| parse_length(fallback, basis, font).unwrap_or(0.0));
    Edges {
        top: parse_side(&format!("{prop}-top"), shorthand),
        right: parse_side(&format!("{prop}-right"), shorthand),
        bottom: parse_side(&format!("{prop}-bottom"), shorthand),
        left: parse_side(&format!("{prop}-left"), shorthand),
    }
}

fn font_size_of(style: &StyleMap, parent: f32) -> f32 {
    style
        .get("font-size")
        .and_then(|v| parse_length(v, parent, parent))
        .unwrap_or(parent)
        .max(4.0)
}

fn is_block(tag: &str, style: &StyleMap) -> bool {
    match style.get("display").map(String::as_str) {
        Some("none") => return false,
        Some("block") => return true,
        Some("inline") | Some("inline-block") => return false,
        _ => {}
    }
    matches!(
        tag,
        "html"
            | "body"
            | "div"
            | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "nav"
            | "main"
            | "aside"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
            | "hr"
            | "table"
            | "form"
    )
}

fn is_ignored(tag: &str, style: &StyleMap) -> bool {
    style.get("display").map(String::as_str) == Some("none")
        || matches!(
            tag,
            "head" | "title" | "meta" | "link" | "script" | "style" | "base"
        )
}

/// Estima a largura de uma linha de texto (aproximação até Fase 4.2).
pub fn approximate_text_width(text: &str, font_size: f32) -> f32 {
    text.chars().count() as f32 * font_size * 0.55
}

struct Ctx<'a> {
    sheet: &'a Stylesheet,
    viewport: f32,
    chain: Vec<Element<'a>>,
}

/// Calcula a árvore de layout para um documento e uma folha de estilos.
pub fn layout<'a>(doc: &'a Node, sheet: &'a Stylesheet, viewport_width: f32) -> LayoutBox {
    let mut ctx = Ctx {
        sheet,
        viewport: viewport_width,
        chain: Vec::new(),
    };
    let empty = StyleMap::new();
    layout_node(doc, &empty, 0.0, 0.0, viewport_width, 16.0, None, &mut ctx).unwrap_or_else(|| {
        LayoutBox {
            name: "viewport".into(),
            x: 0.0,
            y: 0.0,
            width: viewport_width,
            height: 0.0,
            style: StyleMap::new(),
            text: None,
            children: Vec::new(),
        }
    })
}

#[expect(clippy::too_many_arguments, reason = "parâmetros de métricas de texto")]
fn push_text_lines(
    text: &str,
    x: f32,
    y: &mut f32,
    max_width: f32,
    font_size: f32,
    line_height: f32,
    style: &StyleMap,
    out: &mut Vec<LayoutBox>,
) {
    let mut line = String::new();
    let mut line_w = 0.0;
    for word in text.split_whitespace() {
        let word_w = approximate_text_width(word, font_size);
        if !line.is_empty() && line_w + word_w > max_width && max_width > 0.0 {
            out.push(LayoutBox {
                name: "#text".into(),
                x,
                y: *y,
                width: line_w,
                height: line_height,
                style: style.clone(),
                text: Some(line.clone()),
                children: Vec::new(),
            });
            *y += line_height;
            line.clear();
            line_w = 0.0;
        }
        if !line.is_empty() {
            line.push(' ');
            line_w += font_size * 0.3;
        }
        line.push_str(word);
        line_w += word_w;
    }
    if !line.is_empty() {
        out.push(LayoutBox {
            name: "#text".into(),
            x,
            y: *y,
            width: line_w,
            height: line_height,
            style: style.clone(),
            text: Some(line.clone()),
            children: Vec::new(),
        });
        *y += line_height;
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "parâmetros de fluxo alinhados com nsIFrame"
)]
fn layout_node<'a>(
    node: &'a Node,
    parent_style: &StyleMap,
    x: f32,
    y: f32,
    available_width: f32,
    parent_font: f32,
    prev_sibling: Option<Element<'a>>,
    ctx: &mut Ctx<'a>,
) -> Option<LayoutBox> {
    match node {
        Node::Document(children) => {
            let mut boxes = Vec::new();
            let mut cursor = y;
            for child in children {
                if let Some(b) = layout_node(
                    child,
                    parent_style,
                    x,
                    cursor,
                    available_width,
                    parent_font,
                    None,
                    ctx,
                ) {
                    cursor = b.y + b.height;
                    boxes.push(b);
                }
            }
            Some(LayoutBox {
                name: "#document".into(),
                x,
                y,
                width: available_width,
                height: cursor - y,
                style: StyleMap::new(),
                text: None,
                children: boxes,
            })
        }
        Node::Comment(_) | Node::ProcessingInstruction { .. } => None,
        Node::Text(text) => {
            if text.trim().is_empty() {
                return None;
            }
            let font = font_size_of(parent_style, parent_font);
            let line_height = parent_style
                .get("line-height")
                .and_then(|v| parse_length(v, font, font))
                .unwrap_or(font * 1.4);
            let mut lines = Vec::new();
            let mut cursor = y;
            push_text_lines(
                text.trim(),
                x,
                &mut cursor,
                available_width,
                font,
                line_height,
                parent_style,
                &mut lines,
            );
            if lines.len() == 1 {
                Some(lines.remove(0))
            } else {
                Some(LayoutBox {
                    name: "#lines".into(),
                    x,
                    y,
                    width: available_width,
                    height: cursor - y,
                    style: parent_style.clone(),
                    text: None,
                    children: lines,
                })
            }
        }
        Node::Element {
            tag,
            attrs,
            children,
            ..
        } => {
            let mut chain = ctx.chain.clone();
            chain.push(Element { tag, attrs });
            let style = style::compute_style(ctx.sheet, &chain, prev_sibling, Some(parent_style));

            if is_ignored(tag, &style) {
                return None;
            }

            let font = font_size_of(&style, parent_font);
            let basis = if available_width > 0.0 {
                available_width
            } else {
                ctx.viewport
            };
            let margin = edge_value(&style, "margin", "0px", basis, font);
            let padding = edge_value(&style, "padding", "0px", basis, font);
            let border = edge_value(&style, "border-width", "0px", basis, font);

            let outer_x = x + margin.left;
            let outer_y = y + margin.top;
            let content_x = outer_x + border.left + padding.left;
            let content_y = outer_y + border.top + padding.top;

            let content_width = style
                .get("width")
                .and_then(|v| parse_length(v, basis, font))
                .unwrap_or_else(|| {
                    (basis - margin.horizontal() - border.horizontal() - padding.horizontal())
                        .max(0.0)
                })
                .max(0.0);

            let prev_chain = std::mem::replace(&mut ctx.chain, chain);
            let mut child_boxes = Vec::new();
            let mut cursor = content_y;
            let mut prev_child_element: Option<Element<'_>> = None;

            for child in children {
                let child_box = layout_node(
                    child,
                    &style,
                    content_x,
                    cursor,
                    content_width,
                    font,
                    prev_child_element,
                    ctx,
                );
                if let Some(b) = child_box {
                    cursor = b.y + b.height;
                    child_boxes.push(b);
                }
                if let Node::Element { tag, attrs, .. } = child {
                    prev_child_element = Some(Element { tag, attrs });
                }
            }
            ctx.chain = prev_chain;

            let explicit_height = style
                .get("height")
                .and_then(|v| parse_length(v, cursor - content_y, font));
            let content_height = explicit_height.unwrap_or(cursor - content_y);
            let total_height = content_height + padding.vertical() + border.vertical();
            let total_width = content_width + padding.horizontal() + border.horizontal();

            Some(LayoutBox {
                name: tag.clone(),
                x: outer_x,
                y: outer_y,
                width: total_width,
                height: total_height,
                style,
                text: None,
                children: child_boxes,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    #[test]
    fn parses_css_lengths() {
        assert_eq!(parse_length("12px", 800.0, 16.0), Some(12.0));
        assert_eq!(parse_length("50%", 800.0, 16.0), Some(400.0));
        assert_eq!(parse_length("2em", 800.0, 16.0), Some(32.0));
        assert_eq!(parse_length("auto", 800.0, 16.0), None);
    }

    #[test]
    fn block_flow_stacks_vertically() {
        let doc = parser::parse("<div><p>um</p><p>dois</p></div>");
        let sheet = style::parse("p { height: 20px; margin-bottom: 5px; }");
        let root = layout(&doc, &sheet, 800.0);
        let div = root.find("div").unwrap();
        let ps: Vec<_> = div.children.iter().filter(|b| b.name == "p").collect();
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[0].height, 20.0);
        assert!(ps[1].y > ps[0].y);
    }

    #[test]
    fn box_model_adds_padding_and_border() {
        let doc = parser::parse("<div class='box'></div>");
        let sheet = style::parse(
            ".box { width: 100px; height: 40px; padding: 10px; border-width: 2px; margin: 5px; }",
        );
        let root = layout(&doc, &sheet, 800.0);
        let div = root.find("div").unwrap();
        assert_eq!(div.width, 124.0);
        assert_eq!(div.height, 64.0);
        assert_eq!(div.x, 5.0);
        assert_eq!(div.y, 5.0);
    }

    #[test]
    fn percentage_width_uses_parent() {
        let doc = parser::parse("<div><p>texto</p></div>");
        let sheet = style::parse("div { width: 400px; } p { width: 50%; height: 10px; }");
        let root = layout(&doc, &sheet, 800.0);
        let p = root.find("p").unwrap();
        assert_eq!(p.width, 200.0);
    }

    #[test]
    fn hidden_elements_are_skipped() {
        fn count(box_: &LayoutBox, name: &str) -> usize {
            box_.children.iter().map(|c| count(c, name)).sum::<usize>()
                + usize::from(box_.name == name)
        }
        let doc = parser::parse("<p>visivel</p><p class='x'>oculto</p>");
        let sheet = style::parse(".x { display: none; }");
        let root = layout(&doc, &sheet, 800.0);
        assert_eq!(count(&root, "p"), 1);
    }
}
