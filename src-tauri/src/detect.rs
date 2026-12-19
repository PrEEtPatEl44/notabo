//! Notices Zoom and Google Meet calls (porridge-detect) and offers to take
//! notes in a small always-on-top window, like Granola's prompt. Needs no
//! notification permission. Each call prompts once; dismissing lasts until
//! the app lets go of the mic.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use porridge_detect::{Browser, Event, Source, Tracker};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

use crate::commands::{self, Db, Recorder, Result};
use crate::settings::Settings;

pub const WINDOW: &str = "detected";
const POLL: Duration = Duration::from_secs(1);
/// A mic test or a voice search shouldn't prompt.
const HOLD: Duration = Duration::from_secs(5);
/// A brief mic drop (switching devices, rejoining) isn't the end of a call.
const GRACE: Duration = Duration::from_secs(10);

/// The call the prompt is showing, if any.
#[derive(Default)]
pub struct Detected(Mutex<Option<Prompt>>);

#[derive(Clone, Serialize)]
pub struct Prompt {
    #[serde(skip)]
    source: Option<Source>,
    /// "Zoom", "Google Meet", or "a call in Firefox".
    pub label: String,
}

/// Sent as the `detect` event; PRE-69 (auto-stop) builds on `ended`.
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum DetectEvent {
    Ended { source: Source },
}

fn wanted(settings: &Settings, s: Source) -> bool {
    let d = &settings.detection;
    d.detect_meetings
        && match s {
            Source::Zoom => d.zoom,
            Source::Browser(_) => d.meet,
        }
}

/// What to call a call, or `None` if it isn't one (a browser using the mic
/// with no Meet call open). A browser that can't be checked (Firefox, or
/// Automation permission refused) is offered with a generic label.
fn label(s: Source) -> Option<String> {
    match s {
        Source::Zoom => Some("Zoom".into()),
        Source::Browser(b) => match porridge_detect::meet::has_meet_call(b) {
            Some(true) => Some("Google Meet".into()),
            Some(false) => None,
            None => Some(format!("a call in {}", short(b))),
        },
    }
}

fn short(b: Browser) -> &'static str {
    match b {
        Browser::Chrome => "Chrome",
        Browser::Edge => "Edge",
        Browser::Brave => "Brave",
        other => other.name(),
    }
}

pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    std::thread::Builder::new()
        .name("porridge-detect".into())
        .spawn(move || watch(app))
        .ok();
}

fn watch<R: Runtime>(app: AppHandle<R>) {
    let own = std::process::id() as i32;
    let mut tracker = Tracker::new(HOLD, GRACE);
    #[cfg(debug_assertions)]
    let launched = Instant::now();
    loop {
        std::thread::sleep(POLL);
        let settings = app
            .state::<Db>()
            .run(|s| Ok(Settings::load(s).unwrap_or_default()))
            .unwrap_or_default();
        // Every call is tracked (auto-stop needs to know when it ends);
        // the settings only decide whether to prompt.
        #[allow(unused_mut)]
        let mut present: HashSet<Source> = match porridge_detect::mic_users() {
            Ok(users) => porridge_detect::sources(&users, own),
            Err(_) => HashSet::new(),
        };
        // Dev builds: `PORRIDGE_FAKE_CALL=zoom` pretends Zoom is on a call
        // for the first minute, to try the prompt without joining one. It
        // ends so a real Zoom call later still prompts.
        #[cfg(debug_assertions)]
        if std::env::var("PORRIDGE_FAKE_CALL").as_deref() == Ok("zoom")
            && launched.elapsed() < Duration::from_secs(60)
        {
            present.insert(Source::Zoom);
        }
        for event in tracker.update(Instant::now(), &present) {
            match event {
                Event::Started(s) if !wanted(&settings, s) => {}
                Event::Started(s) => {
                    // Asking a browser can wait on a permission dialog; don't
                    // hold up other calls' events meanwhile.
                    let app = app.clone();
                    std::thread::spawn(move || {
                        let label = label(s);
                        // Already taking notes: nothing to offer.
                        if app.state::<Recorder>().active.load(Ordering::Relaxed) {
                            return;
                        }
                        if let Some(label) = label {
                            show(
                                &app,
                                Prompt {
                                    source: Some(s),
                                    label,
                                },
                            );
                        }
                    });
                }
                Event::Ended(s) => {
                    let _ = app.emit("detect", DetectEvent::Ended { source: s });
                    let showing = app
                        .state::<Detected>()
                        .0
                        .lock()
                        .ok()
                        .and_then(|p| p.as_ref()?.source);
                    if showing == Some(s) {
                        hide(&app);
                    }
                }
            }
        }
    }
}

fn show<R: Runtime>(app: &AppHandle<R>, prompt: Prompt) {
    if let Ok(mut p) = app.state::<Detected>().0.lock() {
        *p = Some(prompt);
    }
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.emit("detected", ());
        let _ = w.show();
        return;
    }
    let (w, h) = (340.0, 76.0);
    let mut builder =
        WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("index.html#detected".into()))
            .title("Meeting detected")
            .inner_size(w, h)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .skip_taskbar(true)
            .focused(false);
    // Top right, under the menu bar.
    if let Ok(Some(m)) = app.primary_monitor() {
        let scale = m.scale_factor();
        let size = m.size().to_logical::<f64>(scale);
        builder = builder.position(size.width - w - 16.0, 40.0);
    }
    let _ = builder.build();
}

fn hide<R: Runtime>(app: &AppHandle<R>) {
    if let Ok(mut p) = app.state::<Detected>().0.lock() {
        *p = None;
    }
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.close();
    }
}

#[tauri::command]
pub fn detected_meeting(detected: tauri::State<'_, Detected>) -> Option<Prompt> {
    detected.0.lock().ok().and_then(|p| p.clone())
}

#[tauri::command]
pub fn dismiss_detected<R: Runtime>(app: AppHandle<R>) {
    hide(&app);
}

/// "Take notes": a new note named after the call, recording, opened in the
/// main window.
#[tauri::command]
pub async fn take_notes_for_detected<R: Runtime>(app: AppHandle<R>) -> Result<()> {
    let label = detected_meeting(app.state())
        .map(|p| p.label)
        .unwrap_or_else(|| "Meeting".into());
    let title = if label.starts_with("a call") {
        "Call".to_string()
    } else {
        format!("{label} call")
    };
    let meeting = app.state::<Db>().run(|s| s.create_meeting(&title))?;
    let started = commands::start_recording(
        app.clone(),
        app.state(),
        app.state(),
        app.state(),
        app.state(),
        meeting.id,
    )
    .await;
    if let Err(e) = started {
        // Don't leave an empty note behind; the prompt shows the error.
        let _ = app.state::<Db>().run(|s| s.purge(meeting.id));
        return Err(e);
    }
    hide(&app);
    crate::tray::show_main(&app);
    let _ = app.emit("open-note", meeting.id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_app_toggles() {
        let mut s = Settings::default();
        assert!(wanted(&s, Source::Zoom) && wanted(&s, Source::Browser(Browser::Arc)));
        s.detection.meet = false;
        assert!(wanted(&s, Source::Zoom) && !wanted(&s, Source::Browser(Browser::Arc)));
        s.detection.detect_meetings = false;
        assert!(!wanted(&s, Source::Zoom));
    }
}
