//! Notices Zoom and Google Meet calls (notabo-detect) and offers to take
//! notes in the overlay. Needs no notification permission. Each call prompts once; dismissing lasts until
//! the app lets go of the mic.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use notabo_core::{MeetingId, MeetingPlatform};
use notabo_detect::Source;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::app_icon::CallApp;
use crate::autostop::{Action, AutoStop, Countdown, Reason};
use crate::brain::{self, Brain, Input};
use crate::calendar;
use crate::commands::{self, Db, Recorder, Result};
use crate::consent;
use crate::overlay;
use crate::settings::Settings;

/// How long the "Stopping in…" countdown runs.
const STOP_WAIT: Duration = Duration::from_secs(15);
/// Stop after this long with nothing heard.
const SILENCE: Duration = Duration::from_secs(15 * 60);
/// A call only ends if the other people have been quiet this long too
/// (in case muting releases the mic).
const OTHERS_QUIET: Duration = Duration::from_secs(8);
const POLL: Duration = Duration::from_secs(1);

/// Auto-stop's state, shared with the countdown window's commands.
pub struct Ending(Mutex<AutoStop>);

impl Default for Ending {
    fn default() -> Self {
        // Dev builds: `NOTABO_SILENCE_SECS=30` to try the silence stop.
        #[cfg(debug_assertions)]
        let silence = std::env::var("NOTABO_SILENCE_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .map(Duration::from_secs)
            .unwrap_or(SILENCE);
        #[cfg(not(debug_assertions))]
        let silence = SILENCE;
        Self(Mutex::new(AutoStop::new(STOP_WAIT, silence, OTHERS_QUIET)))
    }
}

/// The call the prompt is showing, if any.
#[derive(Default)]
pub struct Detected(Mutex<Option<Prompt>>);

#[derive(Clone, Serialize)]
pub struct Prompt {
    #[serde(skip)]
    source: Option<Source>,
    /// "Zoom", "Google Meet", or "a call in Firefox".
    pub label: String,
    /// Whose logo to show.
    pub app: CallApp,
}

/// Sent as the `detect` event; PRE-69 (auto-stop) builds on `ended`.
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum DetectEvent {
    Ended { source: Source },
}

pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    std::thread::Builder::new()
        .name("notabo-detect".into())
        .spawn(move || watch(app))
        .ok();
}

/// Feeds `Brain` once a second from the OS and carries out what it decides.
fn watch<R: Runtime>(app: AppHandle<R>) {
    let own = std::process::id() as i32;
    let mut brain = Brain::default();
    let launched = Instant::now();
    let mut asleep = notabo_detect::time_asleep();
    // The recording and call last looked at, to note down where the call is.
    let mut placed = HashSet::new();
    loop {
        std::thread::sleep(POLL);
        let now_asleep = notabo_detect::time_asleep();
        let slept = brain::slept(asleep, now_asleep);
        asleep = now_asleep;
        let settings = app
            .state::<Db>()
            .run(|s| Ok(Settings::load(s).unwrap_or_default()))
            .unwrap_or_default();
        let users = notabo_detect::mic_users().unwrap_or_default();
        let mut present: HashSet<Source> = notabo_detect::sources(&users, own);
        // The consent message is posted in this process's windows.
        let zoom_pid = users
            .iter()
            .find(|u| u.pid != own && notabo_detect::classify(u) == Some(Source::Zoom))
            .map(|u| u.pid);
        if cfg!(debug_assertions) {
            let var = std::env::var("NOTABO_FAKE_CALL").ok();
            present.extend(brain::fake_call(var.as_deref(), launched.elapsed()));
        }
        let recording = app.state::<Recorder>().try_snapshot();
        if let Some(Some(rec)) = &recording {
            for &s in &present {
                let wanted = match s {
                    Source::Zoom => settings.detection.zoom,
                    Source::Browser(_) => settings.detection.meet,
                };
                if settings.detection.detect_meetings
                    && wanted
                    && placed.insert((rec.meeting_id, s))
                {
                    let (app, id) = (app.clone(), rec.meeting_id);
                    // Asking a browser can take a while.
                    std::thread::spawn(move || set_platform(&app, id, s));
                }
            }
        }
        let ending = app.state::<Ending>();
        let mut autostop = ending.0.lock().ok();
        let out = brain.step(
            autostop.as_deref_mut(),
            Input {
                now: Instant::now(),
                present: &present,
                settings: &settings,
                recording,
                slept,
            },
        );
        drop(autostop);
        for action in out.actions {
            act(&app, action);
        }
        for (meeting_id, s) in out.consent {
            let pid = if s == Source::Zoom { zoom_pid } else { None };
            consent::post(&app, meeting_id, s, pid, settings.consent.message.clone());
        }
        for s in out.offer {
            // Asking a browser can wait on a permission dialog; don't hold up
            // the next seconds meanwhile.
            let app = app.clone();
            std::thread::spawn(move || {
                let label = brain::label(s, notabo_detect::meet::has_meet_call);
                // Already taking notes: nothing to offer.
                if app.state::<Recorder>().active.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(label) = label {
                    let on = CallApp::of(s, label == brain::MEET);
                    show(
                        &app,
                        Prompt {
                            source: Some(s),
                            label,
                            app: on,
                        },
                    );
                }
            });
        }
        for s in out.ended {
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

fn act<R: Runtime>(app: &AppHandle<R>, action: Action) {
    overlay::sync(app);
    if let Action::Stop(id) = action {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            // Only the meeting the countdown was for.
            if app.state::<Recorder>().meeting_id().await == Some(id) {
                let _ = commands::stop_and_enhance(&app).await;
            }
        });
    }
}

fn show<R: Runtime>(app: &AppHandle<R>, prompt: Prompt) {
    // Joined from the reminder a moment ago, choosing no notes.
    if crate::reminder::joined_without_notes(app) {
        return;
    }
    // Already in the call it reminded about; this note gets its name.
    crate::reminder::hide(app);
    if let Ok(mut p) = app.state::<Detected>().0.lock() {
        *p = Some(prompt);
    }
    overlay::sync(app);
}

fn hide<R: Runtime>(app: &AppHandle<R>) {
    if let Ok(mut p) = app.state::<Detected>().0.lock() {
        *p = None;
    }
    overlay::sync(app);
}

/// What the "Stopping soon" card shows.
#[derive(Clone, Serialize)]
pub struct EndingView {
    reason: Reason,
    /// "Zoom ended", "No one has spoken for 15 minutes".
    message: String,
    remaining_ms: u64,
    total_ms: u64,
}

fn ending_view(c: Countdown, silence: Duration) -> EndingView {
    let message = match c.reason {
        Reason::CallEnded(Source::Zoom) => "Zoom call ended".to_string(),
        Reason::CallEnded(Source::Browser(_)) => "Call ended".to_string(),
        Reason::Silence => format!("Nothing heard for {} minutes", silence.as_secs() / 60),
    };
    EndingView {
        reason: c.reason,
        message,
        remaining_ms: c
            .deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as u64,
        total_ms: STOP_WAIT.as_millis() as u64,
    }
}

pub fn ending<R: Runtime>(app: &AppHandle<R>) -> Option<EndingView> {
    let state = app.state::<Ending>();
    let a = state.0.lock().ok()?;
    a.countdown().map(|c| ending_view(c, a.silence()))
}

/// "Keep recording": cancel the countdown.
#[tauri::command]
pub fn keep_recording<R: Runtime>(app: AppHandle<R>) {
    let action = app
        .state::<Ending>()
        .0
        .lock()
        .ok()
        .and_then(|mut a| a.keep(Instant::now()));
    if let Some(action) = action {
        act(&app, action);
    }
}

/// Notes down which app a note's call is in. The first call counts.
fn set_platform<R: Runtime>(app: &AppHandle<R>, id: MeetingId, s: Source) {
    let platform = match s {
        Source::Zoom => MeetingPlatform::Zoom,
        Source::Browser(b) if notabo_detect::meet::has_meet_call(b) == Some(true) => {
            MeetingPlatform::GoogleMeet
        }
        Source::Browser(_) => return,
    };
    let set = app.state::<Db>().run(|s| {
        let known = s.get_meeting(id)?.and_then(|r| r.meeting.platform);
        if known.is_none() {
            s.set_platform(id, platform)?;
        }
        Ok(known.is_none())
    });
    if set == Ok(true) {
        let _ = app.emit("note-linked", id);
    }
}

/// The call to offer notes for, if any.
pub fn prompt<R: Runtime>(app: &AppHandle<R>) -> Option<Prompt> {
    app.state::<Detected>()
        .0
        .lock()
        .ok()
        .and_then(|p| p.clone())
}

#[tauri::command]
pub fn dismiss_detected<R: Runtime>(app: AppHandle<R>) {
    hide(&app);
}

/// "Take notes": a new note named after the call, recording, opened in the
/// main window.
#[tauri::command]
pub async fn take_notes_for_detected<R: Runtime>(app: AppHandle<R>) -> Result<()> {
    let label = prompt(&app)
        .map(|p| p.label)
        .unwrap_or_else(|| "Meeting".into());
    let title = if label.starts_with("a call") {
        "Call".to_string()
    } else {
        format!("{label} call")
    };
    let db = app.state::<Db>();
    if let Some(id) = db.run(|s| calendar::prepared(s, chrono::Utc::now()))? {
        commands::take_notes(&app, id).await?;
        hide(&app);
        return Ok(());
    }
    let meeting = db.run(|s| s.create_meeting(&title))?;
    if let Err(e) = commands::take_notes(&app, meeting.id).await {
        // Don't leave an empty note behind; the prompt shows the error.
        let _ = app.state::<Db>().run(|s| s.purge(meeting.id));
        crate::recordings::delete(&app.state(), meeting.id);
        return Err(e);
    }
    hide(&app);
    Ok(())
}
