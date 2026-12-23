use serde::{Deserialize, Serialize};

use crate::{
    caption::{sanitize, Caption, Word, WordHighlight},
    edit::{self, Edge},
    render::{Layout, Overlay, Renderer},
    segment::{self, Options},
    srt,
    style::{HighlightMode, Preset, Style},
};

const VERSION: u32 = 1;
const UNDO_LIMIT: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    captions: Vec<Caption>,
    style: Style,
}

/// The JSON file of the Swift app. Both apps can open each other's projects.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    version: u32,
    video_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    video_relative_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    segmentation: Options,
    style: Style,
    captions: Vec<SavedCaption>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedCaption {
    /// The Swift app needs it; here captions are known by their place.
    id: String,
    #[serde(flatten)]
    caption: Caption,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub video_path: String,
    pub video_relative_path: Option<String>,
    pub video_name: String,
    pub language: Option<String>,
}

#[derive(Default)]
pub struct Document {
    pub renderer: Renderer,
    pub options: Options,
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    state: State,
    saved: State,
    undo: Vec<State>,
    redo: Vec<State>,
    /// Changes of one drag, one slider move or one typing session share a number and become one undo step.
    /// Every change of a group starts from the state before the group.
    group: u32,
}

impl Document {
    pub fn captions(&self) -> &[Caption] {
        &self.state.captions
    }

    pub fn open_video(&mut self, width: u32, height: u32, duration: f64) {
        (self.width, self.height, self.duration) = (width, height, duration);
        let style = self.state.style.clone();
        self.reset(State { captions: Vec::new(), style });
    }

    fn reset(&mut self, state: State) {
        self.saved = state.clone();
        self.state = state;
        self.undo.clear();
        self.redo.clear();
        self.group = 0;
    }

    fn change<T>(&mut self, group: u32, action: impl FnOnce(&mut State) -> T) -> T {
        if group != 0 && group == self.group {
            if let Some(before) = self.undo.pop() {
                self.state = before;
            }
        }
        let before = self.state.clone();
        let result = action(&mut self.state);
        self.group = 0;
        if self.state != before {
            self.undo.push(before);
            self.redo.clear();
            self.group = group;
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        result
    }

    fn change_caption(&mut self, index: usize, group: u32, action: impl FnOnce(&mut Caption)) {
        self.change(group, |state| state.captions.get_mut(index).map(action));
    }

    pub fn undo(&mut self) -> bool {
        self.group = 0;
        let Some(state) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.state, state));
        true
    }

    pub fn redo(&mut self) -> bool {
        self.group = 0;
        let Some(state) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.state, state));
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.state != self.saved
    }

    // Captions

    fn segment(&self, words: &[Word]) -> Vec<Caption> {
        let mut captions = segment::segment(words, self.options, |slice| {
            self.renderer.layout(slice, &self.state.style, self.width, self.height).map_or(1, |layout| layout.line_count)
        });
        for caption in &mut captions {
            caption.end = caption.end.min(self.duration).max(caption.start);
        }
        captions
    }

    pub fn set_words(&mut self, words: Vec<Word>) {
        let captions = self.segment(&sanitize(words, self.duration));
        self.change(0, |state| state.captions = captions);
    }

    /// Splits all captions again with the current options. Texts and own styles stay.
    pub fn split_again(&mut self) {
        let old = self.state.captions.clone();
        let words: Vec<Word> = old.iter().flat_map(|caption| caption.words.clone()).collect();
        let mut captions = self.segment(&words);
        edit::inherit_styles(&mut captions, &old);
        self.change(0, |state| state.captions = captions);
    }

    pub fn set_text(&mut self, index: usize, text: &str, group: u32) {
        self.change_caption(index, group, |caption| edit::set_text(caption, text));
    }

    pub fn set_word(&mut self, index: usize, word: usize, text: &str, group: u32) {
        self.change_caption(index, group, |caption| edit::set_word(caption, word, text));
    }

    pub fn resize(&mut self, index: usize, edge: Edge, time: f64, group: u32) {
        let duration = self.duration;
        self.change(group, |state| edit::resize(&mut state.captions, index, edge, time, duration));
    }

    pub fn shift(&mut self, index: usize, start: f64, group: u32) {
        let duration = self.duration;
        self.change(group, |state| edit::shift(&mut state.captions, index, start, duration));
    }

    pub fn move_word(&mut self, index: usize, word: usize, time: f64, group: u32) {
        self.change_caption(index, group, |caption| edit::move_word(caption, word, time));
    }

    pub fn split(&mut self, index: usize, word: usize) -> bool {
        self.change(0, |state| edit::split(&mut state.captions, index, word))
    }

    pub fn split_point(&self, index: usize, time: f64) -> Option<usize> {
        edit::split_point(self.state.captions.get(index)?, time)
    }

    pub fn insert(&mut self, text: &str, time: f64) -> Option<usize> {
        let duration = self.duration;
        self.change(0, |state| edit::insert(&mut state.captions, text, time, duration))
    }

    pub fn can_insert(&self, time: f64) -> bool {
        edit::insert(&mut self.state.captions.clone(), "a", time, self.duration).is_some()
    }

    pub fn merge_with_next(&mut self, index: usize) {
        self.change(0, |state| edit::merge_with_next(&mut state.captions, index));
    }

    pub fn remove(&mut self, index: usize) {
        self.change(0, |state| {
            if index < state.captions.len() {
                state.captions.remove(index);
            }
        });
    }

    pub fn remove_word(&mut self, index: usize, word: usize) {
        self.change(0, |state| edit::remove_word(&mut state.captions, index, word));
    }

    // Style. `caption` is the one with its own style, or nothing for the whole video.

    pub fn style(&self, caption: Option<usize>) -> &Style {
        caption.and_then(|index| self.state.captions.get(index)?.style.as_ref()).unwrap_or(&self.state.style)
    }

    pub fn set_style(&mut self, caption: Option<usize>, style: Style, group: u32) {
        match caption {
            Some(index) => self.change_caption(index, group, |caption| caption.style = Some(style)),
            None => self.change(group, |state| state.style = style),
        }
    }

    pub fn apply(&mut self, caption: Option<usize>, preset: &Preset) {
        let style = self.style(caption).applying(preset);
        self.set_style(caption, style, 0);
    }

    pub fn remove_style(&mut self, index: usize) {
        self.change_caption(index, 0, |caption| caption.style = None);
    }

    pub fn set_highlight(&mut self, index: usize, word: usize, highlight: Option<WordHighlight>, group: u32) {
        self.change_caption(index, group, |caption| {
            if let Some(word) = caption.words.get_mut(word) {
                word.highlight = highlight;
            }
        });
    }

    // Pictures and files

    /// The caption and its active word at this time.
    pub fn at(&self, time: f64) -> Option<(usize, usize)> {
        let index = self.state.captions.iter().position(|caption| caption.contains(time))?;
        Some((index, self.state.captions[index].active_word(time)?))
    }

    pub fn render(&self, index: usize, word: usize) -> Option<Overlay> {
        self.renderer.render(self.state.captions.get(index)?, &self.state.style, Some(word), self.width, self.height)
    }

    /// A picture of a preset in the size of a button.
    pub fn sample(&self, preset: &Preset, text: &str) -> Option<Overlay> {
        let (width, height) = (640, 220);
        let zoom = 1.75 * 1080.0 / height as f64;
        let mut style = Style { vertical_position: 0.5, ..preset.style.clone() };
        style.font_size *= zoom;
        style.outline_width *= zoom;
        let words = text.split_whitespace().map(|word| Word::new(word, 0.0, 1.0)).collect();
        let caption = Caption::new(0.0, 1.0, words);
        while self.renderer.layout(&caption.words, &style, width, height)?.line_count > 1 {
            style.font_size *= 0.92;
        }
        let active = if style.highlight == HighlightMode::Reveal { 0 } else { 1 };
        self.renderer.render(&caption, &style, Some(active), width, height)
    }

    pub fn layout(&self, index: usize) -> Option<Layout> {
        let caption = self.state.captions.get(index)?;
        self.renderer.layout(&caption.words, self.style(Some(index)), self.width, self.height)
    }

    pub fn srt(&self) -> String {
        srt::format(&self.state.captions)
    }

    /// `relative` leads from the folder of the project to the video, and `ids` gives every caption a UUID.
    pub fn save(&self, video: &str, relative: Option<String>, language: Option<String>, mut ids: impl FnMut() -> String) -> serde_json::Result<String> {
        let captions = self.state.captions.iter().map(|caption| SavedCaption { id: ids(), caption: caption.clone() }).collect();
        let project = Project {
            version: VERSION,
            video_path: video.to_string(),
            video_relative_path: relative.or_else(|| Some(file_name(video).to_string())),
            language,
            segmentation: self.options,
            style: self.state.style.clone(),
            captions,
        };
        serde_json::to_string_pretty(&project)
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.state.clone();
    }

    pub fn read_info(text: &str) -> Result<ProjectInfo, ProjectError> {
        let project = Self::parse(text)?;
        Ok(ProjectInfo {
            video_name: file_name(&project.video_path).to_string(),
            video_path: project.video_path,
            video_relative_path: project.video_relative_path,
            language: project.language,
        })
    }

    /// Opens captions and styles. The video has to be open already.
    pub fn open(&mut self, text: &str) -> Result<(), ProjectError> {
        let project = Self::parse(text)?;
        let mut captions: Vec<Caption> = project.captions.into_iter().map(|saved| saved.caption).collect();
        for caption in &mut captions {
            caption.style = caption.style.take().map(Style::with_open_font);
        }
        self.options = project.segmentation;
        self.reset(State { captions, style: project.style.with_open_font() });
        Ok(())
    }

    fn parse(text: &str) -> Result<Project, ProjectError> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let header: Header = serde_json::from_str(text).map_err(|_| ProjectError::Invalid)?;
        if header.version > VERSION {
            return Err(ProjectError::Newer);
        }
        serde_json::from_str(text).map_err(|_| ProjectError::Invalid)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjectError {
    Invalid,
    Newer,
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::presets;

    fn document() -> Document {
        let mut document = Document::default();
        document.open_video(1920, 1080, 10.0);
        document.set_words("raz dwa trzy. Cztery pięć".split(' ').enumerate().map(|(i, t)| Word::new(t, i as f64, i as f64 + 0.9)).collect());
        document
    }

    #[test]
    fn a_whole_drag_is_one_undo_step() {
        let mut document = document();
        let before = document.captions().to_vec();
        for time in [2.5, 2.4, 2.0] {
            document.resize(0, Edge::End, time, 7);
        }
        assert_eq!(document.captions()[0].end, 2.0);
        document.resize(0, Edge::End, 2.6, 7);
        assert_eq!((document.captions()[0].end, document.captions()[0].words.len()), (2.6, 3));
        assert!(document.undo());
        assert_eq!(document.captions(), before);
        assert!(document.redo() && document.captions()[0].end == 2.6);
        document.set_text(0, "raz dwa trzy cztery", 0);
        assert!(!document.can_redo());
    }

    #[test]
    fn a_change_back_to_the_start_leaves_no_undo_step() {
        let mut document = document();
        let end = document.captions()[0].end;
        document.resize(0, Edge::End, 2.0, 3);
        document.resize(0, Edge::End, end, 3);
        document.resize(0, Edge::End, 2.2, 3);
        assert!(document.undo());
        assert_eq!(document.captions()[0].end, end);
        assert!(document.undo() && document.captions().is_empty() && !document.undo());
    }

    #[test]
    fn styles_apply_to_the_video_or_to_one_caption() {
        let mut document = document();
        let presets = presets();
        document.apply(Some(1), &presets[1]);
        assert!(document.style(Some(1)).matches(&presets[1]) && document.style(None).matches(&presets[0]));
        document.apply(None, &presets[2]);
        document.options.max_words = 1;
        document.split_again();
        assert_eq!(document.captions().len(), 5);
        assert!(document.captions()[4].style.is_some() && document.captions()[0].style.is_none());
        document.remove_style(4);
        assert!(document.style(Some(4)).matches(&presets[2]));
    }

    #[test]
    fn projects_survive_saving_and_opening() {
        let mut document = document();
        document.apply(Some(0), &presets()[4]);
        let highlight = WordHighlight { mode: crate::style::HighlightMode::Box, color: crate::style::Rgba::hex(0xFF0000), is_permanent: true };
        document.set_highlight(1, 0, Some(highlight), 0);
        assert!(document.is_dirty());
        let text = document.save("/filmy/Żółta łódź.mp4", None, Some("pl".into()), || "ID".into()).unwrap();
        document.mark_saved();
        assert!(!document.is_dirty());
        let info = Document::read_info(&text).unwrap();
        assert_eq!((info.video_name.as_str(), info.language.as_deref()), ("Żółta łódź.mp4", Some("pl")));
        let mut other = Document::default();
        other.open_video(1920, 1080, 10.0);
        other.open(&text).unwrap();
        assert_eq!(other.captions(), document.captions());
        assert!(!other.is_dirty());
        assert_eq!(Document::read_info("{}"), Err(ProjectError::Invalid));
        assert_eq!(Document::read_info("{\"version\": 9}"), Err(ProjectError::Newer));
    }

    #[test]
    fn opens_a_project_of_the_swift_app() {
        let mut document = Document::default();
        document.open_video(1080, 1920, 20.0);
        document.open(include_str!("../tests/fixtures/swift-project.json")).unwrap();
        assert_eq!(document.captions().len(), 7);
        assert_eq!(document.style(None).font_family, "Jost");
    }
}
