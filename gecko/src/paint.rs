//! Fase 5: display list + rasterizador software em Rust.
//!
//! Constrói comandos de pintura a partir da árvore de Frames (Reflow) e
//! rasteriza para um buffer RGBA / ficheiro PNG. Com `FontBook` desenha
//! glifos reais; sem fontes usa wireframe tipográfico.

#![allow(dead_code)]

use std::fs::File;
use std::io::BufWriter;

use crate::font::{FontBook, GlyphMask, is_bold};
use crate::layout::LayoutBox;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayItem {
    pub rect: Rect,
    pub color: [u8; 4],
    /// Máscara de cobertura de um glifo (quando `Some`, pinta texto real).
    pub glyph: Option<GlyphMask>,
}

/// Interpreta cores CSS: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(...)`, `rgba(...)` e nomes comuns.
pub fn parse_color(input: &str) -> Option<[u8; 4]> {
    let s = input.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        let hex = hex.trim();
        let parse = |h: &str| u8::from_str_radix(h, 16).ok();
        return match hex.len() {
            3 => Some([
                parse(&hex[0..1])? * 17,
                parse(&hex[1..2])? * 17,
                parse(&hex[2..3])? * 17,
                255,
            ]),
            6 => Some([
                parse(&hex[0..2])?,
                parse(&hex[2..4])?,
                parse(&hex[4..6])?,
                255,
            ]),
            8 => Some([
                parse(&hex[0..2])?,
                parse(&hex[2..4])?,
                parse(&hex[4..6])?,
                parse(&hex[6..8])?,
            ]),
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let nums: Vec<u8> = inner
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        if nums.len() == 3 {
            return Some([nums[0], nums[1], nums[2], 255]);
        }
    }
    if let Some(inner) = s.strip_prefix("rgba(").and_then(|x| x.strip_suffix(')')) {
        let nums: Vec<f32> = inner
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        if nums.len() == 4 {
            return Some([
                nums[0] as u8,
                nums[1] as u8,
                nums[2] as u8,
                (nums[3].clamp(0.0, 1.0) * 255.0) as u8,
            ]);
        }
    }
    let named = match s.as_str() {
        "white" => [255, 255, 255, 255],
        "black" => [0, 0, 0, 255],
        "red" => [255, 0, 0, 255],
        "green" => [0, 128, 0, 255],
        "blue" => [0, 0, 255, 255],
        "yellow" => [255, 255, 0, 255],
        "gray" | "grey" => [128, 128, 128, 255],
        "teal" => [0, 128, 128, 255],
        "orange" => [255, 165, 0, 255],
        "tomato" => [255, 99, 71, 255],
        "transparent" => [0, 0, 0, 0],
        _ => return None,
    };
    Some(named)
}

fn border_width(style: &crate::layout::StyleMap) -> f32 {
    style
        .get("border-width")
        .and_then(|v| crate::layout::parse_length(v, 100.0, 16.0))
        .unwrap_or(0.0)
}

/// Constrói a display list a partir da árvore de layout (wireframe de texto).
pub fn display_list(root: &LayoutBox) -> Vec<DisplayItem> {
    let mut items = Vec::new();
    collect(root, &mut items, None);
    items
}

/// Constrói a display list com glifos reais quando há fontes disponíveis.
pub fn display_list_with_fonts(root: &LayoutBox, fonts: &FontBook) -> Vec<DisplayItem> {
    let mut items = Vec::new();
    collect(root, &mut items, Some(fonts));
    items
}

fn collect(box_: &LayoutBox, out: &mut Vec<DisplayItem>, fonts: Option<&FontBook>) {
    let rect = Rect {
        x: box_.x,
        y: box_.y,
        width: box_.width,
        height: box_.height,
    };

    if let Some(bg) = box_
        .style
        .get("background-color")
        .and_then(|s| parse_color(s))
        && bg[3] > 0
    {
        out.push(DisplayItem {
            rect,
            color: bg,
            glyph: None,
        });
    }

    let bw = border_width(&box_.style);
    if bw > 0.0 {
        let color = box_
            .style
            .get("border-color")
            .and_then(|s| parse_color(s))
            .unwrap_or([80, 80, 90, 255]);
        for r in [
            Rect {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: bw,
            },
            Rect {
                x: rect.x,
                y: rect.y + rect.height - bw,
                width: rect.width,
                height: bw,
            },
            Rect {
                x: rect.x,
                y: rect.y,
                width: bw,
                height: rect.height,
            },
            Rect {
                x: rect.x + rect.width - bw,
                y: rect.y,
                width: bw,
                height: rect.height,
            },
        ] {
            out.push(DisplayItem {
                rect: r,
                color,
                glyph: None,
            });
        }
    }

    if let Some(text) = &box_.text {
        let color = box_
            .style
            .get("color")
            .and_then(|s| parse_color(s))
            .unwrap_or([240, 240, 245, 255]);
        let font_size = box_
            .style
            .get("font-size")
            .and_then(|v| crate::layout::parse_length(v, 16.0, 16.0))
            .unwrap_or(16.0);
        let bold = is_bold(&box_.style);

        // Texto real com glifos rasterizados.
        if let Some(book) = fonts.filter(|f| f.has_fonts()) {
            let mut cursor_x = rect.x;
            for ch in text.chars() {
                if let Some(g) = book.rasterize(ch, font_size, bold) {
                    if g.mask.coverage.iter().any(|&a| a > 0) {
                        out.push(DisplayItem {
                            rect: Rect {
                                x: cursor_x,
                                y: rect.y + (rect.height - g.height as f32) * 0.5,
                                width: g.width as f32,
                                height: g.height as f32,
                            },
                            color,
                            glyph: Some(g.mask),
                        });
                    }
                    cursor_x += g.advance;
                } else {
                    cursor_x += font_size * 0.55;
                }
            }
        } else {
            // Fallback: wireframe tipográfico.
            let glyph_w = font_size * 0.55;
            let mut cursor = rect.x;
            for ch in text.chars() {
                if !ch.is_whitespace() {
                    out.push(DisplayItem {
                        rect: Rect {
                            x: cursor,
                            y: rect.y + (rect.height - font_size * 0.7) * 0.5,
                            width: glyph_w * 0.72,
                            height: font_size * 0.7,
                        },
                        color,
                        glyph: None,
                    });
                }
                cursor += glyph_w;
            }
        }
    }

    for child in &box_.children {
        collect(child, out, fonts);
    }
}

/// Rasteriza a display list para um buffer RGBA (alpha compositing simples).
pub fn rasterize(items: &[DisplayItem], width: usize, height: usize, bg: [u8; 4]) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let o = (y * width + x) * 4;
            pixels[o..o + 4].copy_from_slice(&bg);
        }
    }
    for item in items {
        let x0 = item.rect.x.round().max(0.0) as usize;
        let y0 = item.rect.y.round().max(0.0) as usize;
        let x1 = ((item.rect.x + item.rect.width).round().max(0.0) as usize).min(width);
        let y1 = ((item.rect.y + item.rect.height).round().max(0.0) as usize).min(height);
        let base_alpha = item.color[3] as f32 / 255.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let o = (y * width + x) * 4;
                let a = match &item.glyph {
                    Some(mask) => {
                        let gx = x - x0;
                        let gy = y - y0;
                        if gx >= mask.width || gy >= mask.height {
                            continue;
                        }
                        base_alpha * mask.coverage[gy * mask.width + gx] as f32 / 255.0
                    }
                    None => base_alpha,
                };
                if a <= 0.0 {
                    continue;
                }
                for c in 0..3 {
                    pixels[o + c] =
                        (item.color[c] as f32 * a + pixels[o + c] as f32 * (1.0 - a)) as u8;
                }
                pixels[o + 3] = 255;
            }
        }
    }
    pixels
}

/// Guarda um buffer RGBA como PNG.
pub fn save_png(path: &str, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    let file = File::create(path)?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout, parser, style};

    #[test]
    fn parses_colors() {
        assert_eq!(parse_color("#f00"), Some([255, 0, 0, 255]));
        assert_eq!(parse_color("#112233"), Some([17, 34, 51, 255]));
        assert_eq!(parse_color("rgb(10, 20, 30)"), Some([10, 20, 30, 255]));
        assert_eq!(parse_color("rgba(0, 0, 0, 0.5)"), Some([0, 0, 0, 127]));
        assert_eq!(parse_color("white"), Some([255, 255, 255, 255]));
    }

    #[test]
    fn display_list_has_background_and_text() {
        let doc = parser::parse("<p>Ola</p>");
        let sheet = style::parse("p { background-color: #ff0000; color: blue; }");
        let root = layout::layout(&doc, &sheet, 400.0);
        let items = display_list(&root);
        assert!(items.iter().any(|i| i.color == [255, 0, 0, 255]));
        assert!(items.iter().any(|i| i.color == [0, 0, 255, 255]));
    }

    #[test]
    fn rasterize_writes_pixel() {
        let item = DisplayItem {
            rect: Rect {
                x: 2.0,
                y: 3.0,
                width: 4.0,
                height: 5.0,
            },
            color: [10, 20, 30, 255],
            glyph: None,
        };
        let px = rasterize(&[item], 16, 16, [255, 255, 255, 255]);
        assert_eq!(
            &px[(3 * 16 + 2) * 4..(3 * 16 + 2) * 4 + 4],
            &[10, 20, 30, 255]
        );
        assert_eq!(&px[0..4], &[255, 255, 255, 255]);
    }
}
