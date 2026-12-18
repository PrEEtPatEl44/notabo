mod commands;

use std::sync::Mutex;

use porridge_store::Store;
use tauri::{Manager, Runtime};

/// Template demo command, still used by the starter `App.tsx` on this branch.
/// Remove once the app shell (PRE-53) replaces it.
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {name}! You've been greeted from Rust!")
}

/// Registers every command the UI can call (shared with the contract test).
fn with_commands<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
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
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    with_commands(tauri::Builder::default())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // ~/Library/Application Support/<identifier>/porridge.db on macOS.
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(dir.join("porridge.db"))?;
            app.manage::<commands::Db>(Mutex::new(store));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod contract_tests;
