//! Commands the UI calls through `invoke`. They are thin wrappers over
//! `porridge_store::Store`, settings and the Keychain; errors reach the UI as
//! their message.

use std::sync::Mutex;

use porridge_core::{Meeting, MeetingId, TranscriptSegment};
use porridge_store::{MeetingRecord, MeetingSummary, SearchHit, Store};
use serde::Serialize;
use tauri::State;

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
}

/// Values from `.env` in dev builds only (`PORRIDGE_SERVER_URL`,
/// `PORRIDGE_DEVICE_TOKEN`). Settings and the Keychain take precedence.
#[derive(Default)]
pub struct DevEnv {
    pub server_url: Option<String>,
    pub device_token: Option<String>,
}

type Result<T> = std::result::Result<T, String>;

fn with<T>(db: &State<'_, Db>, f: impl FnOnce(&Store) -> porridge_store::Result<T>) -> Result<T> {
    let store = match &db.store {
        Ok(store) => store,
        Err(e) => return Err(format!("The local database couldn't be opened: {e}")),
    };
    let store = store
        .lock()
        .map_err(|_| "the database is unavailable".to_string())?;
    f(&store).map_err(|e| e.to_string())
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

/// Permanently deletes everything in the trash. The UI asks first.
#[tauri::command]
pub fn empty_trash(db: State<'_, Db>) -> Result<usize> {
    with(&db, |s| s.empty_trash())
}

// ---------- app status and settings ----------

#[derive(Serialize)]
pub struct AppStatus {
    /// Set when the local database couldn't be opened.
    pub db_error: Option<String>,
    /// A server URL and device token are available (settings, Keychain or dev `.env`).
    pub server_connected: bool,
}

#[tauri::command]
pub fn app_status(
    db: State<'_, Db>,
    secrets: State<'_, Secrets>,
    dev: State<'_, DevEnv>,
) -> AppStatus {
    let settings = load_settings(&db);
    let connected = effective_url(&settings, &dev).is_some()
        && effective_token(&secrets, &dev).ok().flatten().is_some();
    AppStatus {
        db_error: db.error().map(str::to_string),
        server_connected: connected,
    }
}

#[derive(Serialize)]
pub struct SettingsView {
    pub settings: Settings,
    /// A device token is saved in the Keychain. The token itself never leaves Rust.
    pub device_token_saved: bool,
    /// Dev builds: values come from `.env` when Settings don't set them.
    pub dev_server_url: Option<String>,
    pub dev_device_token: bool,
}

fn load_settings(db: &State<'_, Db>) -> Settings {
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

fn effective_token(secrets: &Secrets, dev: &DevEnv) -> Result<Option<String>> {
    Ok(secrets.get()?.or_else(|| dev.device_token.clone()))
}

#[tauri::command]
pub fn get_settings(
    db: State<'_, Db>,
    secrets: State<'_, Secrets>,
    dev: State<'_, DevEnv>,
) -> Result<SettingsView> {
    Ok(SettingsView {
        settings: load_settings(&db),
        device_token_saved: secrets.get()?.is_some(),
        dev_server_url: dev.server_url.clone(),
        dev_device_token: dev.device_token.is_some(),
    })
}

#[tauri::command]
pub fn save_settings(db: State<'_, Db>, settings: Settings) -> Result<()> {
    let store = match &db.store {
        Ok(store) => store
            .lock()
            .map_err(|_| "the database is unavailable".to_string())?,
        Err(e) => return Err(format!("Settings can't be saved: {e}")),
    };
    settings.save(&store)
}

/// Saves the device token in the Keychain.
#[tauri::command]
pub fn set_device_token(secrets: State<'_, Secrets>, token: String) -> Result<()> {
    let token = token.trim();
    if token.is_empty() {
        return Err("The device token is empty".into());
    }
    secrets.set(token)
}

#[tauri::command]
pub fn clear_device_token(secrets: State<'_, Secrets>) -> Result<()> {
    secrets.delete()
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
    Ok(connection::test(url.as_deref(), token.as_deref()).await)
}
