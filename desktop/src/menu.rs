use std::collections::HashMap;

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    AppHandle, Emitter, Wry,
};

/// Replaces the menu bar with texts in the language of the page. Choosing an item sends its id to the page.
#[tauri::command]
pub fn set_menu(app: AppHandle, texts: HashMap<String, String>) -> tauri::Result<()> {
    let text = |key: &str| texts.get(key).cloned().unwrap_or_else(|| key.to_string());
    let item = |id: &str, key: &str, shortcut: &str| {
        MenuItem::with_id(&app, id, text(key), true, (!shortcut.is_empty()).then_some(shortcut))
    };
    let line = || PredefinedMenuItem::separator(&app);
    let named = |key: &str| Some(text(key));
    let submenu = |title: &str, items: &[&dyn tauri::menu::IsMenuItem<Wry>]| Submenu::with_items(&app, text(title), true, items);
    let menu = Menu::with_items(
        &app,
        &[
            &submenu("smokey", &[
                &PredefinedMenuItem::about(&app, named("About smokey").as_deref(), None)?,
                &line()?,
                &PredefinedMenuItem::hide(&app, named("Hide smokey").as_deref())?,
                &PredefinedMenuItem::hide_others(&app, named("Hide Others").as_deref())?,
                &line()?,
                // The system's own item quits without asking about unsaved changes.
                &item("quit", "Quit smokey", "CmdOrCtrl+Q")?,
            ])?,
            &submenu("File", &[
                &item("open", "Open Video or Project…", "CmdOrCtrl+O")?,
                &line()?,
                &item("save", "Save Project", "CmdOrCtrl+S")?,
                &item("save-as", "Save Project As…", "CmdOrCtrl+Shift+S")?,
                &line()?,
                &item("export", "Export MP4 Video…", "CmdOrCtrl+E")?,
                &item("export-srt", "Export SRT Captions…", "CmdOrCtrl+Shift+E")?,
            ])?,
            &submenu("Edit", &[
                &item("undo", "Undo", "CmdOrCtrl+Z")?,
                &item("redo", "Redo", "CmdOrCtrl+Shift+Z")?,
                &line()?,
                &PredefinedMenuItem::cut(&app, named("Cut Text").as_deref())?,
                &PredefinedMenuItem::copy(&app, named("Copy").as_deref())?,
                &PredefinedMenuItem::paste(&app, named("Paste").as_deref())?,
                &PredefinedMenuItem::select_all(&app, named("Select All").as_deref())?,
            ])?,
            &submenu("Window", &[
                &PredefinedMenuItem::minimize(&app, named("Minimize").as_deref())?,
                &PredefinedMenuItem::fullscreen(&app, named("Full Screen").as_deref())?,
            ])?,
        ],
    )?;
    app.set_menu(menu)?;
    Ok(())
}

pub fn forward(app: &AppHandle, id: &str) {
    let _ = app.emit("menu", id);
}
