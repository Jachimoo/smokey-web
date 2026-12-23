use crate::caption::{Caption, Word};

const MIN_WORD: f64 = 0.08;
const MIN_CAPTION: f64 = 0.2;

/// Moves the timing of the old words to the new text. Unchanged words keep their times,
/// and changed parts share the time of the part they replaced. Empty text changes nothing.
pub fn set_text(caption: &mut Caption, text: &str) {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return;
    }
    let old = std::mem::take(&mut caption.words);
    let mut pairs = matches(
        &old.iter().map(|word| key(&word.text)).collect::<Vec<_>>(),
        &tokens.iter().map(|token| key(token)).collect::<Vec<_>>(),
    );
    pairs.push((old.len(), tokens.len()));

    let mut words: Vec<Word> = Vec::with_capacity(tokens.len());
    let (mut old_index, mut new_index) = (0, 0);
    for (old_match, new_match) in pairs {
        let replaced = &old[old_index..old_match];
        let inserted = &tokens[new_index..new_match];
        (old_index, new_index) = (old_match + 1, new_match + 1);
        if replaced.len() == inserted.len() {
            words.extend(inserted.iter().zip(replaced).map(|(text, word)| Word::new(*text, word.start, word.end)));
        } else if !inserted.is_empty() {
            let from = replaced.first().map(|w| w.start).or(words.last().map(|w| w.end)).unwrap_or(caption.start);
            let next = old.get(old_match).map_or(caption.end, |word| word.start);
            let to = replaced.last().map_or(next, |word| word.end);
            if to - from >= MIN_WORD * inserted.len() as f64 {
                words.extend(distribute(inserted, from, to));
            } else if let Some(last) = words.pop() {
                let shared: Vec<&str> = std::iter::once(last.text.as_str()).chain(inserted.iter().copied()).collect();
                words.extend(distribute(&shared, last.start, to.max(last.end)));
            } else if let Some(word) = old.get(old_match) {
                // Text added before the first word with no free time shares the time of that word.
                words.extend(distribute(&tokens[..=new_match], from.min(word.start), word.end));
                continue;
            } else {
                words.extend(distribute(inserted, caption.start, caption.end));
            }
        }
        if let (Some(word), Some(text)) = (old.get(old_match), tokens.get(new_match)) {
            words.push(Word::new(*text, word.start, word.end));
        }
    }
    caption.words = words;
}

/// Longer words get proportionally more time.
fn distribute(tokens: &[&str], from: f64, to: f64) -> Vec<Word> {
    let weight = |token: &str| (token.chars().count() + 1) as f64;
    let total: f64 = tokens.iter().map(|token| weight(token)).sum();
    let mut cursor = from;
    tokens
        .iter()
        .map(|token| {
            let start = cursor;
            cursor += (to - from).max(0.0) * weight(token) / total;
            Word::new(*token, start, cursor)
        })
        .collect()
}

fn key(text: &str) -> String {
    let letters: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    if letters.is_empty() { text.to_string() } else { letters }
}

/// Longest common subsequence.
fn matches(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i][j] = if a[i] == b[j] { table[i + 1][j + 1] + 1 } else { table[i + 1][j].max(table[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut result) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            result.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if table[i + 1][j] >= table[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    result
}

/// Trimming shortens the outer words; when there is no room for them all words are scaled to the new range.
fn set_times(caption: &mut Caption, start: f64, end: f64) {
    let has_room = caption.words.iter().all(|word| {
        word.end.clamp(start, end) - word.start.clamp(start, end) >= MIN_WORD.min(word.end - word.start)
    });
    let from = caption.words.first().map_or(caption.start, |word| word.start);
    let to = caption.words.last().map_or(caption.end, |word| word.end).max(from + 0.001);
    let scale = (end - start) / (to - from);
    for word in &mut caption.words {
        let place = |time: f64| if has_room { time.clamp(start, end) } else { start + (time - from) * scale };
        (word.start, word.end) = (place(word.start), place(word.end));
    }
    (caption.start, caption.end) = (start, end);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Start,
    End,
}

/// Drags a caption's edge. A neighbor in the way gives up room until it reaches its minimum length.
pub fn resize(captions: &mut [Caption], index: usize, edge: Edge, time: f64, duration: f64) {
    let Some(caption) = captions.get(index).cloned() else { return };
    match edge {
        Edge::Start => {
            let lower = if index > 0 { captions[index - 1].start + MIN_CAPTION } else { 0.0 };
            let time = time.min(caption.end - MIN_CAPTION).max(lower);
            if time >= caption.end {
                return;
            }
            if index > 0 && time < captions[index - 1].end {
                let start = captions[index - 1].start;
                set_times(&mut captions[index - 1], start, time);
            }
            set_times(&mut captions[index], time, caption.end);
        }
        Edge::End => {
            let upper = captions.get(index + 1).map_or(duration, |next| next.end - MIN_CAPTION);
            let time = time.max(caption.start + MIN_CAPTION).min(upper);
            if time <= caption.start {
                return;
            }
            if captions.get(index + 1).is_some_and(|next| time > next.start) {
                let end = captions[index + 1].end;
                set_times(&mut captions[index + 1], time, end);
            }
            set_times(&mut captions[index], caption.start, time);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caption(text: &str, start: f64) -> Caption {
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, t)| Word::new(t, start + i as f64 * 0.5, start + i as f64 * 0.5 + 0.5))
            .collect();
        Caption { start, end: words.last().unwrap().end, words }
    }

    fn valid(caption: &Caption) -> bool {
        caption.words.windows(2).all(|pair| pair[0].end <= pair[1].start + 1e-9)
            && caption.words.iter().all(|w| w.start <= w.end && w.start >= caption.start - 1e-9 && w.end <= caption.end + 1e-9)
    }

    #[test]
    fn fixing_a_word_keeps_all_times() {
        let mut edited = caption("Żułta łódź płynie", 1.0);
        let before = edited.clone();
        set_text(&mut edited, "Żółta łódź płynie!");
        assert_eq!(edited.text(), "Żółta łódź płynie!");
        for (new, old) in edited.words.iter().zip(&before.words) {
            assert_eq!((new.start, new.end), (old.start, old.end));
        }
    }

    #[test]
    fn inserting_and_deleting_words_keeps_the_others_in_place() {
        for text in ["raz nowe dwa trzy", "nowe raz dwa trzy", "raz dwa trzy nowe słowa", "raz trzy", "zupełnie co innego tu", "x"] {
            let mut edited = caption("raz dwa trzy", 0.0);
            set_text(&mut edited, text);
            assert_eq!(edited.text(), text);
            assert!(valid(&edited), "{edited:?}");
        }
        let mut edited = caption("raz dwa trzy", 0.0);
        set_text(&mut edited, "raz trzy");
        assert_eq!(edited.words[1].start, 1.0);
        set_text(&mut edited, "   ");
        assert_eq!(edited.text(), "raz trzy");
    }

    #[test]
    fn resizing_pushes_the_neighbor_but_never_overlaps() {
        let start = vec![caption("raz dwa", 0.0), caption("trzy cztery", 1.0), caption("pięć", 3.0)];
        for (edge, time) in [(Edge::Start, 0.4), (Edge::Start, -5.0), (Edge::End, 3.2), (Edge::End, 99.0), (Edge::End, 0.0)] {
            let mut captions = start.clone();
            resize(&mut captions, 1, edge, time, 4.0);
            assert!(captions.windows(2).all(|pair| pair[0].end <= pair[1].start + 1e-9), "{edge:?} {time}");
            assert!(captions.iter().all(|c| c.end - c.start >= MIN_CAPTION - 1e-9 && valid(c)), "{captions:?}");
        }
        let mut captions = start.clone();
        resize(&mut captions, 2, Edge::End, 99.0, 4.0);
        assert_eq!(captions[2].end, 4.0);
        resize(&mut captions, 9, Edge::End, 1.0, 4.0);
    }
}
