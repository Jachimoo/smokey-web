use rustybuzz::{ttf_parser, Face, UnicodeBuffer};
use serde::{Deserialize, Serialize};
use tiny_skia::{Color, FillRule, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

use crate::caption::Word;

/// Sizes assume a frame whose shorter side is 1080 and scale with the resolution.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Style {
    pub font_size: f32,
    pub text: [u8; 3],
    pub highlight: [u8; 3],
    pub outline: [u8; 3],
    pub outline_width: f32,
    /// The center of the caption block: 0 is the bottom of the frame, 1 is the top.
    pub vertical_position: f32,
}

impl Style {
    pub const LANTERN: Style = Style {
        font_size: 68.0,
        text: [0xFF, 0xFF, 0xFF],
        highlight: [0xFF, 0xC5, 0x3D],
        outline: [0x10, 0x13, 0x1A],
        outline_width: 6.0,
        vertical_position: 0.14,
    };
}

/// Straight-alpha RGBA pixels of the caption and their place in the frame, from the top left corner.
pub struct Overlay {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

struct Placed {
    path: Option<Path>,
    x: f32,
    baseline: f32,
}

pub struct Layout {
    words: Vec<Placed>,
    pub lines: usize,
    /// Left, top, right, bottom of the text without its outline.
    pub bounds: [f32; 4],
    scale: f32,
}

pub struct Renderer {
    font: Vec<u8>,
}

const WIDTH_FRACTION: f32 = 0.88;
const EDGE_MARGIN: f32 = 0.03;

impl Renderer {
    pub fn new(font: Vec<u8>) -> Option<Self> {
        Face::from_slice(&font, 0)?;
        Some(Self { font })
    }

    fn face(&self) -> Face<'_> {
        Face::from_slice(&self.font, 0).expect("checked in new")
    }

    pub fn layout(&self, words: &[Word], style: &Style, width: u32, height: u32) -> Layout {
        let face = self.face();
        let (canvas_width, canvas_height) = (width as f32, height as f32);
        let shorter = canvas_width.min(canvas_height);
        let scale = shorter / 1080.0;
        let padding = 28.0 * scale;
        let max_width = canvas_width * WIDTH_FRACTION - 2.0 * padding;

        let shaped: Vec<(Option<Path>, f32)> = words.iter().map(|word| shape(&face, &word.text)).collect();
        let units = face.units_per_em() as f32;
        let mut size = style.font_size * scale;
        let widest = shaped.iter().map(|(_, advance)| advance * size / units).fold(0.0, f32::max);
        if widest > max_width {
            size *= max_width / widest;
        }
        let em = size / units;
        let widths: Vec<f32> = shaped.iter().map(|(_, advance)| advance * em).collect();
        let (ascent, descent) = (face.ascender() as f32 * em, -face.descender() as f32 * em);
        let line_height = (ascent + descent) * 1.12;
        let space = (size * 0.24).max(shape(&face, " ").1 * em) + style.outline_width * scale * 0.5;

        let lines = break_lines(&widths, space, max_width);
        let line_width =
            |line: &std::ops::Range<usize>| widths[line.clone()].iter().sum::<f32>() + space * (line.len() - 1) as f32;
        let block_width = lines.iter().map(line_width).fold(0.0, f32::max);
        let block_height = lines.len() as f32 * line_height;
        let margin = block_height / 2.0 + padding * 0.6 + shorter * EDGE_MARGIN;
        let center = if margin * 2.0 > canvas_height {
            canvas_height / 2.0
        } else {
            (canvas_height * (1.0 - style.vertical_position)).clamp(margin, canvas_height - margin)
        };
        let top = center - block_height / 2.0;

        let mut paths = shaped.into_iter().map(|(path, _)| path);
        let mut placed = Vec::with_capacity(words.len());
        for (row, line) in lines.iter().enumerate() {
            let mut x = (canvas_width - line_width(line)) / 2.0;
            let baseline = top + row as f32 * line_height + (line_height - ascent - descent) / 2.0 + ascent;
            for index in line.clone() {
                let path = paths.next().flatten().and_then(|path| path.transform(Transform::from_scale(em, em)));
                placed.push(Placed { path, x, baseline });
                x += widths[index] + space;
            }
        }
        let left = (canvas_width - block_width) / 2.0;
        Layout { words: placed, lines: lines.len(), bounds: [left, top, left + block_width, top + block_height], scale }
    }

    pub fn render(&self, words: &[Word], active: Option<usize>, style: &Style, width: u32, height: u32) -> Option<Overlay> {
        let layout = self.layout(words, style, width, height);
        let outline = style.outline_width * layout.scale;
        let [left, top, right, bottom] = layout.bounds;
        let x = (left - outline - 4.0).floor().clamp(0.0, width as f32) as u32;
        let y = (top - outline - 4.0).floor().clamp(0.0, height as f32) as u32;
        let overlay_width = ((right + outline + 4.0).ceil().clamp(0.0, width as f32) as u32).checked_sub(x)?;
        let overlay_height = ((bottom + outline + 4.0).ceil().clamp(0.0, height as f32) as u32).checked_sub(y)?;
        let mut pixmap = Pixmap::new(overlay_width, overlay_height)?;

        let place = |word: &Placed| Transform::from_translate(word.x - x as f32, word.baseline - y as f32);
        let paint = |color: [u8; 3]| {
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            paint.set_color(Color::from_rgba8(color[0], color[1], color[2], 255));
            paint
        };
        if outline > 0.0 {
            let stroke = Stroke { width: outline * 2.0, line_join: LineJoin::Round, ..Stroke::default() };
            for word in &layout.words {
                if let Some(path) = &word.path {
                    pixmap.stroke_path(path, &paint(style.outline), &stroke, place(word), None);
                    pixmap.fill_path(path, &paint(style.outline), FillRule::Winding, place(word), None);
                }
            }
        }
        for (index, word) in layout.words.iter().enumerate() {
            if let Some(path) = &word.path {
                let color = if active == Some(index) { style.highlight } else { style.text };
                pixmap.fill_path(path, &paint(color), FillRule::Winding, place(word), None);
            }
        }
        let pixels = pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect();
        Some(Overlay { x, y, width: overlay_width, height: overlay_height, pixels })
    }
}

/// The outline of the text in font units, with y pointing down, and its advance width.
fn shape(face: &Face, text: &str) -> (Option<Path>, f32) {
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    let glyphs = rustybuzz::shape(face, &[], buffer);
    let mut outline = Outline { builder: PathBuilder::new(), x: 0.0, y: 0.0 };
    let mut cursor = 0.0;
    for (info, position) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
        outline.x = cursor + position.x_offset as f32;
        outline.y = position.y_offset as f32;
        // Glyph 0 is the "missing character" box; an empty place looks better in a video.
        if info.glyph_id != 0 {
            face.outline_glyph(ttf_parser::GlyphId(info.glyph_id as u16), &mut outline);
        }
        cursor += position.x_advance as f32;
    }
    (outline.builder.finish(), cursor)
}

struct Outline {
    builder: PathBuilder,
    x: f32,
    y: f32,
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.builder.move_to(self.x + x, -self.y - y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.builder.line_to(self.x + x, -self.y - y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.builder.quad_to(self.x + x1, -self.y - y1, self.x + x, -self.y - y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.builder.cubic_to(self.x + x1, -self.y - y1, self.x + x2, -self.y - y2, self.x + x, -self.y - y);
    }
    fn close(&mut self) {
        self.builder.close();
    }
}

/// The fewest lines, with widths as even as possible.
fn break_lines(widths: &[f32], space: f32, max_width: f32) -> Vec<std::ops::Range<usize>> {
    let count = widths.len();
    let mut best = vec![(usize::MAX, f32::INFINITY); count + 1];
    let mut previous = vec![0; count + 1];
    best[0] = (0, 0.0);
    for end in 1..=count {
        let mut width = -space;
        for start in (0..end).rev() {
            width += widths[start] + space;
            if width > max_width + 0.5 && end - start > 1 {
                break;
            }
            let slack = (max_width - width).max(0.0) / max_width;
            let candidate = (best[start].0 + 1, best[start].1 + slack * slack);
            if candidate < best[end] {
                best[end] = candidate;
                previous[end] = start;
            }
        }
    }
    let mut result = Vec::new();
    let mut end = count;
    while end > 0 {
        result.push(previous[end]..end);
        end = previous[end];
    }
    result.reverse();
    result
}
