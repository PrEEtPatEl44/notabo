//! App settings. Non-secret values are stored as one JSON document in the
//! local database; the device token is in the Keychain (see `secrets`).
//! Unknown or missing fields fall back to defaults, so older and newer
//! builds can read each other's settings.

use notabo_core::{DEFAULT_CHAT_MODEL, DEFAULT_TRANSCRIPTION_MODEL};
use notabo_store::Store;
use serde::{Deserialize, Serialize};

const KEY: &str = "app";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptionProvider {
    /// Through the user's Notabo server, which holds the key.
    Deepgram,
    Openrouter,
    /// Parakeet Ultra on this Mac.
    #[default]
    Local,
}

/// Light or dark, or whatever the Mac uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// For every window, including native controls. `None` follows the Mac.
    pub fn theme(self) -> Option<tauri::Theme> {
        match self {
            Self::System => None,
            Self::Light => Some(tauri::Theme::Light),
            Self::Dark => Some(tauri::Theme::Dark),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transcription {
    /// What transcribes. (Named `provider` while Deepgram was the default;
    /// that old value, saved as `deepgram` for everyone, is deliberately
    /// ignored.)
    pub engine: TranscriptionProvider,
    /// Deepgram's model. The one on this Mac is fixed.
    pub model: String,
    /// BCP-47 language, or "multi" for automatic. Only for Deepgram.
    pub language: String,
    /// Save the meeting audio on this Mac (`recordings/` next to the
    /// database), to play back and reuse. Off by default: audio is only
    /// streamed to transcription, never written to disk.
    pub keep_recordings: bool,
    /// Show the overlay while recording, when Notabo isn't in front.
    pub show_overlay: bool,
}

impl Default for Transcription {
    fn default() -> Self {
        Self {
            engine: TranscriptionProvider::default(),
            model: DEFAULT_TRANSCRIPTION_MODEL.into(),
            language: "multi".into(),
            keep_recordings: false,
            show_overlay: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// OpenRouter model id that writes enhanced notes.
    pub notes_model: String,
    /// OpenRouter model id for chat.
    pub chat_model: String,
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            notes_model: DEFAULT_CHAT_MODEL.into(),
            chat_model: DEFAULT_CHAT_MODEL.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Consent {
    /// Post the message in the meeting chat (to everyone) when a note starts
    /// recording a call. Off unless turned on: it's seen by everyone in the
    /// call. (Named `enabled` before it did anything; that old value, saved
    /// as `true` for everyone, is deliberately ignored.)
    pub post_in_chat: bool,
    pub message: String,
}

const MESSAGE: &str = "I'm using Notabo to transcribe this meeting and take notes.";
/// The default from when the app was called Porridge. Settings saved then
/// still hold it.
const OLD_MESSAGE: &str = "I'm using Porridge to transcribe this meeting and take notes.";

impl Default for Consent {
    fn default() -> Self {
        Self {
            post_in_chat: false,
            message: MESSAGE.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Detection {
    /// Notice Zoom and Google Meet calls and offer to start a note.
    pub detect_meetings: bool,
    /// Offer to take notes when Zoom starts using the mic.
    pub zoom: bool,
    /// Offer when a browser with a Google Meet call open uses the mic.
    pub meet: bool,
    /// Stop transcribing when the call ends.
    pub auto_stop: bool,
    /// Remind a minute before meetings in the calendar.
    pub remind: bool,
}

impl Default for Detection {
    fn default() -> Self {
        Self {
            detect_meetings: true,
            zoom: true,
            meet: true,
            auto_stop: true,
            remind: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    /// Base URL of the user's notabo-server, e.g. https://….lambda-url….on.aws
    pub server_url: Option<String>,
    pub appearance: Appearance,
    pub transcription: Transcription,
    pub ai: Ai,
    pub consent: Consent,
    pub detection: Detection,
}

impl Settings {
    pub fn load(store: &Store) -> Result<Self, String> {
        match store.setting(KEY).map_err(|e| e.to_string())? {
            // Unreadable settings (e.g. hand-edited) fall back to defaults
            // rather than blocking the app.
            Some(json) => {
                let mut s: Self = serde_json::from_str(&json).unwrap_or_default();
                if s.consent.message == OLD_MESSAGE {
                    s.consent.message = MESSAGE.into();
                }
                Ok(s)
            }
            None => Ok(Self::default()),
        }
    }

    pub fn save(&self, store: &Store) -> Result<(), String> {
        let mut clean = self.clone();
        clean.server_url = clean
            .server_url
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty());
        if let Some(url) = &clean.server_url
            && !(url.starts_with("https://") || is_local(url))
        {
            return Err(
                "The server URL must start with https:// (http:// only for localhost)".into(),
            );
        }
        let json = serde_json::to_string(&clean).map_err(|e| e.to_string())?;
        store.set_setting(KEY, &json).map_err(|e| e.to_string())
    }
}

fn is_local(url: &str) -> bool {
    ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|p| url.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_round_trip() {
        let store = Store::open_in_memory().unwrap();
        let s = Settings::load(&store).unwrap();
        assert_eq!(s.ai.chat_model, "openai/gpt-6-sol");
        assert_eq!(s.transcription.engine, TranscriptionProvider::Local);
        assert_eq!(s.transcription.model, "nova-3");
        assert_eq!(s.transcription.language, "multi");
        assert_eq!(s.server_url, None);
        assert_eq!(s.appearance.theme(), None, "follows the Mac");
        assert!(
            !s.transcription.keep_recordings,
            "audio is deleted by default"
        );

        let mut s2 = s.clone();
        s2.server_url = Some("  https://notabo.example.com/ ".into());
        s2.ai.chat_model = "openai/gpt-6.2-sol".into();
        s2.appearance = Appearance::Light;
        s2.save(&store).unwrap();
        let back = Settings::load(&store).unwrap();
        assert_eq!(back.appearance.theme(), Some(tauri::Theme::Light));
        assert_eq!(
            back.server_url.as_deref(),
            Some("https://notabo.example.com")
        );
        assert_eq!(back.ai.chat_model, "openai/gpt-6.2-sol");
    }

    #[test]
    fn the_old_apps_default_message_gets_the_new_name_but_my_own_text_stays() {
        let store = Store::open_in_memory().unwrap();
        for (saved, shown) in [
            (OLD_MESSAGE, MESSAGE),
            ("Porridge is on, ok?", "Porridge is on, ok?"),
        ] {
            let json = serde_json::json!({"consent": {"post_in_chat": true, "message": saved}});
            store.set_setting(KEY, &json.to_string()).unwrap();
            let s = Settings::load(&store).unwrap();
            assert_eq!(s.consent.message, shown);
            assert!(s.consent.post_in_chat);
        }
    }

    #[test]
    fn the_old_default_provider_becomes_this_mac_but_choosing_deepgram_sticks() {
        let store = Store::open_in_memory().unwrap();
        let old = r#"{"server_url":"https://p.example.com","transcription":{"provider":"deepgram","model":"nova-3","language":"en","keep_recordings":true,"show_overlay":false}}"#;
        store.set_setting(KEY, old).unwrap();
        let mut s = Settings::load(&store).unwrap();
        assert_eq!(s.transcription.engine, TranscriptionProvider::Local);
        assert_eq!(s.server_url.as_deref(), Some("https://p.example.com"));
        assert_eq!(s.transcription.language, "en");
        assert!(s.transcription.keep_recordings && !s.transcription.show_overlay);

        s.transcription.engine = TranscriptionProvider::Deepgram;
        s.save(&store).unwrap();
        let back = Settings::load(&store).unwrap();
        assert_eq!(back.transcription.engine, TranscriptionProvider::Deepgram);
    }

    #[test]
    fn settings_saved_before_per_app_detection_still_load() {
        let store = Store::open_in_memory().unwrap();
        let old = r#"{"server_url":"https://p.example.com","detection":{"detect_meetings":false,"auto_stop":true}}"#;
        store.set_setting(KEY, old).unwrap();
        let s = Settings::load(&store).unwrap();
        assert_eq!(s.server_url.as_deref(), Some("https://p.example.com"));
        assert!(!s.detection.detect_meetings, "kept what was saved");
        assert!(
            s.detection.zoom && s.detection.meet,
            "new toggles default on"
        );
    }

    #[test]
    fn rejects_plain_http_except_localhost() {
        let store = Store::open_in_memory().unwrap();
        let mut s = Settings {
            server_url: Some("http://notabo.example.com".into()),
            ..Default::default()
        };
        assert!(s.save(&store).is_err());
        s.server_url = Some("http://127.0.0.1:8080".into());
        s.save(&store).unwrap();
    }

    #[test]
    fn missing_and_unknown_fields_fall_back_to_defaults() {
        let store = Store::open_in_memory().unwrap();
        store
            .set_setting(KEY, r#"{"ai":{"chat_model":"x"},"future_field":1}"#)
            .unwrap();
        let s = Settings::load(&store).unwrap();
        assert_eq!(s.ai.chat_model, "x");
        assert_eq!(s.ai.notes_model, "openai/gpt-6-sol");
        assert!(!s.consent.post_in_chat, "off unless turned on");
        // Settings saved before keep_recordings existed keep the safe default.
        assert!(!s.transcription.keep_recordings);
    }

    #[test]
    fn the_old_always_on_consent_value_does_not_turn_posting_on() {
        let store = Store::open_in_memory().unwrap();
        store
            .set_setting(KEY, r#"{"consent":{"enabled":true,"message":"Hi all"}}"#)
            .unwrap();
        let s = Settings::load(&store).unwrap();
        assert!(!s.consent.post_in_chat);
        assert_eq!(s.consent.message, "Hi all");
    }
}
