//! Where the on-device model and its helper are.
//!
//! Test build: the helper is run from where `swift build` puts it, and the
//! model has to be in the app's data folder already.

use notabo_stt::parakeet::{ParakeetConfig, ParakeetProvider};
use tauri::Manager;

use crate::commands::Result;

const HELPER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../native/parakeet/.build/release/notabo-parakeet"
);

pub fn provider<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<ParakeetProvider> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    ParakeetProvider::new(ParakeetConfig {
        helper: HELPER.into(),
        model: data.join("models/parakeet-ultra"),
    })
    // Never falls back to Deepgram by itself: that would send the audio away.
    .map_err(|e| format!("{e}. To record now, choose Deepgram in Settings → Transcription."))
}
