//! Gestão e rasterização de fontes do Gecko (Fase 5.2).
//!
//! Carrega fontes do sistema (Windows: Segoe UI / Arial) com `fontdue` e
//! rasteriza glifos para máscaras de cobertura (alpha), permitindo texto real
//! na DisplayList em vez de blocos de wireframe.

use std::collections::HashMap;
use std::path::Path;

use fontdue::{Font, FontSettings};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphMask {
    pub width: usize,
    pub height: usize,
    pub coverage: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct RasterizedGlyph {
    pub width: usize,
    pub height: usize,
    pub advance: f32,
    pub mask: GlyphMask,
}

#[derive(Default)]
pub struct FontBook {
    regular: Option<Font>,
    bold: Option<Font>,
    /// Cadeia de fallback para símbolos, combining marks, CJK e emoji.
    fallbacks: Vec<Font>,
}

impl FontBook {
    /// Carrega as fontes padrão do Windows com cadeia de fallback
    /// (provisório; depois: fontconfig/DirectWrite).
    pub fn system() -> Self {
        let mut book = Self::default();
        let candidates_regular = [
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ];
        let candidates_bold = [
            "C:\\Windows\\Fonts\\segoeuib.ttf",
            "C:\\Windows\\Fonts\\arialbd.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ];
        for path in candidates_regular {
            if let Some(font) = Self::load_file(path) {
                book.regular = Some(font);
                break;
            }
        }
        for path in candidates_bold {
            if let Some(font) = Self::load_file(path) {
                book.bold = Some(font);
                break;
            }
        }
        let candidates_fallback = [
            "C:\\Windows\\Fonts\\seguisym.ttf",
            "C:\\Windows\\Fonts\\seguiemj.ttf",
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
        ];
        for path in candidates_fallback {
            if let Some(font) = Self::load_file(path) {
                book.fallbacks.push(font);
            }
        }
        book
    }

    pub fn load_file(path: impl AsRef<Path>) -> Option<Font> {
        let bytes = std::fs::read(path).ok()?;
        Font::from_bytes(bytes.as_slice(), FontSettings::default()).ok()
    }

    pub fn has_fonts(&self) -> bool {
        self.regular.is_some()
    }

    pub fn rasterize(&self, ch: char, size_px: f32, bold: bool) -> Option<RasterizedGlyph> {
        let primary = if bold {
            self.bold.as_ref().or(self.regular.as_ref())?
        } else {
            self.regular.as_ref()?
        };
        let size = size_px.clamp(6.0, 96.0);
        for font in std::iter::once(primary).chain(self.fallbacks.iter()) {
            if font.lookup_glyph_index(ch) == 0 {
                continue;
            }
            let (metrics, coverage) = font.rasterize(ch, size);
            if metrics.width == 0 || metrics.height == 0 {
                continue;
            }
            return Some(RasterizedGlyph {
                width: metrics.width,
                height: metrics.height,
                advance: metrics.advance_width,
                mask: GlyphMask {
                    width: metrics.width,
                    height: metrics.height,
                    coverage,
                },
            });
        }
        None
    }

    /// Mede a largura aproximada de uma string com a fonte carregada.
    pub fn measure(&self, text: &str, size_px: f32, bold: bool) -> f32 {
        let mut total = 0.0;
        for ch in text.chars() {
            total += self
                .rasterize(ch, size_px, bold)
                .map(|g| g.advance)
                .unwrap_or(size_px * 0.55);
        }
        total
    }
}

/// Mapa de nomes de família para peso (simplificado na Fase 5.2).
pub fn is_bold(style: &HashMap<String, String>) -> bool {
    style
        .get("font-weight")
        .map(|v| matches!(v.as_str(), "bold" | "bolder") || v.parse::<u32>().unwrap_or(400) >= 600)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_font_rasterizes_glyphs() {
        let book = FontBook::system();
        if book.has_fonts() {
            let g = book.rasterize('A', 16.0, false).unwrap();
            assert!(g.width > 0 && g.height > 0);
            assert_eq!(g.mask.coverage.len(), g.width * g.height);
            assert!(book.measure("Firefox", 16.0, false) > 0.0);
        }
    }
}
