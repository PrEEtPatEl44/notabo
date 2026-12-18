mod commands;

use std::sync::Mutex;

use porridge_store::Store;
use tauri::Manager;

/// Template demo command, still used by the starter `App.tsx` on this branch.
/// Remove once the app shell (PRE-53) replaces it.
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {name}! You've been greeted from Rust!")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // ~/Library/Application Support/<identifier>/porridge.db on macOS.
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(dir.join("porridge.db"))?;
            app.manage::<commands::Db>(Mutex::new(store));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::create_meeting,
            commands::get_meeting,
            commands::list_meetings,
            commands::rename_meeting,
            commands::set_raw_notes,
            commands::get_transcript,
            commands::search,
            commands::trash_meeting,
            commands::restore_meeting,
            commands::list_trash,
            commands::empty_trash,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
