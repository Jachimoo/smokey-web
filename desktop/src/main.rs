#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod files;
#[cfg(target_os = "macos")]
mod menu;
#[cfg(target_os = "linux")]
mod speech;
#[cfg(any(target_os = "linux", all(test, unix)))]
mod stream;

use std::{path::PathBuf, sync::Mutex};

use files::Files;
#[cfg(target_os = "macos")]
use tauri::Emitter;
use tauri::{Manager, State};

/// Files given on the command line or opened from the file manager before the page was ready.
struct Waiting(Mutex<Option<Vec<PathBuf>>>);

/// From now on newly opened files are sent as "opened" events.
#[tauri::command]
fn waiting_files(waiting: State<Waiting>) -> Vec<PathBuf> {
    waiting.0.lock().unwrap().take().unwrap_or_default()
}

#[cfg(feature = "selftest")]
#[tauri::command]
fn selftest() -> Option<String> {
    std::env::var("SMOKEY_SELFTEST").ok()
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
fn set_menu() {}

/// False means that the page has to recognize speech itself.
#[cfg(not(target_os = "linux"))]
#[tauri::command]
fn has_native_speech() -> bool {
    false
}

fn main() {
    let arguments = std::env::args_os().skip(1).map(PathBuf::from).filter(|path| path.is_file());
    let current = std::env::current_dir().unwrap_or_default();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Files::default())
        .manage(Waiting(Mutex::new(Some(arguments.map(|path| current.join(path)).collect()))))
        .register_asynchronous_uri_scheme_protocol("media", |context, request, responder| {
            let app = context.app_handle().clone();
            std::thread::spawn(move || responder.respond(files::serve(&app.state::<Files>(), &request)));
        });
    #[cfg(target_os = "macos")]
    let builder = builder.on_menu_event(|app, event| menu::forward(app, event.id().as_ref()));
    #[cfg(target_os = "linux")]
    let builder = builder.manage(speech::Speech::default()).setup(|app| {
        let handle = app.handle().clone();
        let address = stream::start(move |id| handle.state::<Files>().path(id))?;
        let _ = app.state::<Files>().address.set(address);
        Ok(())
    });
    let app = builder
        .invoke_handler(tauri::generate_handler![
            files::open_paths,
            files::pick,
            files::choose_target,
            files::begin_write,
            files::write_chunk,
            files::finish_write,
            files::cancel_write,
            files::find_video,
            files::reveal,
            waiting_files,
            #[cfg(target_os = "macos")]
            menu::set_menu,
            #[cfg(not(target_os = "macos"))]
            set_menu,
            #[cfg(not(target_os = "linux"))]
            has_native_speech,
            #[cfg(target_os = "linux")]
            speech::has_native_speech,
            #[cfg(target_os = "linux")]
            speech::recognize,
            #[cfg(target_os = "linux")]
            speech::cancel_speech,
            #[cfg(feature = "selftest")]
            selftest,
        ])
        .build(tauri::generate_context!())
        .expect("the window could not be opened");
    app.run(|_app, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = _event {
            let paths: Vec<PathBuf> = urls.iter().filter_map(|url| url.to_file_path().ok()).collect();
            match _app.state::<Waiting>().0.lock().unwrap().as_mut() {
                Some(waiting) => waiting.extend(paths),
                None => drop(_app.emit("opened", paths)),
            }
        }
    });
}
