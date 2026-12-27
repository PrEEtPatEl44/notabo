//! Commands the UI calls through `invoke`. They are thin wrappers over
//! `notabo_store::Store`, settings and the Keychain; errors reach the UI as
//! their message.

use std::sync::Mutex;

use notabo_core::{Meeting, MeetingId, TranscriptSegment};
use notabo_store::{MeetingRecord, MeetingSummary, SearchHit, Store};
use serde::Serialize;
use tauri::{Manager, State};

use crate::connection::{self, ConnectionReport};
use crate::secrets::Secrets;
use crate::settings::Settings;

/// The local database, or why it couldn't be opened. The app still starts
/// without it so it can show the reason instead of quitting.
pub struct Db {
    store: std::result::Result<Mutex<Store>, String>,
}

impl Db {
    pub fn new(store: std::result::Result<Store, String>) -> Self {
        Self {
            store: store.map(Mutex::new),
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.store.as_ref().err().map(String::as_str)
    }

    /// Runs `f` on the store (for code outside a command, e.g. the recorder).
    pub fn run<T>(&self, f: impl FnOnce(&Store) -> notabo_store::Result<T>) -> Result<T> {
        let store = match &self.store {
            Ok(store) => store,
            Err(e) => return Err(format!("The local database couldn't be opened: {e}")),
        };
        let store = store
            .lock()
            .map_err(|_| "the database is unavailable".to_string())?;
        f(&store).map_err(|e| e.to_string())
    }
}

/// Values from `.env` in dev builds only (`NOTABO_SERVER_URL`,
/// `NOTABO_DEVICE_TOKEN`). Settings and the Keychain take precedence.
#[derive(Default)]
pub struct DevEnv {
    pub server_url: Option<String>,
    pub device_token: Option<String>,
}

pub type Result<T> = std::result::Result<T, String>;

fn with<T>(db: &State<'_, Db>, f: impl FnOnce(&Store) -> notabo_store::Result<T>) -> Result<T> {
    db.run(f)
}

#[tauri::command]
pub fn create_meeting(db: State<'_, Db>, title: String) -> Result<Meeting> {
    with(&db, |s| s.create_meeting(&title))
}

#[tauri::command]
pub fn get_meeting(db: State<'_, Db>, id: MeetingId) -> Result<Option<MeetingRecord>> {
    with(&db, |s| s.get_meeting(id))
}

#[tauri::command]
pub fn list_meetings(
    db: State<'_, Db>,
    limit: usize,
    offset: usize,
) -> Result<Vec<MeetingSummary>> {
    with(&db, |s| s.list_meetings(limit, offset))
}

#[tauri::command]
pub fn who_was_in(db: State<'_, Db>) -> Result<std::collections::HashMap<MeetingId, Vec<String>>> {
    with(&db, |s| s.who_was_in())
}

#[tauri::command]
pub fn rename_meeting(db: State<'_, Db>, id: MeetingId, title: String) -> Result<()> {
    with(&db, |s| s.rename_meeting(id, &title))
}

#[tauri::command]
pub fn set_raw_notes(db: State<'_, Db>, id: MeetingId, notes: String) -> Result<()> {
    with(&db, |s| s.set_raw_notes(id, &notes))
}

#[tauri::command]
pub fn get_transcript(db: State<'_, Db>, id: MeetingId) -> Result<Vec<TranscriptSegment>> {
    with(&db, |s| s.transcript(id))
}

/// The other voices in a meeting, named where we can tell.
#[tauri::command]
pub fn get_speakers(db: State<'_, Db>, id: MeetingId) -> Result<Vec<notabo_store::Speaker>> {
    with(&db, |s| s.speakers(id))
}

/// Someone a speaker could be.
#[derive(serde::Serialize)]
pub struct Candidate {
    id: notabo_core::PersonId,
    name: String,
    /// In this meeting: invited, or already named.
    here: bool,
}

/// Everyone a speaker could be, people in this meeting first.
#[tauri::command]
pub fn speaker_candidates(db: State<'_, Db>, id: MeetingId) -> Result<Vec<Candidate>> {
    with(&db, |s| {
        let here = s.attendees(id)?;
        let mut all: Vec<Candidate> = s
            .people()?
            .into_iter()
            .map(|(p, _)| Candidate {
                id: p.id,
                name: p.display_name(),
                here: here.iter().any(|h| h.id == p.id),
            })
            .collect();
        all.sort_by_key(|c| !c.here);
        Ok(all)
    })
}

/// Says who a speaker is in the whole meeting: someone known, or a new name.
/// Neither takes the name back.
#[tauri::command]
pub fn name_speaker<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    db: State<'_, Db>,
    id: MeetingId,
    label: String,
    person: Option<notabo_core::PersonId>,
    name: Option<String>,
) -> Result<()> {
    use tauri::Emitter;
    with(&db, |s| {
        let person = match (person, name) {
            (Some(p), _) => Some(p),
            (None, Some(name)) => Some(s.person_named(&name)?.id),
            (None, None) => None,
        };
        s.name_speaker(id, &label, person)
    })?;
    // The overlay shows the same names.
    let _ = app.emit("speakers", id);
    Ok(())
}

#[tauri::command]
pub fn search(db: State<'_, Db>, query: String, limit: usize) -> Result<Vec<SearchHit>> {
    with(&db, |s| s.search(&query, limit))
}

#[tauri::command]
pub fn trash_meeting(db: State<'_, Db>, id: MeetingId) -> Result<()> {
    with(&db, |s| s.trash(id))
}

#[tauri::command]
pub fn restore_meeting(db: State<'_, Db>, id: MeetingId) -> Result<()> {
    with(&db, |s| s.restore(id))
}

#[tauri::command]
pub fn list_trash(db: State<'_, Db>) -> Result<Vec<MeetingSummary>> {
    with(&db, |s| s.list_trash())
}

/// Permanently deletes everything in the trash, saved audio included. The
/// UI asks first.
#[tauri::command]
pub fn empty_trash(
    db: State<'_, Db>,
    recordings: State<'_, crate::recordings::Recordings>,
) -> Result<usize> {
    let trashed = with(&db, |s| s.list_trash())?;
    let n = with(&db, |s| s.empty_trash())?;
    for m in trashed {
        crate::recordings::delete(&recordings, m.id);
    }
    Ok(n)
}

// ---------- app status and settings ----------

#[derive(Serialize)]
pub struct AppStatus {
    /// Set when the local database couldn't be opened.
    pub db_error: Option<String>,
    /// A server URL and a credential (session or device token) are available
    /// (settings, Keychain or dev `.env`).
    pub server_connected: bool,
}

// Commands that read the Keychain are async so they run off the main
// thread: a Keychain prompt would otherwise freeze every window, popups
// included, until it's answered.
#[tauri::command]
pub async fn app_status(
    db: State<'_, Db>,
    secrets: State<'_, Secrets>,
    dev: State<'_, DevEnv>,
) -> Result<AppStatus> {
    let settings = load_settings(&db);
    let connected = effective_url(&settings, &dev).is_some()
        && effective_token(&secrets, &dev).ok().flatten().is_some();
    Ok(AppStatus {
        db_error: db.error().map(str::to_string),
        server_connected: connected,
    })
}

#[derive(Serialize)]
pub struct SettingsView {
    pub settings: Settings,
    /// A credential (session or device token) is saved in the Keychain. The
    /// token itself never leaves Rust.
    pub device_token_saved: bool,
    /// The Google account this app signed in with, if any.
    pub signed_in_email: Option<String>,
    /// Dev builds: values come from `.env` when Settings don't set them.
    pub dev_server_url: Option<String>,
    pub dev_device_token: bool,
}

pub fn load_settings(db: &State<'_, Db>) -> Settings {
    match &db.store {
        Ok(store) => store
            .lock()
            .ok()
            .and_then(|s| Settings::load(&s).ok())
            .unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

fn effective_url(settings: &Settings, dev: &DevEnv) -> Option<String> {
    settings
        .server_url
        .clone()
        .or_else(|| dev.server_url.clone())
}

/// The server's URL and this Mac's credential for it.
pub fn server<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<(String, String)> {
    let dev = app.state::<DevEnv>();
    let url = effective_url(&load_settings(&app.state()), &dev)
        .ok_or("Add your Notabo server URL first")?;
    let token = effective_token(&app.state::<Secrets>(), &dev)?
        .ok_or("Sign in to your Notabo server first")?;
    Ok((url.trim_end_matches('/').to_string(), token))
}

fn effective_token(secrets: &Secrets, dev: &DevEnv) -> Result<Option<String>> {
    Ok(secrets.get()?.or_else(|| dev.device_token.clone()))
}

#[tauri::command]
pub async fn get_settings(
    db: State<'_, Db>,
    secrets: State<'_, Secrets>,
    dev: State<'_, DevEnv>,
) -> Result<SettingsView> {
    Ok(SettingsView {
        settings: load_settings(&db),
        device_token_saved: secrets.get()?.is_some(),
        signed_in_email: signed_in_email(&db),
        dev_server_url: dev.server_url.clone(),
        dev_device_token: dev.device_token.is_some(),
    })
}

#[tauri::command]
pub fn save_settings<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    db: State<'_, Db>,
    settings: Settings,
) -> Result<()> {
    let store = match &db.store {
        Ok(store) => store
            .lock()
            .map_err(|_| "the database is unavailable".to_string())?,
        Err(e) => return Err(format!("Settings can't be saved: {e}")),
    };
    settings.save(&store)?;
    drop(store);
    // The contract tests' stand-in for a real app can't change its theme.
    #[cfg(not(test))]
    app.set_theme(settings.appearance.theme());
    // The overlay may have been turned on or off.
    crate::overlay::sync(&app);
    Ok(())
}

/// Where the signed-in email is kept (not secret, unlike the session token).
const ACCOUNT_KEY: &str = "account_email";

fn signed_in_email(db: &State<'_, Db>) -> Option<String> {
    let store = db.store.as_ref().ok()?.lock().ok()?;
    store
        .setting(ACCOUNT_KEY)
        .ok()
        .flatten()
        .filter(|e| !e.is_empty())
}

fn set_signed_in_email(db: &State<'_, Db>, email: &str) -> Result<()> {
    with(db, |s| s.set_setting(ACCOUNT_KEY, email))
}

/// Signs in with Google in the system browser and keeps the server's session
/// token in the Keychain. Returns the signed-in email.
#[tauri::command]
pub async fn sign_in_with_google<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    db: State<'_, Db>,
    secrets: State<'_, Secrets>,
    dev: State<'_, DevEnv>,
) -> Result<String> {
    use tauri_plugin_opener::OpenerExt;
    let settings = load_settings(&db);
    let Some(url) = effective_url(&settings, &dev) else {
        return Err("Add your Notabo server URL first".into());
    };
    let signed_in = crate::google_sign_in::sign_in(&url, |auth_url| {
        app.opener()
            .open_url(auth_url, None::<&str>)
            .map_err(|e| format!("Couldn't open the browser: {e}"))
    })
    .await?;
    secrets.set(&signed_in.token)?;
    set_signed_in_email(&db, &signed_in.email)?;
    Ok(signed_in.email)
}

/// Forgets the session (or device token) on this Mac.
#[tauri::command]
pub async fn sign_out(db: State<'_, Db>, secrets: State<'_, Secrets>) -> Result<()> {
    secrets.delete()?;
    set_signed_in_email(&db, "")
}

/// The Settings "Test" button.
#[tauri::command]
pub async fn test_connection(
    db: State<'_, Db>,
    secrets: State<'_, Secrets>,
    dev: State<'_, DevEnv>,
) -> Result<ConnectionReport> {
    let settings = load_settings(&db);
    let url = effective_url(&settings, &dev);
    let token = effective_token(&secrets, &dev)?;
    let report = connection::test(url.as_deref(), token.as_deref()).await;
    // A refused Google session is useless: forget it so Settings offers
    // "Sign in with Google" again. Dev device tokens from .env are left alone.
    if report.signed_out && secrets.get()?.is_some_and(|t| t.starts_with("pss_")) {
        secrets.delete()?;
        set_signed_in_email(&db, "")?;
    }
    Ok(report)
}

// ---------- recording ----------

/// The live recording, if any. `active` mirrors it for sync callers (the
/// window-close handler).
#[derive(Default)]
pub struct Recorder {
    session: tokio::sync::Mutex<Option<crate::recording::Session>>,
    pub active: std::sync::atomic::AtomicBool,
}

impl Recorder {
    /// The note being recorded, waiting for the recorder if it's busy.
    pub async fn meeting_id(&self) -> Option<MeetingId> {
        self.session.lock().await.as_ref().map(|s| s.meeting_id)
    }

    /// The recording as auto-stop sees it, for the detector thread. `None`
    /// if the recorder is busy (starting or stopping): skip this tick.
    pub fn try_snapshot(&self) -> Option<Option<crate::autostop::Recording>> {
        let slot = self.session.try_lock().ok()?;
        Some(slot.as_ref().map(|s| crate::autostop::Recording {
            meeting_id: s.meeting_id,
            paused: s.is_paused(),
            quiet_for: s.quiet_for(),
            others_quiet_for: s.others_quiet_for(),
        }))
    }
}

#[derive(Serialize)]
pub struct RecordingStatus {
    pub meeting_id: MeetingId,
    pub paused: bool,
    /// Seconds since recording started.
    pub elapsed_secs: u64,
}

pub(crate) fn emit_live<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    event: &crate::recording::LiveEvent,
) {
    use tauri::Emitter;
    let _ = app.emit("recording", event);
}

/// Starts recording `id`: the mic as "Me" and system audio as "Them",
/// transcribed through the user's Notabo server or on this Mac.
#[tauri::command]
pub async fn start_recording<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    db: State<'_, Db>,
    secrets: State<'_, Secrets>,
    dev: State<'_, DevEnv>,
    recorder: State<'_, Recorder>,
    id: MeetingId,
) -> Result<()> {
    use crate::recording::{Save, Session, Source};
    use crate::settings::TranscriptionProvider;
    use notabo_stt::deepgram::{DeepgramConfig, DeepgramProvider};
    use notabo_stt::token::ServerTokenSource;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use tauri::Emitter;

    let mut slot = recorder.session.lock().await;
    if let Some(current) = slot.as_ref() {
        return Err(if current.meeting_id == id {
            "This note is already recording".into()
        } else {
            "Another note is recording. Stop it first.".into()
        });
    }
    if with(&db, |s| s.get_meeting(id))?.is_none() {
        return Err("This note no longer exists".into());
    }
    let settings = load_settings(&db);
    let url = effective_url(&settings, &dev);
    let (provider, server): (Arc<dyn notabo_stt::SttProvider>, _) =
        match settings.transcription.engine {
            TranscriptionProvider::Deepgram => {
                let url = url.ok_or("Connect your Notabo server in Settings first")?;
                let token = effective_token(&secrets, &dev)?
                    .ok_or("Sign in to your Notabo server in Settings first")?;
                let mut config = DeepgramConfig::with_token_source(Arc::new(
                    ServerTokenSource::deepgram(&url, token.clone()),
                ));
                config.model = settings.transcription.model.clone();
                config.language =
                    Some(settings.transcription.language.clone()).filter(|l| !l.is_empty());
                (Arc::new(DeepgramProvider::new(config)), Some((url, token)))
            }
            // Works without a server. If there is one, it's still asked how
            // to read who's talking in Meet.
            TranscriptionProvider::Local => (
                Arc::new(crate::local_stt::provider(&app)?),
                url.zip(effective_token(&secrets, &dev).ok().flatten()),
            ),
            TranscriptionProvider::Openrouter => {
                return Err("OpenRouter transcription isn't available yet".into());
            }
        };

    let mut mic = notabo_audio::mic::start().map_err(|e| format!("Microphone: {e}"))?;
    // The capture handle stays alive as the source's guard; its chunks are
    // moved out to be read.
    let chunks = std::mem::replace(&mut mic.chunks, tokio::sync::mpsc::channel(1).1);
    let mut sources = vec![Source {
        channel: notabo_core::Channel::Mic,
        chunks,
        guard: Box::new(mic),
    }];
    #[cfg(target_os = "macos")]
    match notabo_audio::system::start() {
        Ok(mut sys) => {
            let chunks = std::mem::replace(&mut sys.chunks, tokio::sync::mpsc::channel(1).1);
            sources.push(Source {
                channel: notabo_core::Channel::System,
                chunks,
                guard: Box::new(sys),
            });
        }
        Err(e) => emit_live(
            &app,
            &crate::recording::LiveEvent::Warning {
                message: Some(format!(
                    "Only your microphone is being transcribed: system audio isn't available ({e})."
                )),
            },
        ),
    }

    // Resuming a note continues its timeline after what's already saved.
    let offset_ms = with(&db, |s| s.transcript(id))?
        .iter()
        .map(|seg| seg.end_ms)
        .max()
        .map_or(0, |end| end + 1_000);
    // Saved only on this Mac, and only if Settings says so.
    let tap = if settings.transcription.keep_recordings {
        crate::recordings::tap(&app, id, offset_ms)
    } else {
        None
    };
    let talking = Arc::new(crate::talking::Talking::default());
    let save_app = app.clone();
    let sink_app = app.clone();
    let fail_app = app.clone();
    let session = Session::start(
        id,
        offset_ms,
        sources,
        provider,
        Arc::new(move |save| {
            let saved = save_app.state::<Db>().run(|s| match save {
                Save::Line(seg) => s.append_segment(seg),
                Save::Trim(seg, text) => s.trim_segment(seg, text),
                Save::Voice(voice, name) => s.link_speaker(id, voice, name),
            });
            match (saved, save) {
                (Err(e), _) => tracing_error(&e),
                // Lines already on screen get the name too.
                (Ok(()), Save::Voice(..)) => {
                    let _ = save_app.emit("speakers", id);
                }
                (Ok(()), Save::Line(_) | Save::Trim(..)) => {}
            }
        }),
        Arc::new(move |e| emit_live(&sink_app, &e)),
        // The provider gave up or the capture died: stop cleanly so the
        // pill, menu-bar icon and close behaviour don't claim it's live.
        Arc::new(move || {
            let app = fail_app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = stop_session(&app).await;
            });
        }),
        tap,
        Some(talking.clone()),
    )
    .await?;
    *slot = Some(session);
    #[cfg(target_os = "macos")]
    tauri::async_runtime::spawn(async move {
        let markers = match server {
            Some((url, token)) => crate::talking::markers(&url, &token).await,
            None => Default::default(),
        };
        crate::talking::watch(&talking, markers);
    });
    recorder.active.store(true, Ordering::Relaxed);
    crate::tray::set_recording(&app, true);
    if offset_ms == 0 {
        with(&db, |s| s.start_meeting(id, chrono::Utc::now()))?;
        let _ = app.emit("note-linked", id);
        crate::calendar::link_started(&app, id);
    }
    crate::overlay::sync(&app);
    Ok(())
}

/// Starts recording a note from a popup and opens it in the main window,
/// which stays out of the way if the overlay is there to show the recording.
pub async fn take_notes<R: tauri::Runtime>(app: &tauri::AppHandle<R>, id: MeetingId) -> Result<()> {
    use tauri::Emitter;
    start_recording(
        app.clone(),
        app.state(),
        app.state(),
        app.state(),
        app.state(),
        id,
    )
    .await?;
    if crate::overlay::turned_on(app) {
        crate::overlay::step_aside(app);
    } else {
        crate::tray::show_main(app);
    }
    let _ = app.emit("open-note", id);
    Ok(())
}

fn tracing_error(e: &str) {
    eprintln!("notabo: couldn't save a transcript segment: {e}");
}

#[tauri::command]
pub async fn pause_recording(recorder: State<'_, Recorder>, paused: bool) -> Result<()> {
    match recorder.session.lock().await.as_ref() {
        Some(s) => {
            s.set_paused(paused);
            Ok(())
        }
        None => Err("Nothing is recording".into()),
    }
}

/// Stops the recording and marks the meeting ended. Returns its id.
pub async fn stop_session<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<MeetingId> {
    let recorder = app.state::<Recorder>();
    let session = recorder.session.lock().await.take();
    let Some(session) = session else {
        return Err("Nothing is recording".into());
    };
    recorder
        .active
        .store(false, std::sync::atomic::Ordering::Relaxed);
    crate::tray::set_recording(app, false);
    crate::overlay::sync(app);
    let id = session.meeting_id;
    // Stopping drops the audio tap, which closes the take's files.
    session.stop().await;
    crate::recordings::finish(app, id);
    app.state::<Db>()
        .run(|s| s.end_meeting(id, chrono::Utc::now()))?;
    Ok(id)
}

#[tauri::command]
pub async fn stop_recording<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<()> {
    stop_and_enhance(&app).await
}

/// Stop as the user asked (app or menu bar), then write enhanced notes in
/// the background. Discard and failed sessions don't come through here.
pub async fn stop_and_enhance<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<()> {
    let id = stop_session(app).await?;
    // Never replace notes the user edited without asking: the note offers
    // "Regenerate anyway" instead. And a recording where nobody spoke and
    // nothing was typed isn't a failure, there's just nothing to write.
    let db = app.state::<Db>();
    let Some(record) = db.run(|s| s.get_meeting(id))? else {
        return Ok(());
    };
    let edited = record.enhanced_edited && record.enhanced_notes.is_some();
    let empty = record.raw_notes.trim().is_empty() && db.run(|s| s.transcript(id))?.is_empty();
    if edited || empty {
        return Ok(());
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = enhance(&app, id).await;
    });
    Ok(())
}

// ---------- enhanced notes ----------

/// Events sent to the UI (as the `enhance` Tauri event) while notes are written.
#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EnhanceEvent {
    Started {
        meeting_id: MeetingId,
    },
    Delta {
        meeting_id: MeetingId,
        text: String,
    },
    Done {
        meeting_id: MeetingId,
        blocks: Vec<notabo_core::NoteBlock>,
    },
    Error {
        meeting_id: MeetingId,
        message: String,
    },
}

/// Writes enhanced notes for `id` from its transcript and raw notes,
/// streaming `enhance` events, and saves them (replacing earlier ones).
pub async fn enhance<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    id: MeetingId,
) -> Result<Vec<notabo_core::NoteBlock>> {
    use tauri::Emitter;
    let emit = |e: EnhanceEvent| {
        let _ = app.emit("enhance", e);
    };
    let result = write_notes(app, id, &emit).await;
    match &result {
        Ok(blocks) => emit(EnhanceEvent::Done {
            meeting_id: id,
            blocks: blocks.clone(),
        }),
        Err(message) => emit(EnhanceEvent::Error {
            meeting_id: id,
            message: message.clone(),
        }),
    }
    result
}

async fn write_notes<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    id: MeetingId,
    emit: &impl Fn(EnhanceEvent),
) -> Result<Vec<notabo_core::NoteBlock>> {
    use notabo_llm::enhance::{Input, can_name, parse, prompt, split_title};
    let db = app.state::<Db>();
    let record = db
        .run(|s| s.get_meeting(id))?
        .ok_or("This note no longer exists")?;
    let transcript = db.run(|s| s.transcript(id))?;
    if transcript.is_empty() && record.raw_notes.trim().is_empty() {
        return Err("There's nothing to write notes from yet".into());
    }
    let settings = load_settings(&db);
    let dev = app.state::<DevEnv>();
    let url =
        effective_url(&settings, &dev).ok_or("Connect your Notabo server in Settings first")?;
    let token = effective_token(&app.state::<Secrets>(), &dev)?
        .ok_or("Sign in to your Notabo server in Settings first")?;
    let template = match record.meeting.template_id.as_deref() {
        Some(tid) => all_templates(&db)?.into_iter().find(|t| t.id == tid),
        None => None,
    };
    let calendar = db.run(|s| s.event(id))?.0.map(|e| e.brief());
    let unnamed = db.run(|s| s.is_unnamed(id))? && can_name(&record.raw_notes, &transcript);
    let (messages, index) = prompt(&Input {
        title: if unnamed { "" } else { &record.meeting.title },
        calendar: calendar.as_deref(),
        raw_notes: &record.raw_notes,
        transcript: &transcript,
        template: template.as_ref(),
    });
    emit(EnhanceEvent::Started { meeting_id: id });
    let client = notabo_llm::Client::new(&url, token);
    let mut rx = client
        .stream_chat(&settings.ai.notes_model, &messages)
        .await
        .map_err(|e| e.to_string())?;
    let mut text = String::new();
    // The title's line is held back: it isn't part of the notes.
    let mut titled = !unnamed;
    let mut title = None;
    while let Some(delta) = rx.recv().await {
        let mut delta = delta.map_err(|e| e.to_string())?;
        text.push_str(&delta);
        if !titled {
            if !text.trim_start().contains('\n') {
                continue;
            }
            titled = true;
            let (found, notes) = split_title(&text);
            (title, text) = (found, notes.to_string());
            delta = text.clone();
        }
        emit(EnhanceEvent::Delta {
            meeting_id: id,
            text: delta,
        });
    }
    if !titled {
        // A single line, with or without a title.
        let (found, notes) = split_title(&text);
        (title, text) = (found, notes.to_string());
    }
    let blocks = parse(&text, &index);
    if blocks.is_empty() {
        return Err("The AI model returned no notes; try again".into());
    }
    db.run(|s| s.set_enhanced_notes(id, &blocks, false))?;
    if let Some(title) = title {
        name_by_ai(app, id, &title)?;
    }
    Ok(blocks)
}

/// Gives a note its AI title, unless it got a name in the meantime.
fn name_by_ai<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    id: MeetingId,
    title: &str,
) -> Result<bool> {
    use tauri::Emitter;
    let named = app
        .state::<Db>()
        .run(|s| s.name_meeting(id, title, notabo_store::TitleFrom::Ai))?;
    if named {
        let _ = app.emit("note-linked", id);
    }
    Ok(named)
}

/// Notes that still have the name they were made with, and say enough to get
/// a better one.
fn nameable<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<Vec<MeetingId>> {
    let recording = app
        .state::<Recorder>()
        .try_snapshot()
        .flatten()
        .map(|r| r.meeting_id);
    app.state::<Db>().run(|s| {
        let mut ids = Vec::new();
        for id in s.unnamed()? {
            let Some(r) = s.get_meeting(id)? else {
                continue;
            };
            if Some(id) != recording
                && notabo_llm::enhance::can_name(&r.raw_notes, &s.transcript(id)?)
            {
                ids.push(id);
            }
        }
        Ok(ids)
    })
}

/// How many notes [`name_old_notes`] would name.
#[tauri::command]
pub fn count_unnamed<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<usize> {
    Ok(nameable(&app)?.len())
}

/// Names old notes by AI. Only when the user asks: it sends each note's text
/// to the AI model. Returns how many got a name.
#[tauri::command]
pub async fn name_old_notes<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<usize> {
    use notabo_llm::enhance::{split_title, title_prompt};
    let ids = nameable(&app)?;
    let mut named = 0;
    for id in ids {
        let db = app.state::<Db>();
        let Some(r) = db.run(|s| s.get_meeting(id))? else {
            continue;
        };
        let transcript = db.run(|s| s.transcript(id))?;
        let messages = title_prompt(&r.raw_notes, r.enhanced_notes.as_deref(), &transcript);
        let mut rx = ai_client(&app)?
            .stream_chat(&load_settings(&db).ai.notes_model, &messages)
            .await
            .map_err(|e| e.to_string())?;
        let mut text = String::new();
        while let Some(delta) = rx.recv().await {
            text.push_str(&delta.map_err(|e| e.to_string())?);
        }
        if let (Some(title), _) = split_title(&text) {
            named += usize::from(name_by_ai(&app, id, &title)?);
        }
    }
    Ok(named)
}

/// (Re)writes enhanced notes now, e.g. "Generate notes" or "Regenerate".
#[tauri::command]
pub async fn enhance_notes<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: MeetingId,
) -> Result<Vec<notabo_core::NoteBlock>> {
    enhance(&app, id).await
}

/// Saves the user's edits to the enhanced notes.
#[tauri::command]
pub fn save_enhanced_notes(
    db: State<'_, Db>,
    id: MeetingId,
    blocks: Vec<notabo_core::NoteBlock>,
) -> Result<()> {
    with(&db, |s| s.set_enhanced_notes(id, &blocks, true))
}

/// "Started by mistake? Discard": stops and moves the note to the trash.
#[tauri::command]
pub async fn discard_recording<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<()> {
    let id = stop_session(&app).await?;
    app.state::<Db>().run(|s| s.trash(id))
}

#[tauri::command]
pub async fn recording_status(recorder: State<'_, Recorder>) -> Result<Option<RecordingStatus>> {
    Ok(recorder
        .session
        .lock()
        .await
        .as_ref()
        .map(|s| RecordingStatus {
            meeting_id: s.meeting_id,
            paused: s.is_paused(),
            elapsed_secs: s.started.elapsed().as_secs(),
        }))
}

// ---------- templates ----------

/// Built-in templates first (General leading), then custom ones by name.
fn all_templates(db: &Db) -> Result<Vec<notabo_core::Template>> {
    let mut all = notabo_core::templates::built_in();
    all.extend(db.run(|s| s.templates())?);
    Ok(all)
}

#[tauri::command]
pub fn list_templates(db: State<'_, Db>) -> Result<Vec<notabo_core::Template>> {
    all_templates(&db)
}

/// Creates (empty `id`) or updates a custom template. Built-ins can't be changed.
#[tauri::command]
pub fn save_template(
    db: State<'_, Db>,
    template: notabo_core::Template,
) -> Result<notabo_core::Template> {
    let name = template.name.trim();
    let instructions = template.instructions.trim();
    if name.is_empty() || instructions.is_empty() {
        return Err("A template needs a name and instructions".into());
    }
    if notabo_core::templates::is_built_in(&template.id) {
        return Err("Built-in templates can't be changed; duplicate one instead".into());
    }
    let t = notabo_core::Template {
        id: if template.id.is_empty() {
            MeetingId::now_v7().to_string()
        } else {
            template.id
        },
        name: name.into(),
        instructions: instructions.into(),
        built_in: false,
    };
    with(&db, |s| s.upsert_template(&t))?;
    Ok(t)
}

#[tauri::command]
pub fn delete_template(db: State<'_, Db>, id: String) -> Result<()> {
    if notabo_core::templates::is_built_in(&id) {
        return Err("Built-in templates can't be deleted".into());
    }
    with(&db, |s| s.delete_template(&id))
}

/// Sets the template a note's enhanced notes are written with.
#[tauri::command]
pub fn set_note_template(
    db: State<'_, Db>,
    id: MeetingId,
    template_id: Option<String>,
) -> Result<()> {
    if let Some(tid) = template_id.as_deref()
        && !all_templates(&db)?.iter().any(|t| t.id == tid)
    {
        return Err("That template no longer exists".into());
    }
    with(&db, |s| s.set_meeting_template(id, template_id.as_deref()))
}

// ---------- chat with a meeting ----------

/// Events sent to the UI (as the `chat` Tauri event) while an answer streams.
#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEvent {
    /// `spans[i]` is the time span `[T{i+1}]` refers to while this answer streams.
    Started {
        meeting_id: MeetingId,
        spans: Vec<(u64, u64)>,
    },
    Delta {
        meeting_id: MeetingId,
        text: String,
    },
    Done {
        meeting_id: MeetingId,
        message: notabo_store::ChatMessage,
    },
    Error {
        meeting_id: MeetingId,
        message: String,
    },
}

/// The meeting's chat so far; each answer carries its own pinned citations.
#[tauri::command]
pub fn get_chat(db: State<'_, Db>, id: MeetingId) -> Result<Vec<notabo_store::ChatMessage>> {
    with(&db, |s| s.chat(id))
}

/// What to ask the model, and what the chat shows for it. In a recipe run the
/// model gets the recipe's prompt (plus anything typed after the command) and
/// the chat shows "/command …".
pub fn expand_recipe(
    db: &Db,
    question: String,
    command: Option<&str>,
    scope: notabo_core::RecipeScope,
) -> Result<(String, Option<String>)> {
    let Some(cmd) = command.map(str::trim).filter(|c| !c.is_empty()) else {
        return match question.is_empty() {
            true => Err("Ask a question first".into()),
            false => Ok((question, None)),
        };
    };
    let cmd = notabo_core::recipes::normalize_command(cmd).unwrap_or_default();
    let r = all_recipes(db)?
        .into_iter()
        .find(|r| r.slash_command == cmd)
        .ok_or_else(|| format!("There's no /{cmd} recipe"))?;
    if r.scope != scope {
        return Err(match r.scope {
            notabo_core::RecipeScope::MultiMeeting => {
                format!("/{cmd} looks across meetings; run it from Home")
            }
            notabo_core::RecipeScope::SingleMeeting => {
                format!("/{cmd} is about one meeting; run it in a note")
            }
        });
    }
    Ok(if question.is_empty() {
        (r.prompt, Some(format!("/{cmd}")))
    } else {
        (
            format!("{}\n\nAlso: {question}", r.prompt),
            Some(format!("/{cmd} {question}")),
        )
    })
}

/// The AI models, through the user's server.
pub fn ai_client<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<notabo_llm::Client> {
    let dev = app.state::<DevEnv>();
    let settings = load_settings(&app.state::<Db>());
    let url =
        effective_url(&settings, &dev).ok_or("Connect your Notabo server in Settings first")?;
    let token = effective_token(&app.state::<Secrets>(), &dev)?
        .ok_or("Sign in to your Notabo server in Settings first")?;
    Ok(notabo_llm::Client::new(&url, token))
}

/// Answers a question about the meeting (live or finished), streaming
/// `chat` events, and saves both turns.
#[tauri::command]
pub async fn ask_meeting<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: MeetingId,
    question: String,
    recipe_command: Option<String>,
) -> Result<notabo_store::ChatMessage> {
    use tauri::Emitter;
    let question = question.trim().to_string();
    let (question, label) = expand_recipe(
        &app.state::<Db>(),
        question,
        recipe_command.as_deref(),
        notabo_core::RecipeScope::SingleMeeting,
    )?;
    let emit = |e: ChatEvent| {
        let _ = app.emit("chat", e);
    };
    let result = answer(&app, id, &question, label.as_deref(), &emit).await;
    match &result {
        Ok(message) => emit(ChatEvent::Done {
            meeting_id: id,
            message: message.clone(),
        }),
        Err(message) => emit(ChatEvent::Error {
            meeting_id: id,
            message: message.clone(),
        }),
    }
    result
}

async fn answer<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    id: MeetingId,
    question: &str,
    label: Option<&str>,
    emit: &impl Fn(ChatEvent),
) -> Result<notabo_store::ChatMessage> {
    use notabo_llm::chat::{Input, prompt};
    let db = app.state::<Db>();
    let record = db
        .run(|s| s.get_meeting(id))?
        .ok_or("This note no longer exists")?;
    let transcript = db.run(|s| s.transcript(id))?;
    let history: Vec<(String, String)> = db
        .run(|s| s.chat(id))?
        .into_iter()
        .map(|m| (m.role, m.content))
        .collect();
    let client = ai_client(app)?;
    let live = app
        .state::<Recorder>()
        .session
        .lock()
        .await
        .as_ref()
        .is_some_and(|s| s.meeting_id == id);
    let calendar = db.run(|s| s.event(id))?.0.map(|e| e.brief());
    let (messages, spans) = prompt(&Input {
        title: &record.meeting.title,
        calendar: calendar.as_deref(),
        raw_notes: &record.raw_notes,
        enhanced: record.enhanced_notes.as_deref(),
        transcript: &transcript,
        history: &history,
        question,
        live,
    });
    emit(ChatEvent::Started {
        meeting_id: id,
        spans: spans.clone(),
    });
    let mut rx = client
        .stream_chat(&load_settings(&db).ai.chat_model, &messages)
        .await
        .map_err(|e| e.to_string())?;
    let mut text = String::new();
    while let Some(delta) = rx.recv().await {
        let delta = delta.map_err(|e| e.to_string())?;
        text.push_str(&delta);
        emit(ChatEvent::Delta {
            meeting_id: id,
            text: delta,
        });
    }
    if text.trim().is_empty() {
        return Err("The AI model returned an empty answer; try again".into());
    }
    let answer = text.trim();
    let cites = notabo_llm::chat::cited(answer, &spans);
    db.run(|s| s.append_chat_exchange(id, question, label, answer, &cites))
}

// ---------- recipes ----------

/// Built-in recipes first (in menu order), then custom ones by command.
fn all_recipes(db: &Db) -> Result<Vec<notabo_core::Recipe>> {
    let mut all = notabo_core::recipes::built_in();
    all.extend(db.run(|s| s.recipes())?);
    Ok(all)
}

#[tauri::command]
pub fn list_recipes(db: State<'_, Db>) -> Result<Vec<notabo_core::Recipe>> {
    all_recipes(&db)
}

/// Creates (empty `id`) or updates a custom recipe. Built-ins can't be changed.
#[tauri::command]
pub fn save_recipe(db: State<'_, Db>, recipe: notabo_core::Recipe) -> Result<notabo_core::Recipe> {
    use notabo_core::recipes::{is_built_in_command, is_built_in_id, normalize_command};
    if is_built_in_id(&recipe.id) {
        return Err("Built-in recipes can't be changed; duplicate one instead".into());
    }
    let name = recipe.name.trim();
    let prompt = recipe.prompt.trim();
    if name.is_empty() || prompt.is_empty() {
        return Err("A recipe needs a name and a prompt".into());
    }
    let cmd = normalize_command(&recipe.slash_command)
        .ok_or("The command can use only letters, numbers and dashes, like /follow-up")?;
    if is_built_in_command(&cmd) {
        return Err(format!("/{cmd} is a built-in recipe; pick another command"));
    }
    if db
        .run(|s| s.recipes())?
        .iter()
        .any(|r| r.slash_command == cmd && r.id != recipe.id)
    {
        return Err(format!("You already have a /{cmd} recipe"));
    }
    let r = notabo_core::Recipe {
        id: if recipe.id.is_empty() {
            MeetingId::now_v7().to_string()
        } else {
            recipe.id
        },
        slash_command: cmd,
        name: name.into(),
        prompt: prompt.into(),
        scope: recipe.scope,
        built_in: false,
    };
    with(&db, |s| s.upsert_recipe(&r))?;
    Ok(r)
}

#[tauri::command]
pub fn delete_recipe(db: State<'_, Db>, id: String) -> Result<()> {
    if notabo_core::recipes::is_built_in_id(&id) {
        return Err("Built-in recipes can't be deleted".into());
    }
    with(&db, |s| s.delete_recipe(&id))
}
