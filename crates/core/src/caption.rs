use serde::{Deserialize, Serialize};

use crate::style::{HighlightMode, Rgba, Style};

/// The highlight of one word. Overrides the style.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordHighlight {
    pub mode: HighlightMode,
    pub color: Rgba,
    /// Visible for the whole caption, not only while the word is spoken.
    pub is_permanent: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<WordHighlight>,
}

impl Word {
    pub fn new(text: impl Into<String>, start: f64, end: f64) -> Self {
        Self { text: text.into(), start, end, highlight: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub start: f64,
    pub end: f64,
    pub words: Vec<Word>,
    /// The caption's own style. Overrides the video's style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
}

impl Caption {
    pub fn new(start: f64, end: f64, words: Vec<Word>) -> Self {
        Self { start, end, words, style: None }
    }

    pub fn text(&self) -> String {
        join(&self.words)
    }

    pub fn contains(&self, time: f64) -> bool {
        time >= self.start && time < self.end
    }

    /// A word stays active until the next one starts, so the highlight does not flicker in pauses.
    pub fn active_word(&self, time: f64) -> Option<usize> {
        if !self.contains(time) || self.words.is_empty() {
            return None;
        }
        Some(self.words.iter().rposition(|word| word.start <= time).unwrap_or(0))
    }

    /// The first word starts together with the caption, and the last one ends with it.
    pub fn window(&self, index: usize) -> (f64, f64) {
        let from = if index == 0 { self.start } else { self.words[index].start.max(self.start).min(self.end) };
        let to = self.words.get(index + 1).map_or(self.end, |next| next.start);
        (from, to.min(self.end).max(from))
    }
}

pub(crate) fn join(words: &[Word]) -> String {
    words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")
}

/// Whisper sometimes returns words that end before they start or overlap the next one.
pub fn sanitize(words: Vec<Word>, duration: f64) -> Vec<Word> {
    let mut result: Vec<Word> = Vec::with_capacity(words.len());
    for word in words {
        let text = word.text.trim();
        if text.is_empty() || !word.start.is_finite() {
            continue;
        }
        let floor = result.last().map_or(0.0, |last| last.start);
        let start = word.start.clamp(floor, duration.max(floor));
        let end = if word.end.is_finite() { word.end } else { start };
        if let Some(last) = result.last_mut() {
            last.end = last.end.min(start).max(last.start);
        }
        result.push(Word::new(text, start, end.max(start).min(duration.max(start))));
    }
    result
}
