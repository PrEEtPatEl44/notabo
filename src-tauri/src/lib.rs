mod app_icon;
mod autostop;
mod brain;
mod calendar;
mod commands;
mod connection;
mod consent;
mod detect;
mod google_sign_in;
mod library;
mod local_stt;
mod moved;
mod overlay;
mod panel;
mod recording;
mod recordings;
mod reminder;
mod secrets;
mod settings;
mod talking;
mod tray;

use notabo_store::Store;
use tauri::{Manager, Runtime};

/// Registers every command the UI can call (shared with the contract test).
fn with_commands<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        detect::dismiss_detected,
        detect::take_notes_for_detected,
        detect::keep_recording,
        consent::consent_status,
        consent::allow_call_apps,
        calendar::calendar_view,
        calendar::refresh_calendar,
        calendar::connect_calendar,
        calendar::disconnect_calendar,
        calendar::open_event,
        calendar::note_details,
        calendar::event_choices,
        calendar::choose_event,
        reminder::dismiss_reminder,
        reminder::snooze_reminder,
        reminder::join_reminder,
        app_icon::app_icon,
        overlay::overlay_view,
        overlay::overlay_solid,
        overlay::open_recording_note,
        panel::drag_popup,
        commands::create_meeting,
        commands::get_meeting,
        commands::list_meetings,
        commands::who_was_in,
        commands::rename_meeting,
        commands::count_unnamed,
        commands::name_old_notes,
        commands::set_raw_notes,
        commands::get_transcript,
        commands::get_speakers,
        commands::speaker_candidates,
        commands::name_speaker,
        commands::search,
        commands::trash_meeting,
        commands::restore_meeting,
        commands::list_trash,
        commands::empty_trash,
        commands::app_status,
        commands::get_settings,
        commands::save_settings,
        commands::test_connection,
        commands::sign_in_with_google,
        commands::sign_out,
        commands::start_recording,
        commands::pause_recording,
        commands::stop_recording,
        commands::discard_recording,
        commands::recording_status,
        recordings::list_recordings,
        recordings::reveal_recording,
        commands::enhance_notes,
        commands::save_enhanced_notes,
        commands::list_templates,
        commands::save_template,
        commands::delete_template,
        commands::set_note_template,
        commands::get_chat,
        commands::ask_meeting,
        library::ask_library,
        library::list_library_chats,
        library::get_library_chat,
        library::delete_library_chat,
        commands::list_recipes,
        commands::save_recipe,
        commands::delete_recipe,
    ])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    with_commands(tauri::Builder::default())
        // Ready before setup: the main window's first focus event needs it.
        .manage(overlay::Overlay::default())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // ~/Library/Application Support/<identifier>/notabo.db on macOS.
            // If it can't be opened the app still starts and shows why.
            let store = app
                .path()
                .app_data_dir()
                .map_err(|e| e.to_string())
                .and_then(|dir| {
                    moved::bring_over_to(&dir)
                        .map_err(|e| format!("Couldn't move your notes: {e}"))?;
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    Store::open(dir.join(moved::DB)).map_err(|e| e.to_string())
                });
            if let Ok(settings) = store
                .as_ref()
                .map_err(|e| e.clone())
                .and_then(settings::Settings::load)
            {
                app.set_theme(settings.appearance.theme());
            }
            app.manage(commands::Db::new(store));
            let recordings = app.path().app_data_dir().ok().map(|d| d.join("recordings"));
            if let Some(root) = &recordings {
                // Takes cut off by a quit or crash: listed now, before anything
                // can record, and finished in the background.
                let left = recordings::left_over(root);
                if !left.is_empty() {
                    std::thread::spawn(move || recordings::finish_all(&left));
                }
            }
            app.manage(recordings::Recordings(recordings));
            app.manage(secret_store());
            app.manage(calendar_secret_store());
            app.manage(calendar::Calendar::default());
            app.manage(reminder::Reminder::default());
            app.manage(dev_env());
            app.manage(commands::Recorder::default());
            app.manage(detect::Detected::default());
            app.manage(detect::Ending::default());
            app.manage(consent::Posts::default());
            detect::spawn(app.handle().clone());
            calendar::spawn(app.handle().clone());
            reminder::spawn(app.handle().clone());
            // The menu-bar icon is a nicety; never let it stop the app starting.
            if let Err(e) = tray::install(app.handle()) {
                eprintln!("notabo: menu-bar icon unavailable: {e}");
            }
            Ok(())
        })
        // Closing the main window only hides it: a recording keeps going
        // (with the menu-bar icon to bring it back or stop), and calls are
        // still noticed. The Dock icon brings it back; ⌘Q quits.
        .on_window_event(|window, event| {
            overlay::on_window_event(window, event);
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Clicking the Dock icon brings a hidden window back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                tray::show_main(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}

#[cfg(test)]
mod contract_tests;

fn secret_store() -> secrets::Secrets {
    #[cfg(target_os = "macos")]
    return Box::new(secrets::Cached::new(secrets::Keychain::device_token()));
    #[cfg(not(target_os = "macos"))]
    return Box::new(secrets::Memory::default());
}

fn calendar_secret_store() -> secrets::CalendarSecret {
    #[cfg(target_os = "macos")]
    let store = secrets::Cached::new(secrets::Keychain::google_calendar());
    #[cfg(not(target_os = "macos"))]
    let store = secrets::Memory::default();
    secrets::CalendarSecret(Box::new(store))
}

/// Dev builds read `NOTABO_SERVER_URL` and `NOTABO_DEVICE_TOKEN` from the
/// repo's `.env`. Release builds never do.
fn dev_env() -> commands::DevEnv {
    if !cfg!(debug_assertions) {
        return commands::DevEnv::default();
    }
    let env_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env");
    let vars: std::collections::HashMap<String, String> = dotenvy::from_path_iter(env_file)
        .map(|it| it.filter_map(Result::ok).collect())
        .unwrap_or_default();
    let get = |k: &str| {
        std::env::var(k)
            .ok()
            .or_else(|| vars.get(k).cloned())
            .filter(|v| !v.trim().is_empty())
    };
    commands::DevEnv {
        server_url: get("NOTABO_SERVER_URL"),
        device_token: get("NOTABO_DEVICE_TOKEN"),
    }
}
