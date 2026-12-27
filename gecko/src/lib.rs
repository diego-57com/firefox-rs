//! # gecko
//!
//! Núcleo do motor de browser em Rust inspirado na arquitetura do Gecko,
//! projeto de longo prazo do Firefox RS.
//!
//! ```text
//! HTML/CSS ─► parser ─► Dom (eventos) ─► StyleSet (cascata)
//!                                              │
//!                                              ▼
//!                         PresShell ─► FrameTree (Reflow)
//!                                              │
//!                                              ▼
//!                                    DisplayList ─► Paint / PNG
//! ```
//!
//! A renderização de páginas complexas ainda é feita provisoriamente pelo
//! WebView2 no browser; este crate é o motor próprio em construção.

pub mod dom;
pub mod entities;
pub mod font;
pub mod frame;
pub mod js;
pub mod layout;
pub mod net;
pub mod paint;
pub mod parser;
pub mod pres_shell;
pub mod style;
pub mod tree;
pub mod webext;

use pres_shell::PresShell;

/// Motor Gecko: encapsula um `PresShell` e um carregador de recursos.
pub struct GeckoEngine {
    pub shell: PresShell,
}

impl GeckoEngine {
    pub fn new(html: &str, css: &str, viewport: f32) -> Self {
        let mut shell = PresShell::new(html, css, viewport);
        shell.run_scripts();
        Self { shell }
    }

    pub fn load_document(&mut self, html: &str, css: &str, viewport: f32) {
        self.shell = PresShell::new(html, css, viewport);
        self.shell.run_scripts();
    }

    pub fn reflow(&mut self) {
        self.shell.reflow();
    }

    pub fn render_png(
        &self,
        path: &str,
        width: usize,
        height: usize,
        bg: [u8; 4],
    ) -> std::io::Result<()> {
        self.shell.save_png(path, width, height, bg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gecko_engine_renders_and_reflows() {
        let mut engine = GeckoEngine::new(
            "<h1>Firefox RS</h1><p>Gecko em Rust</p>",
            "h1 { color: #ff7139; } p { height: 24px; }",
            960.0,
        );
        assert!(engine.shell.display_list.len() > 2);
        engine.reflow();
        assert!(engine.shell.dump_frames().contains("h1 @"));
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.png");
        engine
            .render_png(out.to_str().unwrap(), 200, 100, [28, 27, 34, 255])
            .unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 100);
    }
}
