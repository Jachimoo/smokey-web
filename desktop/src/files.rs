use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use serde::Serialize;
use tauri::{
    http::{header, Method, Request, Response, StatusCode},
    ipc::InvokeBody,
    AppHandle, Manager, State,
};
use tauri_plugin_dialog::DialogExt;

const VIDEOS: [&str; 5] = ["mp4", "mov", "m4v", "webm", "mkv"];

#[derive(Default)]
pub struct Files {
    /// Files the page may read, by their number. The page never reads by path.
    opened: Mutex<Vec<PathBuf>>,
    /// Where the video player finds them, when it cannot play from media://
    pub address: OnceLock<String>,
    writers: Mutex<HashMap<u32, Writer>>,
}

struct Writer {
    file: File,
    temporary: PathBuf,
    target: PathBuf,
}

#[derive(Serialize)]
pub struct Opened {
    id: usize,
    name: String,
    path: PathBuf,
    size: u64,
    url: String,
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

impl Files {
    pub fn open(&self, path: &Path) -> Option<Opened> {
        let details = path.metadata().ok().filter(|details| details.is_file())?;
        let mut opened = self.opened.lock().unwrap();
        opened.push(path.to_path_buf());
        let id = opened.len() - 1;
        let address = self.address.get().map_or("media://localhost", String::as_str);
        Some(Opened { id, name: name(path), path: path.to_path_buf(), size: details.len(), url: format!("{address}/{id}") })
    }

    pub fn path(&self, id: usize) -> Option<PathBuf> {
        self.opened.lock().unwrap().get(id).cloned()
    }
}

#[tauri::command]
pub fn open_paths(files: State<Files>, paths: Vec<PathBuf>) -> Vec<Opened> {
    paths.iter().filter_map(|path| files.open(path)).collect()
}

#[tauri::command]
pub async fn pick(app: AppHandle, only_videos: bool) -> Vec<Opened> {
    let mut kinds = VIDEOS.to_vec();
    if !only_videos {
        kinds.push("json");
    }
    let picked = app.dialog().file().add_filter("smokey", &kinds).blocking_pick_file();
    let files = app.state::<Files>();
    picked.and_then(|path| files.open(&path.into_path().ok()?)).into_iter().collect()
}

/// Asks where to save. `near` is a file whose folder is shown first.
#[tauri::command]
pub async fn choose_target(app: AppHandle, name: String, near: Option<PathBuf>) -> Option<PathBuf> {
    let extension = Path::new(&name).extension()?.to_string_lossy().into_owned();
    let mut dialog = app.dialog().file().set_file_name(&name).add_filter(extension.to_uppercase(), &[&extension]);
    if let Some(folder) = near.as_deref().and_then(Path::parent) {
        dialog = dialog.set_directory(folder);
    }
    let path = dialog.blocking_save_file()?.into_path().ok()?;
    if path.extension().is_some_and(|own| own.eq_ignore_ascii_case(&extension)) {
        return Some(path);
    }
    let mut longer = path.into_os_string();
    longer.push(format!(".{extension}"));
    Some(longer.into())
}

/// Writes next to the target, which is replaced only when everything is ready.
#[tauri::command]
pub fn begin_write(files: State<Files>, path: PathBuf, source: Option<PathBuf>) -> Result<u32, String> {
    let is_source = source.is_some_and(|source| {
        source == path || matches!((source.canonicalize(), path.canonicalize()), (Ok(a), Ok(b)) if a == b)
    });
    if is_source {
        return Err("source".into());
    }
    let mut writers = files.writers.lock().unwrap();
    let id = writers.keys().max().map_or(0, |last| last + 1);
    let temporary = path.with_file_name(format!(".{}.{}-{id}.part", name(&path), std::process::id()));
    let file = File::create(&temporary).map_err(text)?;
    writers.insert(id, Writer { file, temporary, target: path });
    Ok(id)
}

/// The body is the data; the headers say which file and where in it.
#[tauri::command]
pub fn write_chunk(files: State<Files>, request: tauri::ipc::Request) -> Result<(), String> {
    let number = |key: &str| request.headers().get(key)?.to_str().ok()?.parse::<u64>().ok();
    let (Some(id), Some(position), InvokeBody::Raw(data)) = (number("file"), number("position"), request.body()) else {
        return Err("wrong request".into());
    };
    let mut writers = files.writers.lock().unwrap();
    let writer = writers.get_mut(&(id as u32)).ok_or("no such file")?;
    writer.file.seek(SeekFrom::Start(position)).map_err(text)?;
    writer.file.write_all(data).map_err(text)
}

#[tauri::command]
pub fn finish_write(files: State<Files>, id: u32) -> Result<(), String> {
    let writer = files.writers.lock().unwrap().remove(&id).ok_or("no such file")?;
    writer.file.sync_all().map_err(text)?;
    std::fs::rename(&writer.temporary, &writer.target).map_err(|error| {
        let _ = std::fs::remove_file(&writer.temporary);
        text(error)
    })
}

#[tauri::command]
pub fn cancel_write(files: State<Files>, id: u32) {
    if let Some(writer) = files.writers.lock().unwrap().remove(&id) {
        let _ = std::fs::remove_file(writer.temporary);
    }
}

/// The video of a project: next to the project first, because the whole folder could have been moved.
#[tauri::command]
pub fn find_video(files: State<Files>, project: PathBuf, video: PathBuf, relative: Option<PathBuf>) -> Option<Opened> {
    let folder = project.parent()?;
    [relative.map(|relative| folder.join(relative)), Some(video.clone()), Some(folder.join(video.file_name()?))]
        .into_iter()
        .flatten()
        .filter(|path| path.is_absolute())
        .find_map(|path| files.open(&path))
}

#[tauri::command]
pub fn reveal(path: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let command = std::process::Command::new("open").arg("-R").arg(&path).spawn();
    #[cfg(not(target_os = "macos"))]
    let command = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(&path)).spawn();
    command.map(|_| ()).map_err(text)
}

/// Serves opened files as media://localhost/<number>, with ranges, so long videos are never read whole.
pub fn serve(files: &Files, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let response = Response::builder().header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if request.method() == Method::OPTIONS {
        return response.header(header::ACCESS_CONTROL_ALLOW_HEADERS, "range").body(Vec::new()).unwrap();
    }
    let path = request.uri().path().trim_start_matches('/').parse().ok().and_then(|id| files.path(id));
    let Some(path) = path else {
        return response.status(StatusCode::NOT_FOUND).body(Vec::new()).unwrap();
    };
    let range = request.headers().get(header::RANGE).and_then(|range| range.to_str().ok());
    match read(&path, range) {
        Ok((data, start, size)) => {
            let end = (start + data.len() as u64).saturating_sub(1);
            response
                .status(if range.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK })
                .header(header::CONTENT_TYPE, kind(&path))
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_LENGTH, data.len())
                .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))
                .body(data)
                .unwrap()
        }
        Err(_) => response.status(StatusCode::RANGE_NOT_SATISFIABLE).body(Vec::new()).unwrap(),
    }
}

/// Players ask for "everything from here", but a part is enough and they ask again.
const PART: u64 = 4 << 20;

pub fn kind(path: &Path) -> &'static str {
    match path.extension().and_then(|kind| kind.to_str()).unwrap_or_default().to_lowercase().as_str() {
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "json" => "application/json",
        _ => "video/mp4",
    }
}

fn read(path: &Path, range: Option<&str>) -> std::io::Result<(Vec<u8>, u64, u64)> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let (start, end) = match range {
        Some(range) => parse_range(range, size).ok_or(std::io::ErrorKind::InvalidInput)?,
        None => (0, size),
    };
    let mut data = vec![0; (end - start) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut data)?;
    Ok((data, start, size))
}

/// The end is not included.
pub fn parse_range(range: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = range.strip_prefix("bytes=")?.split(',').next()?.split_once('-')?;
    let (start, end) = match (from.parse::<u64>(), to.parse::<u64>()) {
        (Ok(start), Ok(last)) => (start, last.saturating_add(1).min(size)),
        (Ok(start), Err(_)) => (start, start.saturating_add(PART).min(size)),
        (Err(_), Ok(length)) => (size.saturating_sub(length), size),
        _ => return None,
    };
    (start < end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_ranges() {
        assert_eq!(parse_range("bytes=0-1", 100), Some((0, 2)));
        assert_eq!(parse_range("bytes=90-", 100), Some((90, 100)));
        assert_eq!(parse_range("bytes=0-", 1 << 40), Some((0, PART)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 100)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("bytes=x-y", 100), None);
        assert_eq!(parse_range("items=0-1", 100), None);
    }

    #[test]
    fn serves_only_opened_files() {
        let files = Files::default();
        let path = std::env::temp_dir().join(format!("smokey-test-{}.mp4", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let opened = files.open(&path).unwrap();
        let get = |uri: &str, range: Option<&str>| {
            let mut request = Request::builder().uri(uri);
            if let Some(range) = range {
                request = request.header(header::RANGE, range);
            }
            serve(&files, &request.body(Vec::new()).unwrap())
        };
        let part = get(&format!("media://localhost/{}", opened.id), Some("bytes=2-4"));
        assert_eq!((part.status().as_u16(), part.body().as_slice()), (206, &b"234"[..]));
        assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 2-4/10");
        assert_eq!(get("media://localhost/0", None).body().len(), 10);
        assert_eq!(get("media://localhost/7", None).status().as_u16(), 404);
        assert_eq!(get("media://localhost//etc/hosts", None).status().as_u16(), 404);
        std::fs::remove_file(path).unwrap();
    }
}
