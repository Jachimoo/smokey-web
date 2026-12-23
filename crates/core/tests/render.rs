use smokey_core::{
    caption::{Caption, Word, WordHighlight},
    fonts::FONTS,
    render::{Overlay, Renderer},
    segment, srt,
    style::{presets, HighlightMode, Rgba, Style},
};

fn renderer() -> Renderer {
    let mut renderer = Renderer::default();
    for (family, bold, file) in FONTS {
        let data = std::fs::read(format!("{}/../../web/public/fonts/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(renderer.add_font(family, bold, data), "{file}");
    }
    renderer
}

fn caption(text: &str) -> Caption {
    let words: Vec<Word> = text.split(' ').enumerate().map(|(i, t)| Word::new(t, i as f64, i as f64 + 1.0)).collect();
    Caption::new(0.0, words.len() as f64, words)
}

fn plain() -> Style {
    presets().swap_remove(0).style
}

fn count(overlay: &Overlay, color: Rgba) -> usize {
    let near = |a: u8, b: f64| (a as f64 - b * 255.0).abs() < 3.0;
    overlay.pixels.chunks(4).filter(|p| near(p[0], color.red) && near(p[1], color.green) && near(p[2], color.blue) && p[3] > 250).count()
}

#[test]
fn splits_like_the_swift_app() {
    #[derive(serde::Deserialize)]
    struct Transcript { words: Vec<Word> }
    let transcript: Transcript = serde_json::from_str(include_str!("fixtures/words.json")).unwrap();
    let renderer = renderer();
    let captions = segment::segment(&transcript.words, segment::Options::default(), |slice| {
        renderer.layout(slice, &plain(), 1920, 1080).unwrap().line_count
    });
    assert_eq!(srt::format(&captions).trim(), include_str!("fixtures/swift.srt").trim());
}

#[test]
fn text_stays_inside_every_frame_in_every_style() {
    let renderer = renderer();
    for (width, height) in [(1920, 1080), (1080, 1920), (320, 240)] {
        for preset in presets() {
            for (horizontal, vertical, rotation) in [(0.5, 0.1, 0.0), (0.0, 0.0, 0.0), (1.0, 1.0, 30.0), (0.5, 0.5, 90.0)] {
                for text in ["Zażółć gęślą jaźń ŹŻŚĆ dzisiaj", "Konstantynopolitańczykowianeczka"] {
                    let style = Style { horizontal_position: horizontal, vertical_position: vertical, rotation, shadow: 0.0, ..preset.style.clone() };
                    let overlay = renderer.render(&caption(text), &style, Some(0), width, height).unwrap();
                    let row = overlay.width as usize * 4;
                    let clear = |mut pixels: std::iter::StepBy<std::slice::Iter<u8>>| pixels.all(|&alpha| alpha == 0);
                    let alpha = &overlay.pixels[3..];
                    let label = format!("{} {width}x{height} {horizontal} {vertical} {rotation} {text}", preset.name);
                    assert!(clear(alpha[..row - 3].iter().step_by(4)), "top {label}");
                    assert!(clear(alpha[alpha.len() + 3 - row..].iter().step_by(4)), "bottom {label}");
                    assert!(clear(alpha.iter().step_by(row)), "left {label}");
                    assert!(clear(alpha[row - 4..].iter().step_by(row)), "right {label}");
                }
            }
        }
    }
}

#[test]
fn highlights_follow_the_word_unless_it_has_its_own() {
    let renderer = renderer();
    let yellow = plain().highlight_color;
    let red = Rgba::hex(0xFF0000);
    let mut caption = caption("little yellow boat");
    let render = |caption: &Caption, active| renderer.render(caption, &plain(), active, 1920, 1080).unwrap();
    assert_eq!(count(&render(&caption, None), yellow), 0);
    assert!(count(&render(&caption, Some(1)), yellow) > 1000);
    caption.words[2].highlight = Some(WordHighlight { mode: HighlightMode::Box, color: red, is_permanent: true });
    assert!(count(&render(&caption, Some(0)), red) > 1000);
    caption.words[2].highlight = Some(WordHighlight { mode: HighlightMode::Color, color: red, is_permanent: false });
    assert_eq!(count(&render(&caption, Some(0)), red), 0);
    assert!(count(&render(&caption, Some(2)), red) > 1000);
}

#[test]
fn every_preset_has_its_font_and_colors() {
    let renderer = renderer();
    let families = renderer.families();
    assert!(!families.contains(&"Noto Emoji"));
    for preset in presets() {
        assert!(families.contains(&preset.style.font_family.as_str()), "{}", preset.name);
        let overlay = renderer.render(&caption("Yellow boat"), &preset.style, Some(1), 1920, 1080).unwrap();
        assert!(count(&overlay, preset.style.text_color) > 500, "{} text", preset.name);
        if preset.style.highlight != HighlightMode::None {
            assert!(count(&overlay, preset.style.highlight_color) > 500, "{} highlight", preset.name);
        }
    }
}

#[test]
fn letters_missing_in_a_font_come_from_another_one() {
    let renderer = renderer();
    let text = |style: &Style, text: &str| count(&renderer.render(&caption(text), style, None, 1920, 1080).unwrap(), style.text_color);
    for mut preset in presets() {
        preset.style.highlight = HighlightMode::None;
        for word in ["Привіт", "🚤", "łódź🚤", "Καλημέρα", "ĐườngẤm"] {
            assert!(text(&preset.style, word) > 300, "{} {word}", preset.name);
        }
    }
}

#[test]
fn unusual_input_does_not_panic() {
    let renderer = renderer();
    let empty = Caption::new(0.0, 1.0, Vec::new());
    assert!(renderer.render(&empty, &plain(), None, 1920, 1080).is_some_and(|o| o.pixels.iter().all(|&p| p == 0)));
    assert!(renderer.render(&caption("日本語 \u{200D} ok"), &plain(), Some(9), 1920, 1080).is_some());
    assert!(renderer.render(&caption("ok"), &plain(), None, 0, 0).is_none());
    assert!(Renderer::default().render(&caption("ok"), &plain(), None, 1920, 1080).is_none());
    assert!(!Renderer::default().add_font("x", true, vec![1, 2, 3]));
    let odd = Style { font_family: "No such font".into(), font_size: 100000.0, horizontal_position: 7.0, ..plain() };
    assert!(renderer.render(&caption("ok"), &odd, None, 1920, 1080).is_some());
}

#[test]
fn every_offered_language_can_be_drawn() {
    let renderer = renderer();
    let samples = "őű ăâîșț ğışİ ðþæ ķļņģ āēīū ėįųūž đćčšž ľĺŕôä ñç·l ŵŷ ấềữợđơư ёъыэ ґєії љњћџђј ѓќѕ ўі ώϊάέήίόύςΩ ø å õ ã ß";
    let blank = renderer.layout(&[Word::new("", 0.0, 1.0)], &plain(), 1920, 1080).unwrap().bounds.width();
    for letter in samples.chars().filter(|c| !c.is_whitespace()) {
        for text in [letter.to_string(), letter.to_uppercase().collect()] {
            let width = renderer.layout(&[Word::new(text.as_str(), 0.0, 1.0)], &plain(), 1920, 1080).unwrap().bounds.width();
            assert!(width > blank + 1.0, "{text}");
        }
    }
}
