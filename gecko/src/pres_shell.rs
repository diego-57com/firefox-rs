//! PresShell: coordena DOM, StyleSet, FrameTree e DisplayList.
//! Equivalente ao `nsPresShell` do Gecko — o ponto central de um documento.

use crate::dom::{Dom, NodeId};
use crate::frame::FrameTree;
use crate::paint::{DisplayItem, display_list, rasterize, save_png};
use crate::parser;
use crate::style::{Stylesheet, parse as parse_css};

pub struct PresShell {
    pub dom: Dom,
    pub sheet: Stylesheet,
    pub frames: FrameTree,
    pub display_list: Vec<DisplayItem>,
    pub viewport: f32,
}

impl PresShell {
    pub fn new(html: &str, css: &str, viewport: f32) -> Self {
        let dom = Dom::from_parser(&parser::parse(html));
        let sheet = parse_css(css);
        let frames = FrameTree::reflow(&dom, &sheet, viewport);
        let display_list = display_list(&frames.to_layout_box(frames.root));
        Self {
            dom,
            sheet,
            frames,
            display_list,
            viewport,
        }
    }

    /// Recalcula reflow e display list após alteração do DOM ou estilos.
    pub fn reflow(&mut self) {
        self.frames = FrameTree::reflow(&self.dom, &self.sheet, self.viewport);
        self.display_list = display_list(&self.frames.to_layout_box(self.frames.root));
    }

    pub fn set_viewport(&mut self, width: f32) {
        self.viewport = width;
        self.reflow();
    }

    /// Despacha um evento DOM e faz reflow (Gecko: event → style → layout → paint).
    pub fn dispatch_event(&mut self, target: NodeId, kind: &str, bubbles: bool) {
        self.dom.dispatch_event(target, kind, bubbles, None);
        self.reflow();
    }

    pub fn document_title(&self) -> Option<String> {
        let title = self.dom.query_selector("title")?;
        match self.dom.kind(title) {
            crate::dom::NodeKind::Text(t) => Some(t.clone()),
            _ => {
                // `title` pode conter um filho de texto
                self.dom.children(title).first().and_then(|&c| match self.dom.kind(c) {
                    crate::dom::NodeKind::Text(t) => Some(t.clone()),
                    _ => None,
                })
            }
        }
    }

    pub fn rasterize(&self, width: usize, height: usize, bg: [u8; 4]) -> Vec<u8> {
        rasterize(&self.display_list, width, height, bg)
    }

    pub fn save_png(&self, path: &str, width: usize, height: usize, bg: [u8; 4]) -> std::io::Result<()> {
        let px = self.rasterize(width, height, bg);
        save_png(path, width as u32, height as u32, &px)
    }

    pub fn dump_frames(&self) -> String {
        let mut out = String::new();
        self.frames.dump(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pres_shell_full_pipeline() {
        let mut shell = PresShell::new(
            "<html><head><title>Teste</title></head><body><p>Olá</p></body></html>",
            "body { background-color: #1c1b22; } p { color: #ff7139; height: 30px; }",
            800.0,
        );
        assert_eq!(shell.document_title().as_deref(), Some("Teste"));
        assert!(!shell.display_list.is_empty());
        let before = shell.frames.frames.len();
        shell.set_viewport(400.0);
        assert_eq!(shell.frames.frames.len(), before);
        assert!(shell.dump_frames().contains("p @"));
    }

    #[test]
    fn event_dispatch_triggers_reflow() {
        use std::sync::{Arc, Mutex};
        let mut shell = PresShell::new("<div><button>ok</button></div>", "button { height: 40px; }", 800.0);
        let hits = Arc::new(Mutex::new(0));
        let h = hits.clone();
        let btn = shell.dom.query_selector("button").unwrap();
        shell.dom.add_event_listener(btn, "click", move |_| *h.lock().unwrap() += 1);
        shell.dispatch_event(btn, "click", true);
        assert_eq!(*hits.lock().unwrap(), 1);
    }
}
