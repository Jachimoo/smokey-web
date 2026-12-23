use smokey_core::{caption::Word, render::{Renderer, Style}, segment, srt};

fn renderer() -> Renderer {
    Renderer::new(include_bytes!("../../../web/public/NunitoSans-Bold.ttf").to_vec()).unwrap()
}

fn words(text: &str) -> Vec<Word> {
    text.split(' ').enumerate().map(|(i, t)| Word::new(t, i as f64, i as f64 + 1.0)).collect()
}

#[test]
fn matches_the_swift_app() {
    #[derive(serde::Deserialize)]
    struct Transcript { words: Vec<Word> }
    let transcript: Transcript = serde_json::from_str(include_str!("fixtures/words.json")).unwrap();
    let renderer = renderer();
    let captions = segment::segment(&transcript.words, segment::Options::default(), |slice| {
        renderer.layout(slice, &Style::LANTERN, 1920, 1080).lines
    });
    assert_eq!(srt::format(&captions).trim(), include_str!("fixtures/swift.srt").trim());
}

#[test]
fn text_stays_inside_every_frame() {
    let renderer = renderer();
    for (width, height) in [(1920, 1080), (1080, 1920), (320, 240), (3840, 2160)] {
        for text in ["Żółć", "Zażółć gęślą jaźń ŹŻŚĆ dzisiaj", "Konstantynopolitańczykowianeczkaaaaaaaaaaaaaaaaaaaaaaaaaaa"] {
            let overlay = renderer.render(&words(text), Some(0), &Style::LANTERN, width, height).unwrap();
            assert!(overlay.x > 0 && overlay.x + overlay.width < width, "{text} {width}");
            assert!(overlay.y > 0 && overlay.y + overlay.height < height, "{text} {height}");
            let row = overlay.width as usize * 4;
            let edge = |pixels: &[u8]| pixels.chunks(4).all(|pixel| pixel[3] == 0);
            assert!(edge(&overlay.pixels[..row]) && edge(&overlay.pixels[overlay.pixels.len() - row..]), "{text} is cut off");
        }
    }
}

#[test]
fn only_the_active_word_is_highlighted() {
    let renderer = renderer();
    let count = |active| {
        let overlay = renderer.render(&words("little yellow boat"), active, &Style::LANTERN, 1920, 1080).unwrap();
        overlay.pixels.chunks(4).filter(|pixel| pixel[..3] == Style::LANTERN.highlight && pixel[3] == 255).count()
    };
    assert_eq!(count(None), 0);
    assert!(count(Some(1)) > 1000);
}

#[test]
fn unusual_input_does_not_panic() {
    let renderer = renderer();
    assert!(renderer.render(&[], None, &Style::LANTERN, 1920, 1080).is_some_and(|o| o.pixels.iter().all(|&p| p == 0)));
    assert!(renderer.render(&words("🚤 日本語 ok"), Some(0), &Style::LANTERN, 1920, 1080).is_some());
    assert!(renderer.render(&words("ok"), None, &Style::LANTERN, 0, 0).is_none());
    assert!(Renderer::new(vec![1, 2, 3]).is_none());
}

#[test]
fn the_font_covers_the_offered_languages() {
    let font = include_bytes!("../../../web/public/NunitoSans-Bold.ttf");
    let face = rustybuzz::Face::from_slice(font, 0).unwrap();
    let missing: String = "ąćęłńóśźżĄĆĘŁŃÓŚŹŻäöüßàâçéèêëîïôûùÿœñáíúìòãõěščřžýůďťňľĺŕåøæіїєґыэюяжщ„”«»—…"
        .chars()
        .filter(|&c| face.glyph_index(c).is_none())
        .collect();
    assert_eq!(missing, "");
}
