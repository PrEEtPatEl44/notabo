//! Commands the UI calls through `invoke`. They are thin wrappers over
//! `porridge_store::Store`; errors reach the UI as their message.

use std::sync::Mutex;

use porridge_core::{Meeting, MeetingId, TranscriptSegment};
use porridge_store::{MeetingRecord, MeetingSummary, SearchHit, Store};
use tauri::State;

pub type Db = Mutex<Store>;
type Result<T> = std::result::Result<T, String>;

fn with<T>(db: &State<'_, Db>, f: impl FnOnce(&Store) -> porridge_store::Result<T>) -> Result<T> {
    let store = db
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
