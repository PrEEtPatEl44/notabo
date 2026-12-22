//! "This meeting is being transcribed": posts the consent message in the
//! call's chat through Accessibility (`porridge-ax`), off the main thread, and
//! tells the note how it went so a failure can be fixed with one click (Copy
//! message, paste it yourself).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::commands::Recorder;
#[cfg(target_os = "macos")]
use porridge_ax::{
    Failure, Patience, Stage,
    macos::{AxNode, WholePages},
    meet,
};
use porridge_core::MeetingId;
use porridge_detect::{Browser, Source};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

/// The latest result per note, for a note page that opens after the post.
#[derive(Default)]
pub struct Posts(Mutex<HashMap<MeetingId, ConsentPost>>);

/// Sent as the `consent` event, and returned by `consent_status`.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ConsentPost {
    pub meeting_id: MeetingId,
    /// "Zoom" or "Google Meet".
    pub app: String,
    pub message: String,
    pub posted: bool,
    /// Why it wasn't posted.
    pub reason: Option<String>,
    /// Porridge isn't allowed to use Accessibility yet.
    pub needs_permission: bool,
}

#[tauri::command]
pub fn consent_status(posts: State<'_, Posts>, id: MeetingId) -> Option<ConsentPost> {
    posts.0.lock().ok()?.get(&id).cloned()
}

/// Posts `message` in `source`'s chat on its own thread. `pid` is the call
/// app's process, if the detector saw it on the mic.
pub fn post<R: Runtime>(
    app: &AppHandle<R>,
    meeting_id: MeetingId,
    source: Source,
    pid: Option<i32>,
    message: String,
) {
    let app = app.clone();
    std::thread::Builder::new()
        .name("porridge-consent".into())
        .spawn(move || {
            // A busy recorder (starting or stopping) counts as recording.
            let recording = || {
                app.state::<Recorder>()
                    .try_snapshot()
                    .is_none_or(|r| r.is_some_and(|r| r.meeting_id == meeting_id))
            };
            let Some(result) = post_blocking(source, pid, &message, recording) else {
                return;
            };
            let post = ConsentPost {
                meeting_id,
                app: match source {
                    Source::Zoom => "Zoom",
                    Source::Browser(_) => "Google Meet",
                }
                .into(),
                posted: result.is_ok(),
                needs_permission: matches!(&result, Err(f) if f.stage == porridge_ax::Stage::Permission),
                reason: result.err().map(|f| f.reason),
                message,
            };
            if let Ok(mut posts) = app.state::<Posts>().0.lock() {
                posts.insert(meeting_id, post.clone());
            }
            let _ = app.emit("consent", post);
        })
        .ok();
}

/// `None` when there was nothing to post in: the browser call isn't a Meet
/// call, or the note stopped before the call was joined.
#[cfg(target_os = "macos")]
fn post_blocking(
    source: Source,
    pid: Option<i32>,
    message: &str,
    recording: impl Fn() -> bool,
) -> Option<Result<(), Failure>> {
    match source {
        Source::Zoom => Some(trusted().and_then(|()| post_in_zoom(pid, message))),
        Source::Browser(b) => {
            // `None` means it couldn't be checked (Firefox, or no Automation
            // permission): then look for a Meet page, but don't complain if
            // there isn't one, since the call may be on another site.
            let is_meet = porridge_detect::meet::has_meet_call(b);
            if is_meet == Some(false) {
                return None;
            }
            match trusted().and_then(|()| post_in_meet(b, message, recording)) {
                Ok(true) => Some(Ok(())),
                Ok(false) => None,
                Err(f)
                    if is_meet.is_none()
                        && matches!(f.stage, Stage::Permission | Stage::FindMeeting) =>
                {
                    None
                }
                Err(f) => Some(Err(f)),
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn trusted() -> Result<(), Failure> {
    if !porridge_ax::macos::trusted() {
        return Err(Failure {
            stage: Stage::Permission,
            reason: "Porridge needs Accessibility permission to post in the chat.".into(),
        });
    }
    Ok(())
}

/// Each Accessibility call waits at most this long.
#[cfg(target_os = "macos")]
const AX_TIMEOUT_SECS: f32 = 1.5;

#[cfg(target_os = "macos")]
fn post_in_zoom(pid: Option<i32>, message: &str) -> Result<(), Failure> {
    let main = main_pid("zoom.us");
    let pid = pid.or(main).ok_or(Failure {
        stage: Stage::FindMeeting,
        reason: "Zoom isn't running.".into(),
    })?;
    let post = |pid| {
        porridge_ax::zoom::post(
            &AxNode::app(pid, AX_TIMEOUT_SECS),
            message,
            Patience::default(),
        )
    };
    match post(pid) {
        // The process on the mic may be a helper without the windows.
        Err(f) if f.stage == Stage::FindMeeting && main.is_some_and(|m| m != pid) => {
            post(main.unwrap_or(pid))
        }
        r => r,
    }
}

/// `Ok(false)` if the note stopped before the call was joined.
#[cfg(target_os = "macos")]
fn post_in_meet(
    browser: Browser,
    message: &str,
    recording: impl Fn() -> bool,
) -> Result<bool, Failure> {
    // The process on the mic is a helper; the windows are the main one's.
    let pid = browser_pid(browser).ok_or(Failure {
        stage: Stage::FindMeeting,
        reason: format!("{} isn't running.", browser.name()),
    })?;
    let app = AxNode::app(pid, AX_TIMEOUT_SECS);
    let _whole = WholePages::of(&app);
    let joined = meet::wait_to_join(
        || meet::look(&app),
        recording,
        || std::thread::sleep(meet::LOOK_EVERY),
    )?;
    if joined {
        meet::post(&app, message, Patience::default())?;
    }
    Ok(joined)
}

#[cfg(not(target_os = "macos"))]
fn post_blocking(
    _: Source,
    _: Option<i32>,
    _: &str,
    _: impl Fn() -> bool,
) -> Option<Result<(), porridge_ax::Failure>> {
    None
}

/// The browser's main process, which has its windows.
#[cfg(target_os = "macos")]
pub(crate) fn browser_pid(browser: Browser) -> Option<i32> {
    main_pid(process_name(browser))
}

/// The browser's main process name, which is its app name except Firefox's.
#[cfg(target_os = "macos")]
fn process_name(browser: Browser) -> &'static str {
    match browser {
        Browser::Firefox => "firefox",
        b => b.name(),
    }
}

/// An app's main process (its helpers have longer names).
#[cfg(target_os = "macos")]
fn main_pid(name: &str) -> Option<i32> {
    let out = std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", name])
        .output()
        .ok()?;
    String::from_utf8(out.stdout)
        .ok()?
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()
}
