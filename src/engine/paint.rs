//! Fase 5 (início): display list + rasterizador software em Rust.
//!
//! Constrói comandos de pintura a partir da árvore de layout (Fase 4) e
//! rasteriza para um buffer RGBA / ficheiro PNG. Ainda sem fontes nem GPU;
//! o texto é desenhado como blocos aproximados (wireframe tipográfico).

#![allow(dead_code)]

use std::fs::File;
use std::io::BufWriter;

use super::layout::LayoutBox;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayItem {
    pub rect: Rect,
    pub color: [u8; 4],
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

fn border_width(style: &super::layout::StyleMap) -> f32 {
    style
        .get("border-width")
        .and_then(|v| super::layout::parse_length(v, 100.0, 16.0))
        .unwrap_or(0.0)
}

/// Constrói a display list a partir da árvore de layout.
pub fn display_list(root: &LayoutBox) -> Vec<DisplayItem> {
    let mut items = Vec::new();
    collect(root, &mut items);
    items
}

fn collect(box_: &LayoutBox, out: &mut Vec<DisplayItem>) {
    let rect = Rect {
        x: box_.x,
        y: box_.y,
        width: box_.width,
        height: box_.height,
    };

    if let Some(bg) = box_.style.get("background-color").and_then(|s| parse_color(s)) {
        if bg[3] > 0 {
            out.push(DisplayItem { rect, color: bg });
        }
    }

    let bw = border_width(&box_.style);
    if bw > 0.0 {
        let color = box_
            .style
            .get("border-color")
            .and_then(|s| parse_color(s))
            .unwrap_or([80, 80, 90, 255]);
        out.push(DisplayItem {
            rect: Rect { x: rect.x, y: rect.y, width: rect.width, height: bw },
            color,
        });
        out.push(DisplayItem {
            rect: Rect { x: rect.x, y: rect.y + rect.height - bw, width: rect.width, height: bw },
            color,
        });
        out.push(DisplayItem {
            rect: Rect { x: rect.x, y: rect.y, width: bw, height: rect.height },
            color,
        });
        out.push(DisplayItem {
            rect: Rect { x: rect.x + rect.width - bw, y: rect.y, width: bw, height: rect.height },
            color,
        });
    }

    // Wireframe tipográfico: um bloco por carácter não-espaço.
    if let Some(text) = &box_.text {
        let color = box_
            .style
            .get("color")
            .and_then(|s| parse_color(s))
            .unwrap_or([240, 240, 245, 255]);
        let font = box_
            .style
            .get("font-size")
            .and_then(|v| super::layout::parse_length(v, 16.0, 16.0))
            .unwrap_or(16.0);
        let glyph_w = font * 0.55;
        let mut cursor = rect.x;
        for ch in text.chars() {
            if !ch.is_whitespace() {
                out.push(DisplayItem {
                    rect: Rect {
                        x: cursor,
                        y: rect.y + (rect.height - font * 0.7) * 0.5,
                        width: glyph_w * 0.72,
                        height: font * 0.7,
                    },
                    color,
                });
            }
            cursor += glyph_w;
        }
    }

    for child in &box_.children {
        collect(child, out);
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
        let a = item.color[3] as f32 / 255.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let o = (y * width + x) * 4;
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
    use crate::engine::{layout, parser, style};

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
            rect: Rect { x: 2.0, y: 3.0, width: 4.0, height: 5.0 },
            color: [10, 20, 30, 255],
        };
        let px = rasterize(&[item], 16, 16, [255, 255, 255, 255]);
        assert_eq!(&px[(3 * 16 + 2) * 4..(3 * 16 + 2) * 4 + 4], &[10, 20, 30, 255]);
        assert_eq!(&px[0..4], &[255, 255, 255, 255]);
    }
}
