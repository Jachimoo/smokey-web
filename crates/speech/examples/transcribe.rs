//! cargo run --release -p smokey-speech --example transcribe -- audio.f32 models-folder accurate [language]
//! The audio is raw 32-bit samples, 16 kHz mono. Prints words as JSON.
use std::{path::Path, sync::atomic::AtomicBool, time::Instant};

use smokey_speech::{download, Model, Recognizer};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let bytes = std::fs::read(&arguments[0]).unwrap();
    let samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let model: Model = serde_json::from_str(&format!("\"{}\"", arguments[2])).unwrap();
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let path = download(model, Path::new(&arguments[1]), &cancel, |_, _| {}).unwrap();
    let recognizer = Recognizer::load(model, &path).unwrap();
    eprintln!("ready after {:?}", started.elapsed());
    let result = recognizer.transcribe(&samples, arguments.get(3).map(String::as_str), &cancel, |_| {}).unwrap();
    eprintln!("{} s of sound in {:?}, language {}", samples.len() / 16000, started.elapsed(), result.language);
    println!("{}", serde_json::to_string(&result.words).unwrap());
}
