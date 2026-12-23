use serde::{de::DeserializeOwned, Serialize};
use smokey_core::{
    document::{Document, ProjectError},
    edit::Edge,
    fonts::FONTS,
    render,
    style::presets,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Default)]
pub struct Engine(Document);

fn to_js(value: &(impl Serialize + ?Sized)) -> Result<JsValue, JsError> {
    Ok(serde_wasm_bindgen::to_value(value)?)
}

fn from_js<T: DeserializeOwned>(value: JsValue) -> Result<T, JsError> {
    Ok(serde_wasm_bindgen::from_value(value)?)
}

fn project_error(error: ProjectError) -> JsError {
    JsError::new(match error {
        ProjectError::Invalid => "invalid",
        ProjectError::Newer => "newer",
    })
}

/// `group` joins the changes of one gesture into one undo step; 0 is a change of its own.
#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Engine {
        Engine::default()
    }

    #[wasm_bindgen(js_name = addFont)]
    pub fn add_font(&mut self, family: &str, bold: bool, data: Vec<u8>) -> bool {
        self.0.renderer.add_font(family, bold, data)
    }

    pub fn families(&self) -> Vec<String> {
        self.0.renderer.families().into_iter().map(String::from).collect()
    }

    #[wasm_bindgen(js_name = openVideo)]
    pub fn open_video(&mut self, width: u32, height: u32, duration: f64) {
        self.0.open_video(width, height, duration);
    }

    // Captions

    pub fn captions(&self) -> Result<JsValue, JsError> {
        to_js(self.0.captions())
    }

    #[wasm_bindgen(js_name = setWords)]
    pub fn set_words(&mut self, words: JsValue) -> Result<(), JsError> {
        self.0.set_words(from_js(words)?);
        Ok(())
    }

    pub fn options(&self) -> Result<JsValue, JsError> {
        to_js(&self.0.options)
    }

    #[wasm_bindgen(js_name = setOptions)]
    pub fn set_options(&mut self, max_words: usize, max_lines: usize) {
        (self.0.options.max_words, self.0.options.max_lines) = (max_words, max_lines);
    }

    #[wasm_bindgen(js_name = splitAgain)]
    pub fn split_again(&mut self) {
        self.0.split_again();
    }

    #[wasm_bindgen(js_name = setText)]
    pub fn set_text(&mut self, index: usize, text: &str, group: u32) {
        self.0.set_text(index, text, group);
    }

    #[wasm_bindgen(js_name = setWord)]
    pub fn set_word(&mut self, index: usize, word: usize, text: &str, group: u32) {
        self.0.set_word(index, word, text, group);
    }

    #[wasm_bindgen(js_name = moveEdge)]
    pub fn move_edge(&mut self, index: usize, is_start: bool, time: f64, group: u32) {
        self.0.resize(index, if is_start { Edge::Start } else { Edge::End }, time, group);
    }

    pub fn shift(&mut self, index: usize, start: f64, group: u32) {
        self.0.shift(index, start, group);
    }

    #[wasm_bindgen(js_name = moveWord)]
    pub fn move_word(&mut self, index: usize, word: usize, time: f64, group: u32) {
        self.0.move_word(index, word, time, group);
    }

    pub fn split(&mut self, index: usize, word: usize) -> bool {
        self.0.split(index, word)
    }

    #[wasm_bindgen(js_name = splitPoint)]
    pub fn split_point(&self, index: usize, time: f64) -> Option<usize> {
        self.0.split_point(index, time)
    }

    pub fn insert(&mut self, text: &str, time: f64) -> Option<usize> {
        self.0.insert(text, time)
    }

    #[wasm_bindgen(js_name = canInsert)]
    pub fn can_insert(&self, time: f64) -> bool {
        self.0.can_insert(time)
    }

    #[wasm_bindgen(js_name = mergeWithNext)]
    pub fn merge_with_next(&mut self, index: usize) {
        self.0.merge_with_next(index);
    }

    pub fn remove(&mut self, index: usize) {
        self.0.remove(index);
    }

    #[wasm_bindgen(js_name = removeWord)]
    pub fn remove_word(&mut self, index: usize, word: usize) {
        self.0.remove_word(index, word);
    }

    pub fn undo(&mut self) -> bool {
        self.0.undo()
    }

    pub fn redo(&mut self) -> bool {
        self.0.redo()
    }

    #[wasm_bindgen(getter, js_name = canUndo)]
    pub fn can_undo(&self) -> bool {
        self.0.can_undo()
    }

    #[wasm_bindgen(getter, js_name = canRedo)]
    pub fn can_redo(&self) -> bool {
        self.0.can_redo()
    }

    #[wasm_bindgen(getter, js_name = isDirty)]
    pub fn is_dirty(&self) -> bool {
        self.0.is_dirty()
    }

    // Style. Without a caption these read and change the style of the whole video.

    pub fn style(&self, caption: Option<usize>) -> Result<JsValue, JsError> {
        to_js(self.0.style(caption))
    }

    #[wasm_bindgen(js_name = setStyle)]
    pub fn set_style(&mut self, caption: Option<usize>, style: JsValue, group: u32) -> Result<(), JsError> {
        self.0.set_style(caption, from_js(style)?, group);
        Ok(())
    }

    #[wasm_bindgen(js_name = removeStyle)]
    pub fn remove_style(&mut self, index: usize) {
        self.0.remove_style(index);
    }

    #[wasm_bindgen(js_name = presetNames)]
    pub fn preset_names() -> Vec<String> {
        presets().iter().map(|preset| preset.name.to_string()).collect()
    }

    #[wasm_bindgen(js_name = applyPreset)]
    pub fn apply_preset(&mut self, caption: Option<usize>, preset: usize) {
        if let Some(preset) = presets().get(preset) {
            self.0.apply(caption, preset);
        }
    }

    #[wasm_bindgen(js_name = currentPreset)]
    pub fn current_preset(&self, caption: Option<usize>) -> Option<usize> {
        presets().iter().position(|preset| self.0.style(caption).matches(preset))
    }

    #[wasm_bindgen(js_name = presetSample)]
    pub fn preset_sample(&self, preset: usize, text: &str) -> Option<Overlay> {
        self.0.sample(presets().get(preset)?, text).map(Overlay)
    }

    #[wasm_bindgen(js_name = setHighlight)]
    pub fn set_highlight(&mut self, index: usize, word: usize, highlight: JsValue, group: u32) -> Result<(), JsError> {
        self.0.set_highlight(index, word, from_js(highlight)?, group);
        Ok(())
    }

    // Pictures and files

    /// The caption and its active word at this time, or nothing.
    pub fn at(&self, time: f64) -> Option<Vec<u32>> {
        self.0.at(time).map(|(caption, word)| vec![caption as u32, word as u32])
    }

    pub fn render(&self, caption: usize, word: usize) -> Option<Overlay> {
        self.0.render(caption, word).map(Overlay)
    }

    /// Center, width and height of the caption block in frame pixels, before its rotation.
    pub fn block(&self, caption: usize) -> Option<Vec<f32>> {
        let layout = self.0.layout(caption)?;
        Some(vec![layout.center.x, layout.center.y, layout.bounds.width(), layout.bounds.height()])
    }

    pub fn srt(&self) -> String {
        self.0.srt()
    }

    pub fn save(
        &self, video: &str, relative: Option<String>, language: Option<String>, id: &js_sys::Function,
    ) -> Result<String, JsError> {
        let id = || id.call0(&JsValue::NULL).ok().and_then(|id| id.as_string()).unwrap_or_default();
        Ok(self.0.save(video, relative, language, id)?)
    }

    #[wasm_bindgen(js_name = markSaved)]
    pub fn mark_saved(&mut self) {
        self.0.mark_saved();
    }

    /// Throws "invalid" or "newer".
    #[wasm_bindgen(js_name = projectInfo)]
    pub fn project_info(text: &str) -> Result<JsValue, JsError> {
        to_js(&Document::read_info(text).map_err(project_error)?)
    }

    #[wasm_bindgen(js_name = openProject)]
    pub fn open_project(&mut self, text: &str) -> Result<(), JsError> {
        self.0.open(text).map_err(project_error)
    }
}

#[wasm_bindgen(js_name = fontFiles)]
pub fn font_files() -> Result<JsValue, JsError> {
    to_js(&FONTS)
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
