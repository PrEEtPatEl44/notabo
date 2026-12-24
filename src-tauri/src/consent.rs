//! "This meeting is being transcribed": posts the consent message in the
//! call's chat through Accessibility (`notabo-ax`), off the main thread, and
//! tells the note how it went so a failure can be fixed with one click (Copy
//! message, paste it yourself).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::commands::{Db, Recorder};
use notabo_ax::{Failure, Stage};
#[cfg(target_os = "macos")]
use notabo_ax::{
    Patience,
    macos::{AxNode, WholePages},
    meet,
};
use notabo_core::MeetingId;
use notabo_detect::{Browser, Source};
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
    /// Not posted yet, but it will be once `reason` is out of the way.
    pub waiting: bool,
    /// Why it isn't posted.
    pub reason: Option<String>,
    /// Notabo isn't allowed to use the call's app yet.
    pub needs_permission: bool,
}

#[tauri::command]
pub fn consent_status(posts: State<'_, Posts>, id: MeetingId) -> Option<ConsentPost> {
    posts.0.lock().ok()?.get(&id).cloned()
}

/// "Allow" in the note: macOS's own question about the apps using the mic.
#[tauri::command]
pub fn allow_call_apps() {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        let users = notabo_detect::mic_users().unwrap_or_default();
        let ids: Vec<_> = notabo_detect::sources(&users, std::process::id() as i32)
            .into_iter()
            .map(Source::bundle_id)
            .collect();
        if !ids.is_empty() {
            notabo_ax::macos::ask_for(&ids);
        }
    }
}

/// Whether Notabo may read and use this call's app: posting in the chat and
/// seeing who's talking need that. If not, macOS asks the user, once for each
/// app until Notabo is opened again.
#[cfg(target_os = "macos")]
pub(crate) fn may_use(source: Source) -> bool {
    static ASKED: Mutex<Option<std::collections::HashSet<Source>>> = Mutex::new(None);
    if notabo_ax::macos::trusted_for(source.bundle_id()) {
        return true;
    }
    if let Ok(mut asked) = ASKED.lock()
        && asked.get_or_insert_default().insert(source)
    {
        notabo_ax::macos::ask_for(&[source.bundle_id()]);
    }
    false
}

/// What to tell the user to allow, and where macOS keeps it.
#[cfg(target_os = "macos")]
fn how_to_allow(source: Source, per_app: bool) -> String {
    let app = source.app_name();
    if per_app {
        format!(
            "Notabo isn't allowed to use {app}. Allow it in System Settings › Privacy & Security › \
             System & App Protection Override; {app} is the only app it needs for this."
        )
    } else {
        format!(
            "Notabo isn't allowed to use {app}. Turn Notabo on in System Settings › Privacy & \
             Security › Accessibility."
        )
    }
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
        .name("notabo-consent".into())
        .spawn(move || {
            // A busy recorder (starting or stopping) counts as recording.
            let recording = || {
                app.state::<Recorder>()
                    .try_snapshot()
                    .is_none_or(|r| r.is_some_and(|r| r.meeting_id == meeting_id))
            };
            let mut last: Option<Failure> = None;
            let tell = |f: Failure| {
                if last.as_ref() != Some(&f) {
                    show(&app, meeting_id, source, &message, Err(&f), true);
                    last = Some(f);
                }
            };
            match post_blocking(source, pid, &message, recording, tell) {
                Outcome::Posted => show(&app, meeting_id, source, &message, Ok(()), false),
                Outcome::Failed(f) => show(&app, meeting_id, source, &message, Err(&f), false),
                // Still waiting for something the user was told about.
                Outcome::Stopped if last.is_some() => {
                    let f = last.as_ref().map_or(Ok(()), Err);
                    show(&app, meeting_id, source, &message, f, false);
                }
                Outcome::Stopped => log("the note stopped before the call was joined"),
                Outcome::NotMeet => log("this browser's call isn't on Google Meet"),
            }
        })
        .ok();
}

/// How it ended.
enum Outcome {
    Posted,
    Failed(Failure),
    /// The note stopped first.
    Stopped,
    NotMeet,
}

fn log(what: &str) {
    eprintln!("notabo: consent message: {what}");
}

/// Tells the note and the overlay how it's going, and keeps it: with the note,
/// and in the log. Neither gets the message or anyone's name.
fn show<R: Runtime>(
    app: &AppHandle<R>,
    meeting_id: MeetingId,
    source: Source,
    message: &str,
    result: Result<(), &Failure>,
    waiting: bool,
) {
    let post = ConsentPost {
        meeting_id,
        app: match source {
            Source::Zoom => "Zoom",
            Source::Browser(_) => "Google Meet",
        }
        .into(),
        message: message.into(),
        posted: result.is_ok(),
        waiting,
        needs_permission: result.is_err_and(|f| f.stage == Stage::Permission),
        reason: result.err().map(|f| f.reason.clone()),
    };
    match result {
        Ok(()) => log(&format!("posted in {}", post.app)),
        Err(f) => log(&format!(
            "{} in {} ({:?}): {f}",
            if waiting { "waiting" } else { "not posted" },
            post.app,
            f.stage
        )),
    }
    let saved = app
        .state::<Db>()
        .run(|s| s.save_consent_post(meeting_id, &post.app, post.posted, post.reason.as_deref()));
    if let Err(e) = saved {
        log(&format!("couldn't save how it went: {e}"));
    }
    if let Ok(mut posts) = app.state::<Posts>().0.lock() {
        posts.insert(meeting_id, post.clone());
    }
    let _ = app.emit("consent", post);
}

#[cfg(target_os = "macos")]
fn post_blocking(
    source: Source,
    pid: Option<i32>,
    message: &str,
    recording: impl Fn() -> bool,
    mut tell: impl FnMut(Failure),
) -> Outcome {
    // `None` means it couldn't be checked (Firefox, or no Automation
    // permission): then look for a Meet page, but don't complain if there
    // isn't one, since the call may be on another site.
    let is_meet = match source {
        Source::Zoom => Some(true),
        Source::Browser(b) => notabo_detect::meet::has_meet_call(b),
    };
    if is_meet == Some(false) {
        return Outcome::NotMeet;
    }
    // Allowing it while the call goes on is soon enough.
    while !may_use(source) {
        if !recording() {
            return Outcome::Stopped;
        }
        tell(Failure {
            stage: Stage::Permission,
            reason: how_to_allow(source, notabo_ax::macos::per_app()),
        });
        std::thread::sleep(meet::LOOK_EVERY);
    }
    let result = match source {
        Source::Zoom => post_in_zoom(pid, message).map(|()| true),
        Source::Browser(b) => post_in_meet(b, message, recording, |f| {
            if is_meet.is_some() {
                tell(f);
            }
        }),
    };
    match result {
        Ok(true) => Outcome::Posted,
        Ok(false) => Outcome::Stopped,
        Err(f) => Outcome::Failed(f),
    }
}

/// Each Accessibility call waits at most this long.
#[cfg(target_os = "macos")]
const AX_TIMEOUT_SECS: f32 = 1.5;

#[cfg(target_os = "macos")]
pub(crate) fn post_in_zoom(pid: Option<i32>, message: &str) -> Result<(), Failure> {
    let main = main_pid("zoom.us");
    let pid = pid.or(main).ok_or(Failure {
        stage: Stage::FindMeeting,
        reason: "Zoom isn't running.".into(),
    })?;
    let post = |pid| {
        notabo_ax::zoom::post(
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

/// `Ok(false)` if the note stopped before the message could be posted.
#[cfg(target_os = "macos")]
pub(crate) fn post_in_meet(
    browser: Browser,
    message: &str,
    recording: impl Fn() -> bool,
    tell: impl FnMut(Failure),
) -> Result<bool, Failure> {
    // The process on the mic is a helper; the windows are the main one's.
    let pid = browser_pid(browser).ok_or(Failure {
        stage: Stage::FindMeeting,
        reason: format!("{} isn't running.", browser.name()),
    })?;
    let app = AxNode::app(pid, AX_TIMEOUT_SECS);
    let _whole = WholePages::of(&app);
    meet::post_when_joined(
        &app,
        message,
        Patience::default(),
        recording,
        || std::thread::sleep(meet::LOOK_EVERY),
        tell,
    )
}

#[cfg(not(target_os = "macos"))]
fn post_blocking(
    _: Source,
    _: Option<i32>,
    _: &str,
    _: impl Fn() -> bool,
    _: impl FnMut(Failure),
) -> Outcome {
    Outcome::NotMeet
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
    // Never the user's own browser or Zoom, open at the same time.
    #[cfg(test)]
    if let Some(pid) = crate::pretend::app() {
        return Some(pid);
    }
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn says_where_this_mac_keeps_the_permission() {
        let brave = Source::Browser(Browser::Brave);
        let new = how_to_allow(brave, true);
        assert!(new.contains("Brave Browser") && new.contains("System & App Protection Override"));
        let old = how_to_allow(Source::Zoom, false);
        assert!(old.contains("Zoom") && old.ends_with("Accessibility."));
    }
}
