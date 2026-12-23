/// Longest piece Whisper can hear at once is 30 seconds.
const LONGEST: usize = 28;
const SHORTEST: usize = 18;
/// Whisper invents text when it hears only silence.
const SILENCE: f32 = 0.003;

/// Cuts mono audio into pieces for recognition, in the quietest place near the limit, and skips silent pieces.
pub fn pieces(samples: &[f32], rate: usize) -> Vec<(usize, usize)> {
    let frame = (rate / 50).max(1);
    let mut result = Vec::new();
    let mut start = 0;
    while start < samples.len() {
        let rest = &samples[start..];
        let length = if rest.len() <= LONGEST * rate { rest.len() } else { quietest(rest, rate, frame) };
        let piece = &rest[..length];
        if piece.chunks(frame).map(level).fold(0.0, f32::max) > SILENCE {
            result.push((start, start + length));
        }
        start += length;
    }
    result
}

fn quietest(samples: &[f32], rate: usize, frame: usize) -> usize {
    let window = 10 * frame;
    (SHORTEST * rate..=LONGEST * rate - window)
        .step_by(frame)
        .map(|from| (level(&samples[from..from + window]), from + window / 2))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(LONGEST * rate, |(_, cut)| cut)
}

fn level(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

/// The loudest sample of every `size` samples, for drawing the waveform.
pub fn peaks(samples: &[f32], size: usize) -> Vec<f32> {
    samples.chunks(size.max(1)).map(|chunk| chunk.iter().fold(0.0, |peak: f32, sample| peak.max(sample.abs()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 1000;

    fn noise(seconds: usize) -> Vec<f32> {
        (0..seconds * RATE).map(|i| if i % 2 == 0 { 0.3 } else { -0.3 }).collect()
    }

    #[test]
    fn cuts_long_audio_in_the_pause_and_loses_nothing() {
        let mut samples = noise(60);
        samples[22 * RATE..22 * RATE + 400].fill(0.0);
        let pieces = pieces(&samples, RATE);
        assert!((22 * RATE..22 * RATE + 400).contains(&pieces[0].1), "{pieces:?}");
        assert_eq!((pieces[0].0, pieces.last().unwrap().1), (0, samples.len()));
        assert!(pieces.windows(2).all(|pair| pair[0].1 == pair[1].0));
        assert!(pieces.iter().all(|(from, to)| to - from <= LONGEST * RATE));
    }

    #[test]
    fn skips_silence_and_handles_short_input() {
        assert!(pieces(&vec![0.0; 60 * RATE], RATE).is_empty());
        assert!(pieces(&[], RATE).is_empty());
        assert_eq!(pieces(&noise(3), RATE), [(0, 3 * RATE)]);
        assert_eq!(peaks(&[0.1, -0.5, 0.2], 2), [0.5, 0.2]);
    }
}
