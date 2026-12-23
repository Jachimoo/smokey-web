use std::ops::Range;

use rustybuzz::{ttf_parser, Face, UnicodeBuffer};
use tiny_skia::{Color, FillRule, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Point, Rect, Stroke, Transform};

use crate::{
    caption::{Caption, Word},
    style::{BackgroundShape, HighlightMode, Rgba, Style},
};

/// Straight-alpha RGBA pixels of the caption and their place in the frame, from the top left corner.
pub struct Overlay {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

struct PlacedWord {
    path: Option<Path>,
    bounds: Rect,
}

/// The single source of truth for caption placement. Coordinates are frame pixels from the top left corner,
/// and they describe the block before `transform` rotates it around `center`.
pub struct Layout {
    words: Vec<PlacedWord>,
    line_bounds: Vec<Rect>,
    pub line_count: usize,
    pub bounds: Rect,
    pub center: Point,
    pub scale: f32,
    pub transform: Transform,
}

struct Font {
    family: String,
    bold: bool,
    data: Vec<u8>,
}

/// The first font is used for letters that others lack.
#[derive(Default)]
pub struct Renderer {
    fonts: Vec<Font>,
}

const WIDTH_FRACTION: f32 = 0.88;
const EDGE_MARGIN: f32 = 0.03;
/// Has Greek and rare Latin letters.
const WIDEST: &str = "Inter";
const SYMBOLS: &str = "Noto Emoji";

struct Shaped {
    /// In pixels for a font size of 1.
    path: Option<Path>,
    width: f32,
}

impl Renderer {
    pub fn add_font(&mut self, family: &str, bold: bool, data: Vec<u8>) -> bool {
        let valid = Face::from_slice(&data, 0).is_some();
        if valid {
            self.fonts.push(Font { family: family.to_string(), bold, data });
        }
        valid
    }

    /// Fonts a person can choose from.
    pub fn families(&self) -> Vec<&str> {
        let mut result: Vec<&str> = self.fonts.iter().map(|font| font.family.as_str()).filter(|&f| f != SYMBOLS).collect();
        result.sort_unstable();
        result.dedup();
        result
    }

    /// The font of the style, the default one, the widest one and the symbols, in the order in which they are tried.
    fn faces(&self, style: &Style) -> Vec<Face<'_>> {
        let pick = |family: &str| {
            let mut fonts: Vec<&Font> = self.fonts.iter().filter(|font| font.family == family).collect();
            fonts.sort_by_key(|font| font.bold != style.bold);
            fonts.first().copied()
        };
        let default = self.fonts.first().map(|font| font.family.as_str()).unwrap_or_default();
        [style.font_family.as_str(), default, WIDEST, SYMBOLS]
            .into_iter()
            .filter_map(pick)
            .filter_map(|font| Face::from_slice(&font.data, 0))
            .collect()
    }

    pub fn layout(&self, words: &[Word], style: &Style, width: u32, height: u32) -> Option<Layout> {
        let faces = self.faces(style);
        let main = faces.first()?;
        let (width, height) = (width as f32, height as f32);
        let shorter = width.min(height);
        if shorter < 1.0 {
            return None;
        }
        let scale = shorter / 1080.0;
        let padding = 28.0 * scale;
        let (sine, cosine) = (style.rotation as f32).to_radians().sin_cos();
        let (sine, cosine) = (sine.abs(), cosine.abs());
        let reach = (width / cosine.max(0.001)).min(height / sine.max(0.001));
        let max_width = reach * WIDTH_FRACTION - 2.0 * padding;

        let shaped: Vec<Shaped> = words
            .iter()
            .map(|word| shape(&faces, &if style.uppercase { word.text.to_uppercase() } else { word.text.clone() }))
            .collect();
        let mut size = style.font_size as f32 * scale;
        let widest = shaped.iter().map(|word| word.width * size).fold(0.0, f32::max);
        if widest > max_width {
            size *= max_width / widest;
        }
        let widths: Vec<f32> = shaped.iter().map(|word| word.width * size).collect();

        // The metrics of some fonts leave no room for accents above capitals.
        let accents = shape(&faces, "ŹŻŚĆÄÊÑąęçy").path.map(|path| path.bounds());
        let units = main.units_per_em() as f32;
        let ascent = (main.ascender() as f32 / units).max(accents.map_or(0.0, |b| 0.04 - b.top())) * size;
        let descent = (-main.descender() as f32 / units).max(accents.map_or(0.0, |b| b.bottom() + 0.04)) * size;
        let line_height = (ascent + descent) * 1.12;
        let has_tiles = style.background_enabled && style.background_shape == BackgroundShape::Words;
        let space = size * shape(&faces, " ").width.max(0.24)
            + style.outline_width as f32 * scale * 0.5
            + size * if has_tiles { 0.26 } else if style.highlight == HighlightMode::Box { 0.12 } else { 0.0 };

        // Near a side edge the lines get shorter, because a full-width block could not move sideways at all.
        let horizontal = style.horizontal_position as f32;
        let side = (2.0 * horizontal.min(1.0 - horizontal)).clamp(0.5, 1.0);
        let limit = (max_width * side).max(widths.iter().copied().fold(0.0, f32::max));
        let lines = break_lines(&widths, space, limit);
        let line_width =
            |line: &Range<usize>| widths[line.clone()].iter().sum::<f32>() + space * line.len().saturating_sub(1) as f32;

        let block_height = lines.len() as f32 * line_height;
        let half_width = lines.iter().map(line_width).fold(0.0, f32::max) / 2.0 + padding;
        let half_height = block_height / 2.0 + padding * 0.6;
        let margin = shorter * EDGE_MARGIN;
        let center = Point::from_xy(
            keep_inside(width * horizontal, width, half_width * cosine + half_height * sine + margin),
            keep_inside(
                height * (1.0 - style.vertical_position as f32),
                height,
                half_width * sine + half_height * cosine + margin,
            ),
        );

        let mut shaped = shaped.into_iter();
        let mut placed = Vec::with_capacity(words.len());
        let mut line_bounds = Vec::with_capacity(lines.len());
        for (row, line) in lines.iter().enumerate() {
            let mut x = center.x - line_width(line) / 2.0;
            let top = center.y - block_height / 2.0 + row as f32 * line_height;
            line_bounds.push(Rect::from_xywh(x, top, line_width(line).max(0.1), line_height)?.outset(padding * 0.8, line_height * 0.02)?);
            let baseline = top + (line_height - ascent - descent) / 2.0 + ascent;
            for (index, word) in line.clone().zip(&mut shaped) {
                let place = Transform::from_row(size, 0.0, 0.0, size, x, baseline);
                placed.push(PlacedWord {
                    path: word.path.and_then(|path| path.transform(place)),
                    bounds: Rect::from_xywh(x, top, widths[index].max(0.1), line_height)?,
                });
                x += widths[index] + space;
            }
        }
        Some(Layout {
            words: placed,
            line_bounds,
            line_count: lines.len(),
            bounds: Rect::from_xywh(center.x - half_width, center.y - half_height, 2.0 * half_width, 2.0 * half_height)?,
            center,
            scale,
            transform: Transform::from_rotate_at(style.rotation as f32, center.x, center.y),
        })
    }

    pub fn render(&self, caption: &Caption, style: &Style, active: Option<usize>, width: u32, height: u32) -> Option<Overlay> {
        let style = caption.style.as_ref().unwrap_or(style);
        let layout = self.layout(&caption.words, style, width, height)?;
        let shadow = style.shadow as f32 * layout.scale;
        let outline = style.outline_width as f32 * layout.scale;
        let reach = outline + 36.0 * shadow + 24.0 * layout.scale + 2.0;
        let area = layout.bounds.transform(layout.transform)?.outset(reach, reach)?;
        let x = area.left().floor().clamp(0.0, width as f32) as u32;
        let y = area.top().floor().clamp(0.0, height as f32) as u32;
        let right = area.right().ceil().clamp(0.0, width as f32) as u32;
        let bottom = area.bottom().ceil().clamp(0.0, height as f32) as u32;
        let mut canvas = Canvas {
            pixmap: Pixmap::new(right.checked_sub(x)?, bottom.checked_sub(y)?)?,
            transform: layout.transform.post_translate(-(x as f32), -(y as f32)),
        };

        if style.background_enabled {
            let (rectangles, radius): (Vec<Rect>, f32) = match style.background_shape {
                BackgroundShape::Block => (vec![layout.bounds], 18.0),
                BackgroundShape::Lines => (layout.line_bounds.clone(), 8.0),
                BackgroundShape::Words => (layout.words.iter().filter_map(tile).collect(), 8.0),
            };
            let mut path = PathBuilder::new();
            for rectangle in rectangles {
                push_rounded(&mut path, rectangle, radius * layout.scale);
            }
            canvas.fill(path.finish().as_ref(), style.background_color, shadow);
        }

        let looks: Vec<Look> = (0..caption.words.len()).map(|index| look(index, caption, style, active)).collect();
        let has_tiles = style.background_enabled && style.background_shape == BackgroundShape::Words;
        for (word, look) in layout.words.iter().zip(&looks) {
            let height = word.bounds.height();
            let mut path = PathBuilder::new();
            match look.mode {
                HighlightMode::Box if has_tiles => push_rounded(&mut path, tile(word)?, 8.0 * layout.scale),
                HighlightMode::Box => push_rounded(&mut path, word.bounds.outset(height * 0.12, 0.0)?, height * 0.18),
                HighlightMode::Marker => push_marker(&mut path, word.bounds),
                _ => continue,
            }
            canvas.fill(path.finish().as_ref(), look.color, 0.0);
        }

        let text_shadow = if style.background_enabled { 0.0 } else { shadow };
        if outline > 0.0 {
            let mut path = PathBuilder::new();
            layout.words.iter().filter_map(|word| word.path.as_ref()).for_each(|word| path.push_path(word));
            canvas.outline(path.finish().as_ref(), style.outline_color, outline, text_shadow);
        }
        for (word, look) in layout.words.iter().zip(&looks) {
            let mut color = match look.mode {
                HighlightMode::Color | HighlightMode::Reveal => look.color,
                _ => style.text_color,
            };
            // Darker but opaque: translucent words got lost on bright footage.
            if look.is_dimmed {
                color = Rgba { red: color.red * 0.62, green: color.green * 0.62, blue: color.blue * 0.62, ..color };
            }
            canvas.fill(word.path.as_ref(), color, if outline > 0.0 { 0.0 } else { text_shadow });
        }
        let pixels = canvas
            .pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect();
        Some(Overlay { x, y, width: canvas.pixmap.width(), height: canvas.pixmap.height(), pixels })
    }
}

fn keep_inside(value: f32, length: f32, margin: f32) -> f32 {
    if margin * 2.0 > length { length / 2.0 } else { value.clamp(margin, length - margin) }
}

/// Padded word rectangles that never touch, for a background under each word.
fn tile(word: &PlacedWord) -> Option<Rect> {
    let height = word.bounds.height();
    word.bounds.outset(height * 0.13, height * -0.03)
}

struct Look {
    mode: HighlightMode,
    color: Rgba,
    is_dimmed: bool,
}

/// How a word looks right now: `mode` differs from `None` only while the word is highlighted.
fn look(index: usize, caption: &Caption, style: &Style, active: Option<usize>) -> Look {
    let own = caption.words[index].highlight;
    let wanted = own.map_or(style.highlight, |own| own.mode);
    let is_on = active == Some(index) || own.is_some_and(|own| own.is_permanent);
    let is_upcoming = active.is_none_or(|active| index > active);
    Look {
        mode: if is_on { wanted } else { HighlightMode::None },
        color: own.map_or(style.highlight_color, |own| own.color),
        is_dimmed: wanted == HighlightMode::Reveal && is_upcoming && !is_on,
    }
}

struct Canvas {
    pixmap: Pixmap,
    transform: Transform,
}

impl Canvas {
    fn fill(&mut self, path: Option<&Path>, color: Rgba, shadow: f32) {
        self.draw(path, color, None, shadow);
    }

    fn outline(&mut self, path: Option<&Path>, color: Rgba, width: f32, shadow: f32) {
        self.draw(path, color, Some(width), shadow);
    }

    fn draw(&mut self, path: Option<&Path>, color: Rgba, outline: Option<f32>, shadow: f32) {
        let Some(path) = path else { return };
        let transform = self.transform;
        let paint_path = |pixmap: &mut Pixmap, color: Color| {
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            paint.set_color(color);
            pixmap.fill_path(path, &paint, FillRule::Winding, transform, None);
            if let Some(width) = outline {
                let stroke = Stroke { width: width * 2.0, line_join: LineJoin::Round, ..Stroke::default() };
                pixmap.stroke_path(path, &paint, &stroke, transform, None);
            }
        };
        if shadow > 0.0 {
            if let Some(mut layer) = Pixmap::new(self.pixmap.width(), self.pixmap.height()) {
                paint_path(&mut layer, Color::BLACK);
                blur(&mut layer, 9.0 * shadow);
                // Drawn without the rotation, so that shadows always fall straight down.
                let down = Transform::from_translate(0.0, 4.0 * shadow);
                let paint = PixmapPaint { opacity: 0.85 * color.alpha as f32, ..PixmapPaint::default() };
                self.pixmap.draw_pixmap(0, 0, layer.as_ref(), &paint, down, None);
            }
        }
        let part = |value: f64| value.clamp(0.0, 1.0) as f32;
        if let Some(color) = Color::from_rgba(part(color.red), part(color.green), part(color.blue), part(color.alpha)) {
            paint_path(&mut self.pixmap, color);
        }
    }
}

/// Three box blurs in each direction look like a Gaussian one. The picture is black, so only alpha matters.
fn blur(pixmap: &mut Pixmap, sigma: f32) {
    let radius = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0).round() as usize;
    if radius == 0 {
        return;
    }
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let mut alpha: Vec<u8> = pixmap.data().iter().skip(3).step_by(4).copied().collect();
    let mut line = vec![0u8; width.max(height)];
    for _ in 0..3 {
        for y in 0..height {
            blur_line(&mut alpha, &mut line, y * width, 1, width, radius);
        }
        for x in 0..width {
            blur_line(&mut alpha, &mut line, x, width, height, radius);
        }
    }
    for (pixel, alpha) in pixmap.data_mut().chunks_exact_mut(4).zip(alpha) {
        pixel.copy_from_slice(&[0, 0, 0, alpha]);
    }
}

fn blur_line(alpha: &mut [u8], line: &mut [u8], start: usize, step: usize, count: usize, radius: usize) {
    let size = 2 * radius as u32 + 1;
    for (index, value) in line[..count].iter_mut().enumerate() {
        *value = alpha[start + index * step];
    }
    let mut sum: u32 = line[..count.min(radius)].iter().map(|&value| value as u32).sum();
    for index in 0..count {
        if index + radius < count {
            sum += line[index + radius] as u32;
        }
        if index > radius {
            sum -= line[index - radius - 1] as u32;
        }
        alpha[start + index * step] = ((sum + size / 2) / size) as u8;
    }
}

fn push_rounded(path: &mut PathBuilder, rect: Rect, radius: f32) {
    let radius = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let curve = radius * 0.5523;
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    path.move_to(left + radius, top);
    path.line_to(right - radius, top);
    path.cubic_to(right - radius + curve, top, right, top + radius - curve, right, top + radius);
    path.line_to(right, bottom - radius);
    path.cubic_to(right, bottom - radius + curve, right - radius + curve, bottom, right - radius, bottom);
    path.line_to(left + radius, bottom);
    path.cubic_to(left + radius - curve, bottom, left, bottom - radius + curve, left, bottom - radius);
    path.line_to(left, top + radius);
    path.cubic_to(left, top + radius - curve, left + radius - curve, top, left + radius, top);
    path.close();
}

/// A slightly slanted band, like a stroke of a highlighter.
fn push_marker(path: &mut PathBuilder, word: Rect) {
    let height = word.height();
    let (left, right) = (word.left() - height * 0.1, word.right() + height * 0.1);
    let (top, bottom) = (word.bottom() - height * 0.83, word.bottom() - height * 0.13);
    let tilt = height * 0.05;
    path.move_to(left, bottom);
    path.line_to(right - tilt, bottom - tilt);
    path.line_to(right, top);
    path.line_to(left + tilt, top + tilt);
    path.close();
}

/// A word is drawn whole with the first font that has all its characters.
fn shape(faces: &[Face], text: &str) -> Shaped {
    let covers = |face: &&Face| {
        text.chars().all(|c| matches!(c, '\u{200D}' | '\u{FE0E}' | '\u{FE0F}') || face.glyph_index(c).is_some())
    };
    let whole = faces.iter().find(covers);
    let mut outline = Outline { builder: PathBuilder::new(), x: 0.0, scale: 0.0, y: 0.0 };
    let mut width = 0.0;
    let mut add = |face: &Face, text: &str| {
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        let glyphs = rustybuzz::shape(face, &[], buffer);
        outline.scale = 1.0 / face.units_per_em() as f32;
        for (info, position) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
            // Glyph 0 is the "missing character" box; an empty place looks better in a video.
            if info.glyph_id == 0 {
                continue;
            }
            outline.x = width + position.x_offset as f32 * outline.scale;
            outline.y = position.y_offset as f32 * outline.scale;
            face.outline_glyph(ttf_parser::GlyphId(info.glyph_id as u16), &mut outline);
            width += position.x_advance as f32 * outline.scale;
        }
    };
    match (whole, faces.first()) {
        (Some(face), _) => add(face, text),
        (None, Some(main)) => {
            for c in text.chars() {
                let face = faces.iter().find(|face| face.glyph_index(c).is_some()).unwrap_or(main);
                add(face, c.encode_utf8(&mut [0; 4]));
            }
        }
        _ => {}
    }
    Shaped { path: outline.builder.finish(), width }
}

struct Outline {
    builder: PathBuilder,
    x: f32,
    y: f32,
    scale: f32,
}

impl Outline {
    fn place(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, -self.y - y * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.place(x, y);
        self.builder.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.place(x, y);
        self.builder.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.place(x1, y1), self.place(x, y));
        self.builder.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.place(x1, y1), self.place(x2, y2), self.place(x, y));
        self.builder.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.builder.close();
    }
}

/// The fewest lines, with widths as even as possible.
fn break_lines(widths: &[f32], space: f32, max_width: f32) -> Vec<Range<usize>> {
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
