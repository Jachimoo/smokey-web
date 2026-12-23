use smokey_core::{
    caption::{sanitize, Caption, Word},
    edit::{self, Edge},
    render::{self, Renderer, Style},
    segment, srt,
};
use wasm_bindgen::prelude::*;

const UNDO_LIMIT: usize = 100;

#[wasm_bindgen]
pub struct Engine {
    renderer: Renderer,
    style: Style,
    captions: Vec<Caption>,
    undo: Vec<Vec<Caption>>,
    width: u32,
    height: u32,
    duration: f64,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(font: Vec<u8>) -> Result<Engine, JsError> {
        let renderer = Renderer::new(font).ok_or_else(|| JsError::new("The caption font could not be read."))?;
        Ok(Engine {
            renderer,
            style: Style::LANTERN,
            captions: Vec::new(),
            undo: Vec::new(),
            width: 0,
            height: 0,
            duration: 0.0,
        })
    }

    #[wasm_bindgen(js_name = openVideo)]
    pub fn open_video(&mut self, width: u32, height: u32, duration: f64) {
        (self.width, self.height, self.duration) = (width, height, duration);
        self.captions.clear();
        self.undo.clear();
    }

    /// Takes `{ text, start, end }[]`.
    #[wasm_bindgen(js_name = setWords)]
    pub fn set_words(&mut self, words: JsValue) -> Result<(), JsError> {
        let words: Vec<Word> = serde_wasm_bindgen::from_value(words)?;
        let words = sanitize(words, self.duration);
        let captions = segment::segment(&words, segment::Options::default(), |slice| {
            self.renderer.layout(slice, &self.style, self.width, self.height).lines
        });
        self.change(|current| *current = captions);
        for caption in &mut self.captions {
            caption.end = caption.end.min(self.duration.max(caption.start));
        }
        Ok(())
    }

    pub fn captions(&self) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(&self.captions)?)
    }

    #[wasm_bindgen(js_name = setText)]
    pub fn set_text(&mut self, index: usize, text: &str) {
        self.change(|captions| {
            if let Some(caption) = captions.get_mut(index) {
                edit::set_text(caption, text);
            }
        });
    }

    #[wasm_bindgen(js_name = moveEdge)]
    pub fn move_edge(&mut self, index: usize, is_start: bool, time: f64) {
        let duration = self.duration;
        let edge = if is_start { Edge::Start } else { Edge::End };
        self.change(|captions| edit::resize(captions, index, edge, time, duration));
    }

    pub fn remove(&mut self, index: usize) {
        self.change(|captions| {
            if index < captions.len() {
                captions.remove(index);
            }
        });
    }

    pub fn undo(&mut self) -> bool {
        self.undo.pop().map(|captions| self.captions = captions).is_some()
    }

    pub fn srt(&self) -> String {
        srt::format(&self.captions)
    }

    /// The caption and its active word at this time, or nothing.
    pub fn at(&self, time: f64) -> Option<Vec<u32>> {
        let index = self.captions.iter().position(|caption| caption.contains(time))?;
        Some(vec![index as u32, self.captions[index].active_word(time)? as u32])
    }

    pub fn render(&self, caption: usize, word: usize) -> Option<Overlay> {
        let words = &self.captions.get(caption)?.words;
        self.renderer.render(words, Some(word), &self.style, self.width, self.height).map(Overlay)
    }
}

impl Engine {
    fn change(&mut self, action: impl FnOnce(&mut Vec<Caption>)) {
        let before = self.captions.clone();
        action(&mut self.captions);
        if self.captions != before {
            self.undo.push(before);
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
    }
}

#[wasm_bindgen]
pub struct Overlay(render::Overlay);

#[wasm_bindgen]
impl Overlay {
    #[wasm_bindgen(getter)]
    pub fn x(&self) -> u32 {
        self.0.x
    }
    #[wasm_bindgen(getter)]
    pub fn y(&self) -> u32 {
        self.0.y
    }
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.0.width
    }
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.0.height
    }
    pub fn pixels(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0.pixels)
    }
}

/// Start and end sample of every piece, one after another.
#[wasm_bindgen(js_name = speechPieces)]
pub fn speech_pieces(samples: &[f32], rate: usize) -> Vec<u32> {
    smokey_core::audio::pieces(samples, rate).into_iter().flat_map(|(from, to)| [from as u32, to as u32]).collect()
}

#[wasm_bindgen]
pub fn peaks(samples: &[f32], size: usize) -> Vec<f32> {
    smokey_core::audio::peaks(samples, size)
}
