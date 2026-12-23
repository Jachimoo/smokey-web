use crate::{
    caption::{Caption, Word},
    segment::TAIL_HOLD,
};

const MIN_WORD: f64 = 0.08;
const MIN_CAPTION: f64 = 0.2;

fn renamed(word: &Word, text: &str) -> Word {
    Word { text: text.to_string(), ..word.clone() }
}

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
            words.extend(inserted.iter().zip(replaced).map(|(text, word)| renamed(word, text)));
        } else if !inserted.is_empty() {
            let from = replaced.first().map(|w| w.start).or(words.last().map(|w| w.end)).unwrap_or(caption.start);
            let next = old.get(old_match).map_or(caption.end, |word| word.start);
            let to = replaced.last().map_or(next, |word| word.end);
            if to - from >= MIN_WORD * inserted.len() as f64 {
                words.extend(distribute(inserted, from, to));
            } else if let Some(last) = words.pop() {
                let shared: Vec<&str> = std::iter::once(last.text.as_str()).chain(inserted.iter().copied()).collect();
                let mut shared = distribute(&shared, last.start, to.max(last.end));
                shared[0].highlight = last.highlight;
                words.extend(shared);
            } else if let Some(word) = old.get(old_match) {
                // Text added before the first word with no free time shares the time of that word.
                let mut shared = distribute(&tokens[..=new_match], from.min(word.start), word.end);
                shared[new_match].highlight = word.highlight;
                words.extend(shared);
                continue;
            } else {
                words.extend(distribute(inserted, caption.start, caption.end));
            }
        }
        if let (Some(word), Some(text)) = (old.get(old_match), tokens.get(new_match)) {
            words.push(renamed(word, text));
        }
    }
    caption.words = words;
}

/// Changes one word. Several words share its time, and empty text removes it.
pub fn set_word(caption: &mut Caption, index: usize, text: &str) {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let Some(old) = caption.words.get(index).cloned() else { return };
    if tokens.is_empty() && caption.words.len() == 1 {
        return;
    }
    if let [text] = tokens[..] {
        caption.words[index] = renamed(&old, text);
        return;
    }
    let words = distribute(&tokens, old.start, old.end);
    caption.words.splice(index..=index, words.into_iter().map(|word| Word { highlight: old.highlight, ..word }));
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

/// Moves the whole caption, stopping at its neighbors.
pub fn shift(captions: &mut [Caption], index: usize, start: f64, duration: f64) {
    let Some(caption) = captions.get(index) else { return };
    let length = caption.end - caption.start;
    let lower = if index > 0 { captions[index - 1].end } else { 0.0 };
    let upper = captions.get(index + 1).map_or(duration, |next| next.start);
    if upper - lower < length {
        return;
    }
    let caption = &mut captions[index];
    let offset = start.max(lower).min(upper - length) - caption.start;
    caption.start += offset;
    caption.end += offset;
    for word in &mut caption.words {
        word.start += offset;
        word.end += offset;
    }
}

/// Moves the boundary between word `index` and the previous one without touching the others.
pub fn move_word(caption: &mut Caption, index: usize, time: f64) {
    if index == 0 || index >= caption.words.len() {
        return;
    }
    let lower = caption.window(index - 1).0 + MIN_WORD;
    let upper = caption.window(index).1 - MIN_WORD;
    if lower > upper {
        return;
    }
    let time = time.clamp(lower, upper);
    let limit = caption.words.get(index + 1).map_or(f64::INFINITY, |next| next.start);
    let (before, after) = caption.words.split_at_mut(index);
    let (previous, word) = (&mut before[index - 1], &mut after[0]);
    if word.start - previous.end < 0.02 || previous.end > time {
        previous.end = time;
    }
    previous.start = previous.start.min(previous.end);
    word.start = time;
    word.end = word.end.max(time + MIN_WORD).min(limit);
}

pub fn split(captions: &mut Vec<Caption>, index: usize, word: usize) -> bool {
    let Some(caption) = captions.get_mut(index) else { return false };
    if word == 0 || word >= caption.words.len() {
        return false;
    }
    let boundary = caption.words[word].start.clamp(caption.start, caption.end);
    let second = Caption {
        start: boundary,
        end: caption.end,
        words: caption.words.split_off(word),
        style: caption.style.clone(),
    };
    caption.end = boundary.min(caption.words[word - 1].end + TAIL_HOLD);
    captions.insert(index + 1, second);
    true
}

/// The cut lands on the word boundary nearest to the playhead, or in the middle when it is elsewhere.
pub fn split_point(caption: &Caption, time: f64) -> Option<usize> {
    let count = caption.words.len();
    if count < 2 {
        return None;
    }
    if !caption.contains(time) {
        return Some(count.div_ceil(2));
    }
    let distance = |word: usize| (caption.words[word].start - time).abs();
    (1..count).min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
}

/// Inserts a caption into free space. Returns its index, or nothing when there is no room.
pub fn insert(captions: &mut Vec<Caption>, text: &str, time: f64, duration: f64) -> Option<usize> {
    let index = captions.iter().position(|caption| caption.end > time).unwrap_or(captions.len());
    let lower = if index > 0 { captions[index - 1].end } else { 0.0 };
    let upper = captions.get(index).map_or(duration, |next| next.start);
    if time >= upper || upper - lower < MIN_CAPTION {
        return None;
    }
    let start = time.min(upper - MIN_CAPTION).max(lower);
    let mut caption = Caption::new(start, upper.min(start + 2.0), Vec::new());
    set_text(&mut caption, text);
    captions.insert(index, caption);
    Some(index)
}

pub fn remove_word(captions: &mut Vec<Caption>, index: usize, word: usize) {
    match captions.get_mut(index) {
        Some(caption) if caption.words.len() > 1 && word < caption.words.len() => drop(caption.words.remove(word)),
        Some(caption) if word < caption.words.len() => drop(captions.remove(index)),
        _ => {}
    }
}

pub fn merge_with_next(captions: &mut Vec<Caption>, index: usize) {
    if index + 1 < captions.len() {
        let next = captions.remove(index + 1);
        captions[index].words.extend(next.words);
        captions[index].end = next.end;
    }
}

/// Carries own styles over to captions that were split again, following the caption of the first word.
pub fn inherit_styles(captions: &mut [Caption], old: &[Caption]) {
    for caption in captions {
        let Some(first) = caption.words.first() else { continue };
        caption.style = old.iter().find(|old| old.words.contains(first)).and_then(|old| old.style.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{caption::WordHighlight, style::{HighlightMode, Rgba, Style}};

    fn caption(text: &str, start: f64) -> Caption {
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, t)| Word::new(t, start + i as f64 * 0.5, start + i as f64 * 0.5 + 0.5))
            .collect();
        Caption::new(start, words.last().unwrap().end, words)
    }

    fn valid(caption: &Caption) -> bool {
        caption.words.windows(2).all(|pair| pair[0].end <= pair[1].start + 1e-9)
            && caption.words.iter().all(|w| w.start <= w.end && w.start >= caption.start - 1e-9 && w.end <= caption.end + 1e-9)
    }

    fn ordered(captions: &[Caption]) -> bool {
        captions.windows(2).all(|pair| pair[0].end <= pair[1].start + 1e-9) && captions.iter().all(valid)
    }

    const RED: WordHighlight = WordHighlight { mode: HighlightMode::Box, color: Rgba::hex(0xFF0000), is_permanent: true };

    #[test]
    fn fixing_a_word_keeps_all_times_and_highlights() {
        let mut edited = caption("Żułta łódź płynie", 1.0);
        edited.words[0].highlight = Some(RED);
        let before = edited.clone();
        set_text(&mut edited, "Żółta łódź płynie!");
        assert_eq!(edited.text(), "Żółta łódź płynie!");
        for (new, old) in edited.words.iter().zip(&before.words) {
            assert_eq!((new.start, new.end, new.highlight), (old.start, old.end, old.highlight));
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
    fn a_word_can_become_two_or_disappear() {
        let mut edited = caption("raz dwa trzy", 0.0);
        edited.words[1].highlight = Some(RED);
        set_word(&mut edited, 1, "dwa i");
        assert_eq!(edited.text(), "raz dwa i trzy");
        assert!(valid(&edited) && edited.words[2].highlight == Some(RED));
        set_word(&mut edited, 0, "");
        assert_eq!(edited.text(), "dwa i trzy");
        let mut single = caption("raz", 0.0);
        set_word(&mut single, 0, " ");
        set_word(&mut single, 7, "x");
        assert_eq!(single.text(), "raz");
    }

    #[test]
    fn resizing_pushes_the_neighbor_but_never_overlaps() {
        let start = vec![caption("raz dwa", 0.0), caption("trzy cztery", 1.0), caption("pięć", 3.0)];
        for (edge, time) in [(Edge::Start, 0.4), (Edge::Start, -5.0), (Edge::End, 3.2), (Edge::End, 99.0), (Edge::End, 0.0)] {
            let mut captions = start.clone();
            resize(&mut captions, 1, edge, time, 4.0);
            assert!(ordered(&captions), "{edge:?} {time}");
            assert!(captions.iter().all(|c| c.end - c.start >= MIN_CAPTION - 1e-9), "{captions:?}");
        }
        let mut captions = start.clone();
        resize(&mut captions, 2, Edge::End, 99.0, 4.0);
        assert_eq!(captions[2].end, 4.0);
        resize(&mut captions, 9, Edge::End, 1.0, 4.0);
    }

    #[test]
    fn moving_stops_at_the_neighbors_and_keeps_the_rhythm() {
        let start = vec![caption("raz dwa", 0.0), caption("trzy", 2.0), caption("pięć", 3.0)];
        for (to, expected) in [(1.5, 1.5), (-3.0, 1.0), (9.0, 2.5)] {
            let mut captions = start.clone();
            shift(&mut captions, 1, to, 4.0);
            assert_eq!((captions[1].start, captions[1].words[0].start), (expected, expected));
            assert!(ordered(&captions));
        }
    }

    #[test]
    fn a_word_boundary_moves_only_between_its_neighbors() {
        for (to, expected) in [(0.7, 0.7), (-1.0, 0.08), (5.0, 0.92)] {
            let mut edited = caption("raz dwa trzy", 0.0);
            move_word(&mut edited, 1, to);
            assert!((edited.words[1].start - expected).abs() < 1e-9 && valid(&edited), "{edited:?}");
            assert_eq!((edited.words[0].start, edited.words[2].start), (0.0, 1.0));
        }
    }

    #[test]
    fn cutting_and_merging_are_opposite() {
        let mut captions = vec![caption("raz dwa trzy cztery", 0.0), caption("pięć", 3.0)];
        captions[0].style = Some(Style::default());
        assert_eq!((split_point(&captions[0], 0.6), split_point(&captions[0], 9.0), split_point(&captions[1], 3.1)), (Some(1), Some(2), None));
        assert!(split(&mut captions, 0, 1) && !split(&mut captions, 0, 1));
        assert!(captions[1].style.is_some() && ordered(&captions));
        merge_with_next(&mut captions, 0);
        assert_eq!((captions.len(), captions[0].text()), (2, "raz dwa trzy cztery".to_string()));
        merge_with_next(&mut captions, 1);
        assert_eq!(captions.len(), 2);
    }

    #[test]
    fn captions_can_be_added_only_in_free_space() {
        let mut captions = vec![caption("raz dwa", 1.0), caption("trzy", 3.0)];
        assert_eq!(insert(&mut captions, "x", 1.5, 10.0), None);
        assert_eq!(insert(&mut captions, "Nowy napis", 2.5, 10.0), Some(1));
        assert_eq!(insert(&mut captions, "na końcu", 9.0, 10.0), Some(3));
        assert!(ordered(&captions));
        remove_word(&mut captions, 1, 0);
        assert_eq!(captions[1].text(), "napis");
        remove_word(&mut captions, 1, 0);
        assert_eq!(captions.len(), 3);
        remove_word(&mut captions, 1, 5);
        assert_eq!(captions.len(), 3);
    }
}
