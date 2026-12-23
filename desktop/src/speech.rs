use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

use serde::Serialize;
use smokey_core::caption::Word;
use smokey_speech::{download, Error, Model, Recognizer};
use tauri::{ipc::InvokeBody, AppHandle, Emitter, Manager, State};

/// The model stays loaded, so the next video starts at once.
#[derive(Default)]
pub struct Speech {
    recognizer: Mutex<Option<Recognizer>>,
    cancel: AtomicBool,
}

#[derive(Serialize)]
pub struct Result {
    words: Vec<Word>,
    language: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Progress {
    Model { loaded: u64, total: u64 },
    Detecting,
    Progress { done: f64 },
}

#[tauri::command]
pub fn has_native_speech() -> bool {
    true
}

/// The body is the sound: 32-bit samples, 16 kHz mono. The headers give the model and the language.
#[tauri::command]
pub async fn recognize(app: AppHandle, request: tauri::ipc::Request<'_>) -> std::result::Result<Result, String> {
    let header = |key: &str| Some(request.headers().get(key)?.to_str().ok()?.to_string()).filter(|text| !text.is_empty());
    let InvokeBody::Raw(bytes) = request.body() else { return Err("wrong request".into()) };
    let samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let model: Model = serde_json::from_value(header("model").into()).map_err(|error| error.to_string())?;
    let language = header("language");
    app.state::<Speech>().cancel.store(false, Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || run(&app, model, language, &samples))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| match error {
            Error::Canceled => "canceled".into(),
            Error::Failed(text) => text,
        })
}

fn run(app: &AppHandle, model: Model, language: Option<String>, samples: &[f32]) -> std::result::Result<Result, Error> {
    let speech = app.state::<Speech>();
    let tell = |progress: Progress| drop(app.emit("speech", progress));
    let mut current = speech.recognizer.lock().unwrap_or_else(|broken| broken.into_inner());
    if current.as_ref().is_none_or(|recognizer| recognizer.model != model) {
        *current = None;
        let folder = app.path().app_local_data_dir().map_err(|error| Error::Failed(error.to_string()))?.join("models");
        let mut shown = 0;
        let path = download(model, &folder, &speech.cancel, |loaded, total| {
            if loaded - shown > total / 200 || loaded == total {
                shown = loaded;
                tell(Progress::Model { loaded, total });
            }
        })?;
        *current = Some(Recognizer::load(model, &path)?);
    }
    if language.is_none() {
        tell(Progress::Detecting);
    }
    let recognizer = current.as_ref().unwrap();
    let result = recognizer.transcribe(samples, language.as_deref(), &speech.cancel, |done| tell(Progress::Progress { done }))?;
    Ok(Result { words: result.words, language: result.language })
}

#[tauri::command]
pub fn cancel_speech(speech: State<Speech>) {
    speech.cancel.store(true, Ordering::Relaxed);
}
