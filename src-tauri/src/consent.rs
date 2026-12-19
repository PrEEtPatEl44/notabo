//! "This meeting is being transcribed": posts the consent message in the
//! call's chat through Accessibility (`porridge-ax`), off the main thread, and
//! tells the note how it went so a failure can be fixed with one click (Copy
//! message, paste it yourself).

use std::collections::HashMap;
use std::sync::Mutex;

use porridge_core::MeetingId;
use porridge_detect::Source;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

/// The latest result per note, for a note page that opens after the post.
#[derive(Default)]
pub struct Posts(Mutex<HashMap<MeetingId, ConsentPost>>);

/// Sent as the `consent` event, and returned by `consent_status`.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ConsentPost {
    pub meeting_id: MeetingId,
    /// "Zoom".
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
            let result = post_blocking(source, pid, &message);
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

#[cfg(target_os = "macos")]
fn post_blocking(
    source: Source,
    pid: Option<i32>,
    message: &str,
) -> Result<(), porridge_ax::Failure> {
    use porridge_ax::{Failure, Patience, Stage, macos::AxNode};
    if !porridge_ax::macos::trusted() {
        return Err(Failure {
            stage: Stage::Permission,
            reason: "Porridge needs Accessibility permission to post in the chat.".into(),
        });
    }
    match source {
        Source::Zoom => {
            let main = zoom_pid();
            let pid = pid.or(main).ok_or(Failure {
                stage: Stage::FindMeeting,
                reason: "Zoom isn't running.".into(),
            })?;
            // Each Accessibility call waits at most 1.5 s.
            let post =
                |pid| porridge_ax::zoom::post(&AxNode::app(pid, 1.5), message, Patience::default());
            match post(pid) {
                // The process on the mic may be a helper without the windows.
                Err(f) if f.stage == Stage::FindMeeting && main.is_some_and(|m| m != pid) => {
                    post(main.unwrap_or(pid))
                }
                r => r,
            }
        }
        Source::Browser(_) => Err(Failure {
            stage: Stage::FindMeeting,
            reason: "Posting in Google Meet isn't supported yet.".into(),
        }),
    }
}

#[cfg(not(target_os = "macos"))]
fn post_blocking(_: Source, _: Option<i32>, _: &str) -> Result<(), porridge_ax::Failure> {
    Err(porridge_ax::Failure {
        stage: porridge_ax::Stage::Permission,
        reason: "Only supported on macOS.".into(),
    })
}

/// Zoom's main process, when the detector didn't see it on the mic.
#[cfg(target_os = "macos")]
fn zoom_pid() -> Option<i32> {
    let out = std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", "zoom.us"])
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
