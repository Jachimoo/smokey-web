use crate::caption::Caption;

const MAX_LINE: usize = 42;

pub fn format(captions: &[Caption]) -> String {
    captions
        .iter()
        .filter(|caption| !caption.words.is_empty())
        .enumerate()
        .map(|(index, caption)| {
            format!("{}\n{} --> {}\n{}\n", index + 1, timestamp(caption.start), timestamp(caption.end), wrap(caption))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn timestamp(seconds: f64) -> String {
    let total = (seconds.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", total / 3_600_000, total / 60_000 % 60, total / 1000 % 60, total % 1000)
}

fn wrap(caption: &Caption) -> String {
    let full = caption.text();
    if full.chars().count() <= MAX_LINE || caption.words.len() < 2 {
        return full;
    }
    let halves = |split: usize| {
        let (a, b) = caption.words.split_at(split);
        (crate::caption::join(a), crate::caption::join(b))
    };
    let split = (1..caption.words.len())
        .min_by_key(|&split| {
            let (a, b) = halves(split);
            a.chars().count().abs_diff(b.chars().count())
        })
        .unwrap();
    let (a, b) = halves(split);
    format!("{a}\n{b}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caption::Word;

    #[test]
    fn formats_times_and_wraps_long_text() {
        assert_eq!(timestamp(3661.0005), "01:01:01,001");
        assert_eq!(timestamp(-1.0), "00:00:00,000");
        let words = "Bardzo długi napis który na pewno nie zmieści się w jednym wierszu".split(' ');
        let caption = Caption { start: 0.0, end: 2.0, words: words.map(|t| Word::new(t, 0.0, 1.0)).collect() };
        let text = format(&[caption]);
        assert_eq!(text.lines().count(), 4);
        assert!(text.lines().all(|line| line.chars().count() <= MAX_LINE));
    }
}
