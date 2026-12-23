//! Speech recognition on the processor, for systems whose web view has no WebGPU.

use std::{
    ffi::c_void,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use smokey_core::{audio, caption::Word};
use ureq::{
    tls::{RootCerts, TlsConfig},
    Agent,
};
use whisper_rs::{
    get_lang_str, DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters, WhisperState,
};

pub const RATE: usize = 16000;

/// A fixed revision, so the files can never change under us.
const SOURCE: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    Fast,
    Balanced,
    Accurate,
}

impl Model {
    fn file(self) -> (&'static str, u64, &'static str) {
        match self {
            Model::Fast => {
                ("ggml-base-q5_1.bin", 59_707_625, "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898")
            }
            Model::Balanced => {
                ("ggml-small-q5_1.bin", 190_085_487, "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb")
            }
            Model::Accurate => (
                "ggml-large-v3-turbo-q5_0.bin",
                574_041_195,
                "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            ),
        }
    }

    fn preset(self) -> DtwModelPreset {
        match self {
            Model::Fast => DtwModelPreset::Base,
            Model::Balanced => DtwModelPreset::Small,
            Model::Accurate => DtwModelPreset::LargeV3Turbo,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Canceled,
    Failed(String),
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::Failed(error.to_string())
}

/// The path of the model, which is downloaded only if it is not there. `report` gets loaded and total bytes.
pub fn download(model: Model, folder: &Path, cancel: &AtomicBool, mut report: impl FnMut(u64, u64)) -> Result<PathBuf, Error> {
    let (name, size, checksum) = model.file();
    let path = folder.join(name);
    if path.metadata().is_ok_and(|file| file.len() == size) {
        return Ok(path);
    }
    std::fs::create_dir_all(folder).map_err(failed)?;
    let part = folder.join(format!("{name}.part"));
    // The certificates of the system, because companies often inspect traffic with their own.
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent: Agent = Agent::config_builder().tls_config(tls).build().into();
    let mut response = agent.get(format!("{SOURCE}/{name}")).call().map_err(failed)?;
    let mut body = response.body_mut().as_reader();
    let mut file = File::create(&part).map_err(failed)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    let mut loaded = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&part);
            return Err(Error::Canceled);
        }
        let count = body.read(&mut buffer).map_err(failed)?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count]).map_err(failed)?;
        hash.update(&buffer[..count]);
        loaded += count as u64;
        report(loaded, size);
    }
    file.sync_all().map_err(failed)?;
    let actual: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if actual != checksum {
        let _ = std::fs::remove_file(&part);
        return Err(Error::Failed("the downloaded file is damaged".into()));
    }
    std::fs::rename(&part, &path).map_err(failed)?;
    Ok(path)
}

pub struct Recognizer {
    pub model: Model,
    context: WhisperContext,
    threads: usize,
}

pub struct Transcript {
    pub words: Vec<Word>,
    pub language: String,
}

impl Recognizer {
    pub fn load(model: Model, path: &Path) -> Result<Self, Error> {
        whisper_rs::install_logging_hooks();
        let mut parameters = WhisperContextParameters::default();
        parameters.use_gpu(false).flash_attn(false).dtw_parameters(DtwParameters {
            mode: DtwMode::ModelPreset { model_preset: model.preset() },
            dtw_mem_size: 512 << 20,
        });
        let context = WhisperContext::new_with_params(path, parameters).map_err(failed)?;
        let threads = std::thread::available_parallelism().map_or(4, |count| count.get()).clamp(1, 8);
        Ok(Self { model, context, threads })
    }

    /// Without a language it finds out which one is spoken. `report` gets a number from 0 to 1.
    pub fn transcribe(
        &self, samples: &[f32], language: Option<&str>, cancel: &AtomicBool, mut report: impl FnMut(f64),
    ) -> Result<Transcript, Error> {
        let pieces = audio::pieces(samples, RATE);
        let mut state = self.context.create_state().map_err(failed)?;
        let language = match language {
            Some(language) => language.to_string(),
            None => self.detect(&mut state, samples, &pieces)?,
        };
        let mut words = Vec::new();
        for (from, to) in pieces {
            report(from as f64 / samples.len() as f64);
            self.piece(&mut state, &samples[from..to], &language, cancel)?;
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Canceled);
            }
            let offset = from as f64 / RATE as f64;
            let end = to as f64 / RATE as f64;
            words.extend(self.words(&state, end - offset).into_iter().map(|word| Word {
                start: word.start + offset,
                end: word.end + offset,
                ..word
            }));
        }
        Ok(Transcript { words, language })
    }

    /// Listens in up to three places.
    fn detect(&self, state: &mut WhisperState, samples: &[f32], pieces: &[(usize, usize)]) -> Result<String, Error> {
        let mut places = vec![0, pieces.len() / 2, pieces.len().saturating_sub(1)];
        places.dedup();
        let mut totals: Vec<f32> = Vec::new();
        for (from, to) in places.into_iter().filter_map(|place| pieces.get(place)) {
            state.pcm_to_mel(&samples[*from..*to], self.threads).map_err(failed)?;
            let (_, scores) = state.lang_detect(0, self.threads).map_err(failed)?;
            totals.resize(scores.len(), 0.0);
            totals.iter_mut().zip(scores).for_each(|(total, score)| *total += score);
        }
        let best = (0..totals.len()).max_by(|&a, &b| totals[a].total_cmp(&totals[b])).unwrap_or(0);
        Ok(get_lang_str(best as i32).unwrap_or("en").to_string())
    }

    fn piece(&self, state: &mut WhisperState, samples: &[f32], language: &str, cancel: &AtomicBool) -> Result<(), Error> {
        let mut parameters = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        parameters.set_language(Some(language));
        parameters.set_n_threads(self.threads as i32);
        parameters.set_no_context(true);
        parameters.set_suppress_nst(true);
        parameters.set_print_progress(false);
        parameters.set_print_realtime(false);
        parameters.set_print_special(false);
        parameters.set_print_timestamps(false);
        unsafe extern "C" fn is_canceled(cancel: *mut c_void) -> bool {
            // SAFETY: it is the flag passed below, which outlives the call to `full`.
            unsafe { &*(cancel as *const AtomicBool) }.load(Ordering::Relaxed)
        }
        // SAFETY: the types match, and the flag outlives the call to `full`.
        unsafe {
            parameters.set_abort_callback(Some(is_canceled));
            parameters.set_abort_callback_user_data(cancel as *const AtomicBool as *mut c_void);
        }
        // Whisper wants at least a second.
        let mut padded = samples.to_vec();
        padded.resize(samples.len().max(RATE * 11 / 10), 0.0);
        let result = state.full(parameters, &padded);
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Canceled);
        }
        result.map_err(failed)
    }

    /// Joins tokens, which are parts of words and even parts of letters.
    fn words(&self, state: &WhisperState, duration: f64) -> Vec<Word> {
        let mut words: Vec<(Vec<u8>, f64)> = Vec::new();
        for segment in state.as_iter() {
            for token in (0..segment.n_tokens()).filter_map(|index| segment.get_token(index)) {
                let Ok(bytes) = token.to_bytes() else { continue };
                if token.token_id() >= self.context.token_eot() || bytes.is_empty() {
                    continue;
                }
                let data = token.token_data();
                let time = if data.t_dtw >= 0 { data.t_dtw } else { data.t0.max(segment.start_timestamp()) };
                match words.last_mut() {
                    Some((text, _)) if bytes[0] != b' ' => text.extend(bytes),
                    _ => words.push((bytes.to_vec(), time as f64 / 100.0)),
                }
            }
        }
        let starts: Vec<f64> = words.iter().map(|(_, start)| *start).chain([duration]).collect();
        words
            .iter()
            .enumerate()
            .map(|(index, (text, start))| Word::new(String::from_utf8_lossy(text).trim(), *start, starts[index + 1].max(*start)))
            .filter(|word| !word.text.is_empty())
            .collect()
    }
}
