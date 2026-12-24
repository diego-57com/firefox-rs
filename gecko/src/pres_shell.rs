//! PresShell: coordena DOM, JS, StyleSet, FrameTree e DisplayList.
//! Equivalente ao `nsPresShell` do Gecko — o ponto central de um documento.

use std::cell::RefCell;
use std::rc::Rc;

use crate::dom::{Dom, NodeId};
use crate::font::FontBook;
use crate::frame::FrameTree;
use crate::js::JsRuntime;
use crate::paint::{DisplayItem, display_list_with_fonts, rasterize, save_png};
use crate::parser;
use crate::style::{Stylesheet, parse as parse_css};

pub type DomRef = Rc<RefCell<Dom>>;

pub struct PresShell {
    pub dom: DomRef,
    pub js: JsRuntime,
    pub sheet: Stylesheet,
    pub frames: FrameTree,
    pub display_list: Vec<DisplayItem>,
    pub viewport: f32,
    pub fonts: FontBook,
    dirty: bool,
    reflow_count: usize,
}

impl PresShell {
    pub fn new(html: &str, css: &str, viewport: f32) -> Self {
        let dom = Dom::from_parser(&parser::parse(html));
        let js = JsRuntime::new(dom);
        let sheet = parse_css(css);
        let fonts = FontBook::system();
        let frames = FrameTree::reflow(&js.dom().borrow(), &sheet, viewport);
        let display_list = display_list_with_fonts(&frames.to_layout_box(frames.root), &fonts);
        Self {
            dom: js.dom(),
            js,
            sheet,
            frames,
            display_list,
            viewport,
            fonts,
            dirty: false,
            reflow_count: 1,
        }
    }

    fn build_display_list(frames: &FrameTree, fonts: &FontBook) -> Vec<DisplayItem> {
        display_list_with_fonts(&frames.to_layout_box(frames.root), fonts)
    }

    /// Reflow completo (carregamento inicial ou alteração de folha).
    pub fn reflow(&mut self) {
        self.frames = FrameTree::reflow(&self.dom.borrow(), &self.sheet, self.viewport);
        self.display_list = Self::build_display_list(&self.frames, &self.fonts);
        self.dirty = false;
        self.reflow_count += 1;
    }

    /// Reflow incremental: só recalcula se o documento estiver marcado como sujo.
    pub fn ensure_reflow(&mut self) -> bool {
        if self.dirty {
            self.reflow();
            true
        } else {
            false
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn reflow_count(&self) -> usize {
        self.reflow_count
    }

    pub fn set_viewport(&mut self, width: f32) {
        if (width - self.viewport).abs() > 0.5 {
            self.viewport = width;
            self.dirty = true;
            self.ensure_reflow();
        }
    }

    pub fn set_stylesheet(&mut self, css: &str) {
        self.sheet = parse_css(css);
        self.dirty = true;
        self.ensure_reflow();
    }

    /// Executa `<script>` inline e faz reflow se o DOM mudou.
    pub fn run_scripts(&mut self) -> usize {
        let ran = self.js.run_document_scripts();
        if ran > 0 {
            self.reflow();
        }
        ran
    }

    /// Despacha um evento DOM (Rust + JS) e faz reflow (event → style → layout → paint).
    pub fn dispatch_event(&mut self, target: NodeId, kind: &str, bubbles: bool) {
        self.dom
            .borrow()
            .dispatch_event(target, kind, bubbles, None);
        self.js.dispatch_dom_event(target, kind);
        self.mark_dirty();
        self.ensure_reflow();
    }

    pub fn document_title(&self) -> Option<String> {
        let dom = self.dom.borrow();
        let title = dom.query_selector("title")?;
        match dom.kind(title) {
            crate::dom::NodeKind::Text(t) => Some(t.clone()),
            _ => dom
                .children(title)
                .first()
                .and_then(|&c| match dom.kind(c) {
                    crate::dom::NodeKind::Text(t) => Some(t.clone()),
                    _ => None,
                }),
        }
    }

    pub fn rasterize(&self, width: usize, height: usize, bg: [u8; 4]) -> Vec<u8> {
        rasterize(&self.display_list, width, height, bg)
    }

    pub fn save_png(
        &self,
        path: &str,
        width: usize,
        height: usize,
        bg: [u8; 4],
    ) -> std::io::Result<()> {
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
        let mut shell = PresShell::new(
            "<div><button>ok</button></div>",
            "button { height: 40px; }",
            800.0,
        );
        let hits = Arc::new(Mutex::new(0));
        let btn = shell.dom.borrow().query_selector("button").unwrap();
        {
            let h = hits.clone();
            shell
                .dom
                .borrow_mut()
                .add_event_listener(btn, "click", move |_| *h.lock().unwrap() += 1);
        }
        let count = shell.reflow_count();
        shell.dispatch_event(btn, "click", true);
        assert_eq!(*hits.lock().unwrap(), 1);
        assert_eq!(shell.reflow_count(), count + 1);
        assert!(!shell.ensure_reflow());
    }

    #[test]
    fn styles_change_triggers_reflow() {
        let mut shell = PresShell::new("<p>texto</p>", "p { width: 100px; }", 800.0);
        let before = shell.reflow_count();
        shell.set_stylesheet("p { width: 300px; }");
        assert_eq!(shell.reflow_count(), before + 1);
        assert!((shell.frames.find_by_name("p").unwrap().width - 300.0).abs() < 0.1);
    }

    #[test]
    fn scripts_and_js_events_work_in_shell() {
        let mut shell = PresShell::new(
            "<html><head><title>Inicial</title></head><body><button id='b'>ok</button><script>document.title='Carregado';</script></body></html>",
            "",
            800.0,
        );
        assert_eq!(shell.run_scripts(), 1);
        assert_eq!(shell.document_title().as_deref(), Some("Carregado"));
        shell.js.execute("document.querySelector('#b').addEventListener('click', function(){ document.title='Clicado'; });").unwrap();
        let btn = shell.dom.borrow().query_selector("#b").unwrap();
        shell.dispatch_event(btn, "click", true);
        assert_eq!(shell.document_title().as_deref(), Some("Clicado"));
    }
}
