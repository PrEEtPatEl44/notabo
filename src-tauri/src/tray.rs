//! Menu-bar icon shown while a recording is live, so it's clear Porridge is
//! still listening after the window is closed.

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Runtime};

const TRAY_ID: &str = "porridge-recording";

/// Creates the (hidden) icon and its menu: Show Porridge, Stop recording.
pub fn install<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Porridge", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop recording", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &stop])?;
    let builder = TrayIconBuilder::with_id(TRAY_ID)
        // One colour: macOS paints it to suit a light or dark menu bar.
        .icon_templated(tauri::include_image!("icons/tray.png"))
        .tooltip("Porridge is recording")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "stop" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::commands::stop_and_enhance(&app).await;
                });
            }
            _ => {}
        });
    let tray = builder.build(app)?;
    tray.set_visible(false)?;
    Ok(())
}

pub fn set_recording<R: Runtime>(app: &AppHandle<R>, recording: bool) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_visible(recording);
    }
}

pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    let _ = app.show();
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
