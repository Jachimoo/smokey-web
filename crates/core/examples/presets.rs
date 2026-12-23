//! Draws every preset on one picture: cargo run --release --example presets -- out.png "Some text to draw"
use smokey_core::{caption::{Caption, Word}, fonts::FONTS, render::Renderer, style::presets};
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform, ColorU8};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let output = arguments.next().unwrap_or("presets.png".into());
    let text = arguments.next().unwrap_or("Żółta łódź płynie dziś".into());
    let mut renderer = Renderer::default();
    for (family, bold, file) in FONTS {
        let path = format!("{}/../../web/public/fonts/{file}", env!("CARGO_MANIFEST_DIR"));
        renderer.add_font(family, bold, std::fs::read(path).unwrap());
    }
    let (width, height) = (960, 300);
    let mut sheet = Pixmap::new(width * 2, height * 7).unwrap();
    sheet.fill(Color::from_rgba8(84, 107, 120, 255));
    let words: Vec<Word> = text.split(' ').enumerate().map(|(i, t)| Word::new(t, i as f64, i as f64 + 1.0)).collect();
    let caption = Caption::new(0.0, words.len() as f64, words);
    for (index, mut preset) in presets().into_iter().enumerate() {
        preset.style.vertical_position = 0.5;
        preset.style.font_size *= 1.8;
        preset.style.outline_width *= 1.8;
        let started = std::time::Instant::now();
        let overlay = renderer.render(&caption, &preset.style, Some(1), width, height).unwrap();
        eprintln!("{:12} {:?}", preset.name, started.elapsed());
        let mut picture = Pixmap::new(overlay.width, overlay.height).unwrap();
        for (pixel, color) in picture.pixels_mut().iter_mut().zip(overlay.pixels.chunks(4)) {
            *pixel = ColorU8::from_rgba(color[0], color[1], color[2], color[3]).premultiply();
        }
        let (x, y) = (index as u32 % 2 * width + overlay.x, index as u32 / 2 * height + overlay.y);
        sheet.draw_pixmap(x as i32, y as i32, picture.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    sheet.save_png(output).unwrap();
}
