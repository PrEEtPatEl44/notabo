//! Domain types shared by every Notabo crate.
//!
//! The objects a meeting notetaker works with: a meeting,
//! its transcript (split into the user's mic and everyone else's system audio),
//! the user's raw notes, AI-enhanced notes, templates, recipes and people.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod echo;
pub mod event;
pub mod recipes;
pub mod templates;

/// Default model for chat with meetings (OpenRouter model id). Users can pick
/// another in the model picker.
pub const DEFAULT_CHAT_MODEL: &str = "openai/gpt-6-sol";

/// Default live transcription model (Deepgram).
pub const DEFAULT_TRANSCRIPTION_MODEL: &str = "nova-3";

pub type MeetingId = Uuid;
pub type PersonId = Uuid;

/// Which audio stream a transcript segment came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    /// The user's microphone ("Me").
    Mic,
    /// System audio: everyone else on the call ("Them").
    System,
}

/// Where the meeting happened, as far as detection could tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingPlatform {
    Zoom,
    GoogleMeet,
    Teams,
    Slack,
    Phone,
    InPerson,
    Other,
}

/// How the meeting was classified after (or during) the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingKind {
    Internal,
    External,
    /// An external meeting that looks like a sales or customer call.
    CustomerCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meeting {
    pub id: MeetingId,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub platform: Option<MeetingPlatform>,
    pub kind: Option<MeetingKind>,
    pub calendar_event_id: Option<String>,
    pub template_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub meeting_id: MeetingId,
    pub channel: Channel,
    /// Who was talking according to the meeting app ([`name_label`]), else the
    /// label from the STT provider's diarization, if any. Those start over
    /// with each connection; see [`speaker_label`].
    pub speaker: Option<String>,
    /// Person matched to this speaker.
    pub person_id: Option<PersonId>,
    /// Who to show: the person, or "Speaker 2" when there are several voices.
    /// Filled in when the transcript is read from the store.
    #[serde(default)]
    pub name: Option<String>,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// Interim results are replaced; only final segments are stored.
    pub is_final: bool,
}

impl TranscriptSegment {
    /// Who said it, as shown to the user and to AI models.
    pub fn who(&self) -> &str {
        match self.channel {
            Channel::Mic => "Me",
            Channel::System => self.name.as_deref().unwrap_or("Them"),
        }
    }
}

/// Providers number speakers from 0 again on every connection, so the same
/// label can mean someone else after a reconnect or Resume. Marks a label with
/// where its connection starts in the meeting; the first one stays as it is.
pub fn speaker_label(label: &str, starts_ms: u64) -> String {
    match starts_ms {
        0 => label.to_string(),
        ms => format!("{label}@{ms}"),
    }
}

/// The connection a label from [`speaker_label`] belongs to.
pub fn speaker_connection(label: &str) -> &str {
    label.split_once('@').map_or("", |(_, c)| c)
}

/// Marks a label that is a name read from the meeting app, not a voice number.
const NAME_LABEL: &str = "name:";

/// The label for lines said by someone the meeting app named.
pub fn name_label(name: &str) -> String {
    format!("{NAME_LABEL}{name}")
}

/// The name in a label from [`name_label`].
pub fn label_name(label: &str) -> Option<&str> {
    label.strip_prefix(NAME_LABEL)
}

/// One block of notes. `ai_generated` drives the black (user) vs grey (AI)
/// styling, and `sources` lets each line show where it came from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteBlock {
    pub text: String,
    pub ai_generated: bool,
    pub sources: Vec<SourceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceRef {
    Transcript { start_ms: u64, end_ms: u64 },
    RawNote { line: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub name: String,
    pub email: Option<String>,
    pub company_domain: Option<String>,
}

impl Person {
    /// The name, or one made from the address when that's all we have:
    /// `dana.scully@acme.com` is shown as "Dana Scully".
    pub fn display_name(&self) -> String {
        let Some((local, _)) = self.name.split_once('@') else {
            return self.name.clone();
        };
        let words: Vec<String> = local
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            })
            .collect();
        if words.is_empty() {
            self.name.clone()
        } else {
            words.join(" ")
        }
    }
}

/// A note template (shapes enhanced notes).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub built_in: bool,
}

/// What a recipe runs over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeScope {
    SingleMeeting,
    MultiMeeting,
}

/// A saved chat prompt, run with `/` in chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recipe {
    pub id: String,
    pub slash_command: String,
    pub name: String,
    pub prompt: String,
    pub scope: RecipeScope,
    pub built_in: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_known_by_address_only_gets_a_readable_name() {
        let shown = |name: &str| {
            Person {
                id: PersonId::nil(),
                name: name.into(),
                email: None,
                company_domain: None,
            }
            .display_name()
        };
        assert_eq!(shown("dana.scully@acme.com"), "Dana Scully");
        assert_eq!(shown("sam_lee2@acme.com"), "Sam Lee");
        assert_eq!(shown("Ada Lovelace"), "Ada Lovelace");
        assert_eq!(shown("42@acme.com"), "42@acme.com");
    }

    #[test]
    fn speaker_labels_say_which_connection_they_are_from() {
        assert_eq!(speaker_label("speaker_0", 0), "speaker_0");
        assert_eq!(speaker_connection("speaker_0"), "");
        let resumed = speaker_label("speaker_1", 9_000);
        assert_eq!(speaker_connection(&resumed), "9000");
        assert_eq!(
            speaker_connection(&speaker_label(&resumed, 500)),
            "9000@500"
        );
    }
}
