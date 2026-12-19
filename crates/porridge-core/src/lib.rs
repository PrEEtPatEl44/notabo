//! Domain types shared by every Porridge crate.
//!
//! These mirror the objects a Granola-style notetaker works with: a meeting,
//! its transcript (split into the user's mic and everyone else's system audio),
//! the user's raw notes, AI-enhanced notes, templates, recipes and people.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod echo;
pub mod recipes;
pub mod templates;

/// Default model for chat with meetings (OpenRouter model id). Users can pick
/// another in the model picker.
pub const DEFAULT_CHAT_MODEL: &str = "openai/gpt-6-sol";

/// Default live transcription model (Deepgram). Granola's default is the same.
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
    /// Speaker label from the STT provider's diarization, if any.
    pub speaker: Option<String>,
    /// Person matched to this speaker (participant names + voice embedding).
    pub person_id: Option<PersonId>,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// Interim results are replaced; only final segments are stored.
    pub is_final: bool,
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
