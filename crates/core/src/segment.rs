use serde::{Deserialize, Serialize};

use crate::caption::{Caption, Word};

pub const TAIL_HOLD: f64 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub max_words: usize,
    pub max_lines: usize,
    #[serde(rename = "pauseThreshold")]
    pub pause: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self { max_words: 5, max_lines: 2, pause: 0.5 }
    }
}

/// `line_count` measures text with the same layout the preview and the export use.
pub fn segment(words: &[Word], options: Options, line_count: impl Fn(&[Word]) -> usize) -> Vec<Caption> {
    let groups: Vec<&[Word]> =
        phrases(words, options.pause).into_iter().flat_map(|phrase| chunks(phrase, options, &line_count)).collect();
    groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let (start, last) = (group[0].start, group[group.len() - 1].end);
            let next = groups.get(index + 1).map_or(f64::INFINITY, |group| group[0].start);
            let end = (last.max(start + 0.2) + TAIL_HOLD).min(next.max(last));
            Caption::new(start, end, group.to_vec())
        })
        .collect()
}

fn phrases(words: &[Word], pause: f64) -> Vec<&[Word]> {
    let mut result = Vec::new();
    let mut from = 0;
    for index in 1..words.len() {
        let (previous, next) = (&words[index - 1], &words[index]);
        if next.start - previous.end >= pause || ends_sentence(&previous.text, &next.text) {
            result.push(&words[from..index]);
            from = index;
        }
    }
    if from < words.len() {
        result.push(&words[from..]);
    }
    result
}

fn ends_sentence(text: &str, next: &str) -> bool {
    let core = text.trim_matches(|c| "\"”“»«')]".contains(c));
    match core.chars().last() {
        Some('?' | '!' | '…') => true,
        // Polish "5. maja", "np. rano": a lowercase letter follows an abbreviation or an ordinal number.
        Some('.') => !next.chars().find(|c| c.is_alphanumeric()).is_some_and(char::is_lowercase),
        _ => false,
    }
}

/// Dynamic programming: as few captions as possible, even lengths, cuts after commas,
/// and no one-letter conjunctions or prepositions left at the end.
fn chunks<'a>(words: &'a [Word], options: Options, line_count: &impl Fn(&[Word]) -> usize) -> Vec<&'a [Word]> {
    let count = words.len();
    let limit = options.max_words.max(1);
    let mut best = vec![f64::INFINITY; count + 1];
    let mut previous = vec![0; count + 1];
    best[0] = 0.0;
    for end in 1..=count {
        for start in (end.saturating_sub(limit)..end).rev() {
            let slice = &words[start..end];
            if slice.len() > 1 && line_count(slice) > options.max_lines.max(1) {
                break;
            }
            let slack = (limit - slice.len()) as f64 / limit as f64;
            let mut cost = best[start] + 10.0 + 6.0 * slack * slack;
            if end < count {
                let text = &words[end - 1].text;
                if text.ends_with([',', ';', ':', '–', '—']) {
                    cost -= 5.0;
                }
                let mut letters = text.chars();
                if letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none() {
                    cost += 4.0;
                }
            }
            if cost < best[end] {
                best[end] = cost;
                previous[end] = start;
            }
        }
    }
    let mut result = Vec::new();
    let mut end = count;
    while end > 0 {
        result.push(&words[previous[end]..end]);
        end = previous[end];
    }
    result.reverse();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Word> {
        text.split(' ').enumerate().map(|(i, t)| Word::new(t, i as f64 * 0.4, i as f64 * 0.4 + 0.35)).collect()
    }

    fn texts(text: &str) -> Vec<String> {
        segment(&words(text), Options::default(), |_| 1).iter().map(Caption::text).collect()
    }

    #[test]
    fn splits_at_sentences_but_not_at_abbreviations() {
        assert_eq!(texts("Cześć wszystkim. Zaczynamy teraz!"), ["Cześć wszystkim.", "Zaczynamy teraz!"]);
        assert_eq!(texts("Spotkanie 5. maja rano"), ["Spotkanie 5. maja rano"]);
    }

    #[test]
    fn keeps_one_letter_words_with_the_next_word() {
        for caption in texts("Jutro rano jedziemy pociągiem i autobusem w wysokie góry") {
            assert!(!caption.ends_with(" i") && !caption.ends_with(" w"), "{caption}");
        }
    }

    #[test]
    fn respects_word_line_and_pause_limits() {
        assert!(texts("a1 b1 c1 d1 e1 f1 g1").iter().all(|t| t.split(' ').count() <= 5));
        let long = segment(&words("aa bb cc dd"), Options::default(), |slice| slice.len());
        assert!(long.iter().all(|caption| caption.words.len() <= 2));
        let mut paused = words("raz dwa");
        (paused[1].start, paused[1].end) = (2.0, 2.4);
        assert_eq!(segment(&paused, Options::default(), |_| 1).len(), 2);
        assert!(segment(&[], Options::default(), |_| 1).is_empty());
    }

    #[test]
    fn captions_never_overlap() {
        let captions = segment(&words("raz dwa trzy cztery pięć sześć siedem osiem. Koniec"), Options::default(), |_| 1);
        assert!(captions.windows(2).all(|pair| pair[0].end <= pair[1].start));
    }
}
