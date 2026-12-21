//! Where a note's saved audio lives, and its commands. The files themselves
//! are written and finished by `porridge_audio::archive`; this module picks
//! the folder (`<app data>/recordings/<note id>/`), hooks the writer into a
//! recording, and deletes the folder when a note is deleted for good.
//!
//! The audio never leaves the Mac: nothing here talks to a server.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use porridge_audio::archive::{self, Side, TakeWriter};
use porridge_core::{Channel, MeetingId};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::commands::Result;
use crate::recording::Tap;

/// The `recordings` folder, if the app data folder is available.
pub struct Recordings(pub Option<PathBuf>);

impl Recordings {
    pub fn note_dir(&self, id: MeetingId) -> Option<PathBuf> {
        Some(self.0.as_ref()?.join(id.to_string()))
    }
}

/// One take of a note's audio, as the `list_recordings` command returns it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RecordingFile {
    /// Absolute path; the UI plays it through the asset protocol.
    pub path: String,
    /// Where it starts on the note's transcript timeline.
    pub offset_ms: u64,
}

/// Sent as the `recordings` event once a take is saved, with the note's id.
pub const SAVED_EVENT: &str = "recordings";

#[tauri::command]
pub fn list_recordings(rec: State<'_, Recordings>, id: MeetingId) -> Vec<RecordingFile> {
    rec.note_dir(id)
        .map(|dir| archive::takes(&dir))
        .unwrap_or_default()
        .into_iter()
        .map(|t| RecordingFile {
            path: t.path.to_string_lossy().into_owned(),
            offset_ms: t.offset_ms,
        })
        .collect()
}

/// Shows the note's audio in Finder (the first take selected).
#[tauri::command]
pub fn reveal_recording(rec: State<'_, Recordings>, id: MeetingId) -> Result<()> {
    let dir = rec.note_dir(id).ok_or("No recordings folder")?;
    let target = archive::takes(&dir)
        .into_iter()
        .next()
        .map(|t| t.path)
        .ok_or("This note has no saved audio")?;
    reveal(&target)
}

#[cfg(target_os = "macos")]
fn reveal(path: &Path) -> Result<()> {
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .status()
        .map_err(|e| e.to_string())
        .map(|_| ())
}

#[cfg(not(target_os = "macos"))]
fn reveal(_: &Path) -> Result<()> {
    Err("Only supported on macOS".into())
}

/// A tap that saves a take of note `id` starting at `offset_ms`. A write
/// error is reported once as a warning; transcription carries on.
pub fn tap<R: Runtime>(app: &AppHandle<R>, id: MeetingId, offset_ms: u64) -> Option<Tap> {
    let dir = app.state::<Recordings>().note_dir(id)?;
    // Never reuse a take's name, even one still being finished.
    let offset_ms = archive::free_offset(&dir, offset_ms);
    let writer = Mutex::new(TakeWriter::new(dir, offset_ms));
    let app = app.clone();
    Some(std::sync::Arc::new(move |channel, samples| {
        let side = match channel {
            Channel::Mic => Side::Me,
            Channel::System => Side::Them,
        };
        let Ok(mut w) = writer.lock() else { return };
        if let Err(e) = w.write(side, samples) {
            crate::commands::emit_live(
                &app,
                &crate::recording::LiveEvent::Warning {
                    message: Some(format!(
                        "Couldn't save this meeting's audio ({e}). Transcription continues."
                    )),
                },
            );
        }
    }))
}

/// Merges and compresses note `id`'s stopped takes off the async runtime,
/// then tells the note its audio is ready. Call it right after the session
/// stops: which takes to finish is decided now, so a take started by a quick
/// Resume isn't touched.
pub fn finish<R: Runtime>(app: &AppHandle<R>, id: MeetingId) {
    let Some(dir) = app.state::<Recordings>().note_dir(id) else {
        return;
    };
    let takes: Vec<(PathBuf, u64)> = archive::unfinished_takes(&dir)
        .into_iter()
        .map(|o| (dir.clone(), o))
        .collect();
    if takes.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if finish_all(&takes) {
            let _ = app.emit(SAVED_EVENT, id);
        }
    });
}

/// Takes left unfinished when the app quit or crashed mid-recording. Listed
/// at launch, before anything can record, so a live take is never included.
pub fn left_over(root: &Path) -> Vec<(PathBuf, u64)> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|note| {
            let dir = note.path();
            archive::unfinished_takes(&dir)
                .into_iter()
                .map(move |o| (dir.clone(), o))
        })
        .collect()
}

/// Finishes the given takes; true if any audio was saved.
pub fn finish_all(takes: &[(PathBuf, u64)]) -> bool {
    let mut saved = false;
    for (dir, offset) in takes {
        match archive::finish_take(dir, *offset) {
            Ok(Some(_)) => saved = true,
            Ok(None) => {}
            Err(e) => eprintln!("porridge: couldn't finish a recording: {e}"),
        }
    }
    saved
}

/// Deletes a note's audio for good (emptying the trash, or a note that
/// never got going).
pub fn delete(rec: &Recordings, id: MeetingId) {
    if let Some(dir) = rec.note_dir(id)
        && dir.exists()
        && let Err(e) = std::fs::remove_dir_all(&dir)
    {
        eprintln!("porridge: couldn't delete a note's audio: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_removes_only_that_notes_folder() {
        let root = tempfile::tempdir().unwrap();
        let rec = Recordings(Some(root.path().to_path_buf()));
        let (a, b) = (MeetingId::now_v7(), MeetingId::now_v7());
        for id in [a, b] {
            let d = rec.note_dir(id).unwrap();
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("take-0.m4a"), b"").unwrap();
        }
        delete(&rec, a);
        assert!(!rec.note_dir(a).unwrap().exists());
        assert!(rec.note_dir(b).unwrap().exists());
        delete(&rec, a); // already gone: fine
        delete(&Recordings(None), b);
    }

    #[test]
    fn recovery_finishes_takes_cut_off_mid_recording() {
        let root = tempfile::tempdir().unwrap();
        let rec = Recordings(Some(root.path().to_path_buf()));
        let id = MeetingId::now_v7();
        let mut w = TakeWriter::new(rec.note_dir(id).unwrap(), 2_000);
        w.write(Side::Me, &[5; 1_600]).unwrap();
        w.close().unwrap();
        let found = left_over(root.path());
        assert_eq!(found.len(), 1);
        assert!(finish_all(&found));
        let dir = rec.note_dir(id).unwrap();
        assert!(archive::unfinished_takes(&dir).is_empty());
        assert_eq!(archive::takes(&dir).len(), 1);
    }
}
