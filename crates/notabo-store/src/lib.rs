//! Local SQLite store. Everything the app knows lives here, and the MCP server
//! and chat retrieval read from the same file.
//!
//! - Schema changes are numbered migrations in `migrations/`, applied in order
//!   inside an immediate transaction, with `PRAGMA user_version` recording the
//!   last one. Two processes (the app and the MCP server) can open the same
//!   file at once: one migrates, the other waits, then finds nothing to do.
//! - WAL mode lets readers (MCP, search) run while the app writes.
//! - Deleting a meeting moves it to the trash (`deleted_at`); trashed meetings
//!   are hidden from lists and search until restored or purged.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use notabo_core::{
    Channel, Meeting, MeetingId, MeetingKind, MeetingPlatform, NoteBlock, Person, PersonId, Recipe,
    RecipeScope, Template, TranscriptSegment, echo,
    event::{Event, Reply},
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::Serialize;
use uuid::Uuid;

/// Migrations, in order. Never edit one that has shipped: append a new one.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_initial.sql"),
    include_str!("../migrations/0002_settings.sql"),
    include_str!("../migrations/0003_enhanced_edited.sql"),
    include_str!("../migrations/0004_chat.sql"),
    include_str!("../migrations/0005_chat_label.sql"),
    include_str!("../migrations/0006_speakers.sql"),
    include_str!("../migrations/0007_speaker_links.sql"),
    include_str!("../migrations/0008_consent_posts.sql"),
    include_str!("../migrations/0009_meeting_events.sql"),
    include_str!("../migrations/0010_title_from.sql"),
    include_str!("../migrations/0011_library_chats.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid stored value: {0}")]
    Invalid(String),
    #[error("meeting {0} not found")]
    NotFound(MeetingId),
    #[error(
        "this database was written by a newer Notabo (schema v{found}, this build knows v{known})"
    )]
    TooNew { found: usize, known: usize },
    #[error("this database needs updating (schema v{found}, latest v{known}); open Notabo once")]
    Outdated { found: usize, known: usize },
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// What names a note when the user doesn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleFrom {
    Calendar,
    Ai,
}

pub struct Store {
    conn: Connection,
}

/// A full-text search hit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchHit {
    pub meeting_id: MeetingId,
    /// `title`, `notes`, `enhanced` or `transcript`.
    pub field: String,
    /// Matching text with the hit wrapped in `[` `]`.
    pub snippet: String,
}

/// A meeting as listed on Home or in the trash.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetingSummary {
    pub id: MeetingId,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    /// Where the call was: as detected, or else as planned.
    pub platform: Option<MeetingPlatform>,
}

/// Where each `[T#]` in an answer points: line number to `(start_ms, end_ms)`.
pub type Cites = BTreeMap<u32, (u64, u64)>;

/// One message in a meeting's chat.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ChatMessage {
    /// `user` or `assistant`.
    pub role: String,
    pub content: String,
    /// Shown instead of `content` (a recipe run: `/action-items`).
    pub label: Option<String>,
    pub cites: Cites,
    pub created_at: DateTime<Utc>,
}

/// A chat about all meetings, as listed.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LibraryChat {
    pub id: Uuid,
    /// The first question, as asked.
    pub title: String,
    pub updated_at: DateTime<Utc>,
}

/// A question about all meetings and its answer. `cites` and `meetings` are
/// the app's own JSON; each entry in `meetings` has the meeting's `id`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LibraryExchange {
    pub question: String,
    /// Shown instead of `question` (a recipe run: `/weekly-recap`).
    pub label: Option<String>,
    pub answer: String,
    pub cites: serde_json::Value,
    pub meetings: serde_json::Value,
}

/// A voice on the other side of a call.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Speaker {
    /// The label on its transcript lines ('' when they have none).
    pub label: String,
    /// The person, "Speaker 2", or "Them" when there's only one voice.
    pub name: String,
    pub person_id: Option<PersonId>,
    /// The user said who this is (it isn't a guess).
    pub named: bool,
}

/// Whether at most one voice was heard per connection. A name from the meeting
/// app is one person; anyone without a name next to it is someone else.
fn one_voice(labels: &[String]) -> bool {
    if labels.iter().any(|l| notabo_core::label_name(l).is_some()) {
        return labels.len() == 1;
    }
    let mut seen = HashSet::new();
    labels
        .iter()
        .all(|l| seen.insert(notabo_core::speaker_connection(l)))
}

/// The labels with voices the meeting app named counted as that person.
fn linked(labels: &[String], links: &HashMap<String, String>) -> Vec<String> {
    let mut seen = HashSet::new();
    labels
        .iter()
        .map(|l| links.get(l).unwrap_or(l).clone())
        .filter(|l| seen.insert(l.clone()))
        .collect()
}

/// Everything about one meeting except its transcript.
#[derive(Debug, Clone, Serialize)]
pub struct MeetingRecord {
    pub meeting: Meeting,
    pub raw_notes: String,
    pub enhanced_notes: Option<Vec<NoteBlock>>,
    /// The user edited the enhanced notes since they were generated.
    pub enhanced_edited: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// Opens the database for reading only (for the MCP server): no
    /// migrations, no writes, and safe while the app is writing (WAL).
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self> {
        use rusqlite::OpenFlags;
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.execute_batch("PRAGMA query_only = ON;")?;
        let found: usize = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let known = MIGRATIONS.len();
        if found > known {
            return Err(StoreError::TooNew { found, known });
        }
        if found < known {
            return Err(StoreError::Outdated { found, known });
        }
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        enable_wal(&conn)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// The schema version this database is at.
    pub fn schema_version(&self) -> Result<usize> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    // ---------- meetings ----------

    /// Starts a new meeting now and returns it.
    pub fn create_meeting(&self, title: &str) -> Result<Meeting> {
        let meeting = Meeting {
            id: Uuid::now_v7(),
            title: title.to_string(),
            started_at: Utc::now(),
            ended_at: None,
            platform: None,
            kind: None,
            calendar_event_id: None,
            template_id: None,
        };
        self.insert_meeting(&meeting)?;
        Ok(meeting)
    }

    pub fn insert_meeting(&self, m: &Meeting) -> Result<()> {
        let now = ts(Utc::now());
        self.conn.execute(
            "INSERT INTO meetings (id, title, started_at, ended_at, platform, kind,
                                   calendar_event_id, template_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                m.id.to_string(),
                m.title,
                ts(m.started_at),
                m.ended_at.map(ts),
                m.platform.map(enum_str),
                m.kind.map(enum_str),
                m.calendar_event_id,
                m.template_id,
                now,
            ],
        )?;
        self.reindex(m.id, "title", &m.title)
    }

    /// One meeting, including one in the trash.
    pub fn get_meeting(&self, id: MeetingId) -> Result<Option<MeetingRecord>> {
        self.conn
            .query_row(
                "SELECT id, title, started_at, ended_at, platform, kind, calendar_event_id,
                        template_id, raw_notes, enhanced_notes, created_at, updated_at, deleted_at,
                        enhanced_edited
                 FROM meetings WHERE id = ?1",
                [id.to_string()],
                |r| Ok(read_record(r)),
            )
            .optional()?
            .transpose()
    }

    /// Meetings not in the trash, newest first.
    pub fn list_meetings(&self, limit: usize, offset: usize) -> Result<Vec<MeetingSummary>> {
        self.summaries(
            "WHERE deleted_at IS NULL ORDER BY started_at DESC LIMIT ?1 OFFSET ?2",
            limit,
            offset,
        )
    }

    /// Who spoke in each meeting that isn't in the trash, besides you, in the
    /// order they were first heard. Only voices with a name.
    pub fn who_spoke(&self) -> Result<HashMap<MeetingId, Vec<String>>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.meeting_id, COALESCE(s.speaker, '') AS label,
                    p.id, p.name, p.email, p.company_domain, l.same_as
             FROM transcript_segments s
             JOIN meetings m ON m.id = s.meeting_id AND m.deleted_at IS NULL
             LEFT JOIN speaker_links l ON l.meeting_id = s.meeting_id AND l.speaker = label
             LEFT JOIN meeting_speakers n ON n.meeting_id = s.meeting_id AND n.speaker = label
             LEFT JOIN meeting_speakers a ON a.meeting_id = s.meeting_id AND a.speaker = l.same_as
             LEFT JOIN people p ON p.id = COALESCE(n.person_id, a.person_id)
             WHERE s.channel = 'system'
             GROUP BY s.meeting_id, label
             ORDER BY s.meeting_id, MIN(s.start_ms)",
        )?;
        let mut rows = stmt.query([])?;
        let mut all: HashMap<MeetingId, Vec<String>> = HashMap::new();
        while let Some(r) = rows.next()? {
            let name = match r.get_ref(2)? {
                rusqlite::types::ValueRef::Null => {
                    let label = match r.get::<_, Option<String>>(6)? {
                        Some(same_as) => same_as,
                        None => r.get(1)?,
                    };
                    notabo_core::label_name(&label).map(String::from)
                }
                _ => Some(read_person_at(r, 2)?.display_name()),
            };
            let Some(name) = name else { continue };
            let people = all.entry(parse_uuid(&r.get::<_, String>(0)?)?).or_default();
            // Two labels with one name are one person.
            if !people.contains(&name) {
                people.push(name);
            }
        }
        Ok(all)
    }

    /// Who was in each meeting that isn't in the trash, besides you: those who
    /// spoke, then those invited who didn't decline.
    pub fn who_was_in(&self) -> Result<HashMap<MeetingId, Vec<String>>> {
        let mut all = self.who_spoke()?;
        let mut stmt = self.conn.prepare(
            "SELECT e.meeting_id, e.details FROM meeting_events e
             JOIN meetings m ON m.id = e.meeting_id AND m.deleted_at IS NULL
             WHERE e.details IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, details) = row?;
            let Ok(event) = serde_json::from_str::<Event>(&details) else {
                continue;
            };
            let people = all.entry(parse_uuid(&id)?).or_default();
            // Each voice stands for one guest at most: with two Sams invited
            // and one heard, the other is still listed.
            let mut heard = people.clone();
            for a in &event.attendees {
                let name = a.display_name();
                if let Some(i) = heard.iter().position(|h| may_be_same(h, &name)) {
                    heard.remove(i);
                } else if a.reply != Some(Reply::Declined) && !people.contains(&name) {
                    people.push(name);
                }
            }
        }
        Ok(all)
    }

    /// Meetings in the trash, most recently deleted first.
    pub fn list_trash(&self) -> Result<Vec<MeetingSummary>> {
        self.summaries(
            "WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC LIMIT ?1 OFFSET ?2",
            usize::MAX >> 1,
            0,
        )
    }

    /// The user names a note. From then on only they can change it.
    pub fn rename_meeting(&self, id: MeetingId, title: &str) -> Result<()> {
        self.update(id, "title_from = 'user', title = ?2", title)?;
        self.reindex(id, "title", title)
    }

    /// Names a note after its event or by AI, unless the user named it, or an
    /// AI title would replace another. Returns whether the name changed.
    pub fn name_meeting(&self, id: MeetingId, title: &str, from: TitleFrom) -> Result<bool> {
        let (from, replaces) = match from {
            TitleFrom::Calendar => ("calendar", "title_from IS NOT 'user'"),
            TitleFrom::Ai => ("ai", "title_from IS NULL"),
        };
        let old: Option<String> = self
            .conn
            .query_row(
                &format!("SELECT title FROM meetings WHERE id = ?1 AND {replaces}"),
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(old) = old else { return Ok(false) };
        self.conn.execute(
            "UPDATE meetings SET title = ?2, title_from = ?3, updated_at = ?4 WHERE id = ?1",
            params![id.to_string(), title, from, ts(Utc::now())],
        )?;
        self.reindex(id, "title", title)?;
        Ok(old != title)
    }

    /// Takes the calendar's name off a note again.
    pub fn forget_calendar_title(&self, id: MeetingId, title: &str) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE meetings SET title = ?2, title_from = NULL
             WHERE id = ?1 AND title_from = 'calendar'",
            params![id.to_string(), title],
        )?;
        if n == 0 {
            return Ok(());
        }
        self.reindex(id, "title", title)
    }

    /// Whether nobody and nothing has named the note yet.
    pub fn is_unnamed(&self, id: MeetingId) -> Result<bool> {
        Ok(self.unnamed()?.contains(&id))
    }

    /// Notes with the name they were made with, newest first.
    pub fn unnamed(&self) -> Result<Vec<MeetingId>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM meetings WHERE title_from IS NULL AND deleted_at IS NULL
             ORDER BY started_at DESC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| parse_uuid(&r?)).collect()
    }

    /// Ties a note to the calendar event it's about, in place of any earlier
    /// one. `by_hand`: the user chose it. A note without a template takes the
    /// one last used for the same series.
    pub fn link_event(&self, id: MeetingId, event: &Event, by_hand: bool) -> Result<()> {
        let json = serde_json::to_string(event).map_err(|e| StoreError::Invalid(e.to_string()))?;
        let tx = self.conn.unchecked_transaction()?;
        let before: Option<String> = self
            .conn
            .query_row(
                "SELECT calendar_event_id FROM meetings WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        self.update(id, "calendar_event_id = ?2", &event.id)?;
        self.save_event(id, Some(&json), by_hand)?;
        // Not when the same event changed: no template can be the user's choice.
        if let Some(series) = &event.series
            && before.as_ref() != Some(&event.id)
        {
            // Google names each occurrence `<series>_<start>`.
            self.conn.execute(
                "UPDATE meetings SET template_id =
                    (SELECT template_id FROM meetings
                     WHERE id <> ?1 AND deleted_at IS NULL
                       AND substr(calendar_event_id, 1, length(?2) + 1) = ?2 || '_'
                     ORDER BY started_at DESC LIMIT 1)
                 WHERE id = ?1 AND template_id IS NULL",
                params![id.to_string(), series],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The user says the note isn't about its event, so it's not matched again.
    pub fn unlink_event(&self, id: MeetingId) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute(
            "UPDATE meetings SET calendar_event_id = NULL WHERE id = ?1",
            [id.to_string()],
        )?;
        self.save_event(id, None, true)?;
        tx.commit()?;
        Ok(())
    }

    /// Also forgets who was invited: only events add attendees.
    fn save_event(&self, id: MeetingId, json: Option<&str>, by_hand: bool) -> Result<()> {
        self.conn.execute(
            "DELETE FROM meeting_attendees WHERE meeting_id = ?1",
            [id.to_string()],
        )?;
        self.conn.execute(
            "INSERT INTO meeting_events (meeting_id, details, by_hand) VALUES (?1, ?2, ?3)
             ON CONFLICT (meeting_id) DO UPDATE SET details = ?2, by_hand = ?3",
            params![id.to_string(), json, by_hand],
        )?;
        Ok(())
    }

    /// The event a note is about, and whether the user chose that (or none).
    pub fn event(&self, id: MeetingId) -> Result<(Option<Event>, bool)> {
        let row: Option<(Option<String>, bool)> = self
            .conn
            .query_row(
                "SELECT details, by_hand FROM meeting_events WHERE meeting_id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.map_or((None, false), |(json, by_hand)| {
            (json.and_then(|j| serde_json::from_str(&j).ok()), by_hand)
        }))
    }

    /// Every note tied to an event, with the event's id.
    pub fn linked_notes(&self) -> Result<Vec<(MeetingId, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, calendar_event_id FROM meetings WHERE calendar_event_id IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
        rows.map(|r| {
            r.map_err(Into::into)
                .and_then(|(id, e)| Ok((parse_uuid(&id)?, e)))
        })
        .collect()
    }

    /// The last note before this one about the same recurring event.
    pub fn previous_in_series(
        &self,
        id: MeetingId,
        series: &str,
    ) -> Result<Option<MeetingSummary>> {
        let found = self.summaries_with(
            "JOIN meeting_events e ON e.meeting_id = meetings.id
             WHERE deleted_at IS NULL AND json_extract(e.details, '$.series') = ?1
               AND started_at < (SELECT started_at FROM meetings WHERE id = ?2)
             ORDER BY started_at DESC LIMIT 1",
            params![series, id.to_string()],
        )?;
        Ok(found.into_iter().next())
    }

    /// Recording begins: a note opened earlier, to prepare, starts now.
    pub fn start_meeting(&self, id: MeetingId, at: DateTime<Utc>) -> Result<()> {
        self.update(id, "started_at = ?2", &ts(at))
    }

    /// Where the call is, as detected.
    pub fn set_platform(&self, id: MeetingId, platform: MeetingPlatform) -> Result<()> {
        self.update(id, "platform = ?2", &enum_str(platform))
    }

    /// The latest note about a calendar event, unless it's in the trash.
    pub fn note_for_event(&self, event_id: &str) -> Result<Option<MeetingId>> {
        self.conn
            .query_row(
                "SELECT id FROM meetings WHERE calendar_event_id = ?1 AND deleted_at IS NULL
                 ORDER BY started_at DESC LIMIT 1",
                [event_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(|id| parse_uuid(&id))
            .transpose()
    }

    pub fn end_meeting(&self, id: MeetingId, ended_at: DateTime<Utc>) -> Result<()> {
        self.update(id, "ended_at = ?2", &ts(ended_at))
    }

    /// The user's own notes (what they typed during the meeting).
    pub fn set_raw_notes(&self, id: MeetingId, notes: &str) -> Result<()> {
        self.update(id, "raw_notes = ?2", notes)?;
        self.reindex(id, "notes", notes)
    }

    /// AI-enhanced notes, replacing any earlier version. `edited` says the
    /// user changed them since they were generated.
    pub fn set_enhanced_notes(
        &self,
        id: MeetingId,
        blocks: &[NoteBlock],
        edited: bool,
    ) -> Result<()> {
        let json = serde_json::to_string(blocks).map_err(|e| StoreError::Invalid(e.to_string()))?;
        let set = if edited {
            "enhanced_notes = ?2, enhanced_edited = 1"
        } else {
            "enhanced_notes = ?2, enhanced_edited = 0"
        };
        self.update(id, set, &json)?;
        let text: Vec<&str> = blocks.iter().map(|b| b.text.as_str()).collect();
        self.reindex(id, "enhanced", &text.join("\n"))
    }

    // ---------- trash ----------

    /// Moves a meeting to the trash. It disappears from lists and search.
    pub fn trash(&self, id: MeetingId) -> Result<()> {
        self.update(id, "deleted_at = ?2", &ts(Utc::now()))
    }

    pub fn restore(&self, id: MeetingId) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE meetings SET deleted_at = NULL, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), ts(Utc::now())],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(id));
        }
        Ok(())
    }

    /// Deletes a meeting for good: its transcript, attendees and search entries
    /// too, and every answer in a chat about all meetings that drew on it.
    pub fn purge(&self, id: MeetingId) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM search_index WHERE meeting_id = ?1",
            [id.to_string()],
        )?;
        let n = tx.execute("DELETE FROM meetings WHERE id = ?1", [id.to_string()])?;
        if n == 0 {
            return Err(StoreError::NotFound(id));
        }
        tx.execute(
            "DELETE FROM library_exchanges WHERE EXISTS
             (SELECT 1 FROM json_each(meetings) m WHERE json_extract(m.value, '$.id') = ?1)",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM library_chats WHERE id NOT IN (SELECT chat_id FROM library_exchanges)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Purges every meeting in the trash. Returns how many were deleted.
    pub fn empty_trash(&self) -> Result<usize> {
        let trashed = self.list_trash()?;
        for m in &trashed {
            self.purge(m.id)?;
        }
        Ok(trashed.len())
    }

    // ---------- transcript ----------

    /// Stores a final transcript segment and indexes its text. Interim results
    /// are kept in memory by the caller, never stored.
    pub fn append_segment(&self, s: &TranscriptSegment) -> Result<()> {
        if !s.is_final {
            return Err(StoreError::Invalid(
                "interim segments are not stored".into(),
            ));
        }
        self.conn.execute(
            "INSERT INTO transcript_segments
                 (meeting_id, channel, speaker, person_id, start_ms, end_ms, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                s.meeting_id.to_string(),
                channel_str(s.channel),
                s.speaker,
                s.person_id.map(|p| p.to_string()),
                s.start_ms as i64,
                s.end_ms as i64,
                s.text
            ],
        )?;
        self.conn.execute(
            "INSERT INTO search_index (meeting_id, field, body) VALUES (?1, 'transcript', ?2)",
            params![s.meeting_id.to_string(), s.text],
        )?;
        Ok(())
    }

    /// Changes a stored segment's text, or removes it if `text` is empty.
    pub fn trim_segment(&self, s: &TranscriptSegment, text: &str) -> Result<()> {
        let id = s.meeting_id.to_string();
        let row: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM transcript_segments
                 WHERE meeting_id = ?1 AND channel = ?2 AND start_ms = ?3 AND text = ?4",
                params![id, channel_str(s.channel), s.start_ms as i64, s.text],
                |r| r.get(0),
            )
            .optional()?;
        let Some(row) = row else { return Ok(()) };
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT rowid FROM search_index
                 WHERE meeting_id = ?1 AND field = 'transcript' AND body = ?2",
                params![id, s.text],
                |r| r.get(0),
            )
            .optional()?;
        let tx = self.conn.unchecked_transaction()?;
        if text.is_empty() {
            tx.execute("DELETE FROM transcript_segments WHERE id = ?1", [row])?;
            tx.execute("DELETE FROM search_index WHERE rowid = ?1", [found])?;
        } else {
            tx.execute(
                "UPDATE transcript_segments SET text = ?2 WHERE id = ?1",
                params![row, text],
            )?;
            tx.execute(
                "UPDATE search_index SET body = ?2 WHERE rowid = ?1",
                params![found, text],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The stored (final) transcript, in time order, with who said each line,
    /// and without the call's echo in the user's own lines.
    pub fn transcript(&self, id: MeetingId) -> Result<Vec<TranscriptSegment>> {
        let mut stmt = self.conn.prepare(
            "SELECT channel, speaker, person_id, start_ms, end_ms, text
             FROM transcript_segments WHERE meeting_id = ?1 ORDER BY start_ms, id",
        )?;
        let rows = stmt.query_map([id.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let speakers = self.speakers(id)?;
        let lines: Result<Vec<_>> = rows
            .map(|row| {
                let (channel, speaker, person_id, start_ms, end_ms, text) = row?;
                let channel = parse_channel(&channel)?;
                let who = speakers.iter().find(|s| {
                    channel == Channel::System && s.label == speaker.as_deref().unwrap_or_default()
                });
                Ok(TranscriptSegment {
                    meeting_id: id,
                    channel,
                    speaker,
                    person_id: match who.and_then(|w| w.person_id) {
                        Some(p) => Some(p),
                        None => person_id.map(|p| parse_uuid(&p)).transpose()?,
                    },
                    name: who.map(|w| w.name.clone()),
                    start_ms: start_ms as u64,
                    end_ms: end_ms as u64,
                    text,
                    is_final: true,
                })
            })
            .collect();
        Ok(echo::drop_echoes(lines?))
    }

    // ---------- speakers ----------

    /// The other voices in a meeting, in the order they first spoke.
    ///
    /// Someone the user hasn't named gets the name the meeting app showed, or
    /// the guest's in a one-to-one (one guest invited, one voice heard),
    /// otherwise a number.
    pub fn speakers(&self, id: MeetingId) -> Result<Vec<Speaker>> {
        let labels = self.speaker_labels(id)?;
        let links = self.speaker_links(id)?;
        let named = self.named_speakers(id)?;
        let one_voice = one_voice(&linked(&labels, &links));
        // The voice has a new label after Resume: still the person named before.
        let mut candidates: Vec<Person> = named.values().cloned().collect();
        candidates.sort_by_key(|p| p.id);
        candidates.dedup_by_key(|p| p.id);
        if candidates.is_empty() {
            candidates = self.invited(id)?;
        }
        let only = match candidates.as_slice() {
            [p] if one_voice => Some(p),
            _ => None,
        };
        let mut voices = 0;
        Ok(labels
            .into_iter()
            .map(|label| {
                // A voice keeps its number once it has a name, so the others'
                // don't change during the call.
                if notabo_core::label_name(&label).is_none() {
                    voices += 1;
                }
                let same_as = links.get(&label).unwrap_or(&label);
                let shown = notabo_core::label_name(same_as);
                let mine = named.get(&label).or_else(|| named.get(same_as));
                let person = mine.or(only.filter(|_| shown.is_none()));
                Speaker {
                    name: match (person, shown) {
                        (Some(p), _) => p.display_name(),
                        (None, Some(name)) => name.into(),
                        (None, None) if one_voice => "Them".into(),
                        (None, None) => format!("Speaker {voices}"),
                    },
                    person_id: person.map(|p| p.id),
                    named: mine.is_some(),
                    label,
                }
            })
            .collect())
    }

    /// The people the user said the speakers are.
    fn named_speakers(&self, id: MeetingId) -> Result<HashMap<String, Person>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.speaker, p.id, p.name, p.email, p.company_domain
             FROM meeting_speakers s JOIN people p ON p.id = s.person_id
             WHERE s.meeting_id = ?1",
        )?;
        stmt.query_map([id.to_string()], |r| {
            Ok((r.get::<_, String>(0)?, read_person_at(r, 1)))
        })?
        .map(|row| {
            let (label, person) = row?;
            Ok((label, person?))
        })
        .collect()
    }

    /// Voice label → the label of the person the meeting app showed for it.
    fn speaker_links(&self, id: MeetingId) -> Result<HashMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT speaker, same_as FROM speaker_links WHERE meeting_id = ?1")?;
        let rows = stmt.query_map([id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How posting the consent message in `app`'s chat went (`reason`: why it
    /// isn't there). Replaces what was saved for the note before.
    pub fn save_consent_post(
        &self,
        id: MeetingId,
        app: &str,
        posted: bool,
        reason: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO consent_posts (meeting_id, app, posted, reason)
             VALUES (?1, ?2, ?3, ?4)",
            params![id.to_string(), app, posted, reason],
        )?;
        Ok(())
    }

    /// Whether the consent message was posted for a note, and why not.
    pub fn consent_post(&self, id: MeetingId) -> Result<Option<(bool, Option<String>)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT posted, reason FROM consent_posts WHERE meeting_id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// The meeting app showed whose voice `label` is: all its lines get that
    /// name, the earlier ones too. `None` when it turns out not to be clear.
    pub fn link_speaker(&self, id: MeetingId, label: &str, name: Option<&str>) -> Result<()> {
        match name {
            Some(name) => self.conn.execute(
                "INSERT INTO speaker_links (meeting_id, speaker, same_as) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET same_as = excluded.same_as",
                params![id.to_string(), label, notabo_core::name_label(name)],
            )?,
            None => self.conn.execute(
                "DELETE FROM speaker_links WHERE meeting_id = ?1 AND speaker = ?2",
                params![id.to_string(), label],
            )?,
        };
        Ok(())
    }

    /// Distinct labels on a meeting's system-audio lines, as first heard.
    fn speaker_labels(&self, id: MeetingId) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT COALESCE(speaker, '') FROM transcript_segments
             WHERE meeting_id = ?1 AND channel = 'system'
             GROUP BY 1 ORDER BY MIN(start_ms), MIN(id)",
        )?;
        let rows = stmt.query_map([id.to_string()], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Says who a speaker is, for the whole meeting; `None` takes the name
    /// back. That covers all the labels shown as that speaker, and when only
    /// one voice was heard (and the app named nobody), every label.
    pub fn name_speaker(&self, id: MeetingId, label: &str, person: Option<PersonId>) -> Result<()> {
        let mut labels = self.speaker_labels(id)?;
        let links = self.speaker_links(id)?;
        let shown = linked(&labels, &links);
        let from_app = shown.iter().any(|l| notabo_core::label_name(l).is_some());
        if from_app || !one_voice(&shown) {
            let named = self.named_speakers(id)?;
            // Who the app showed, and who the user said it is.
            let is = |l: &String| {
                let same_as = links.get(l).unwrap_or(l).clone();
                let person = named.get(l).or_else(|| named.get(&same_as));
                (same_as, person.map(|p| p.id))
            };
            let this = is(&label.to_string());
            // Lines that get the app's name later count too.
            labels.push(this.0.clone());
            labels.retain(|l| l == label || is(l) == this);
        }
        labels.push(label.to_string());
        labels.sort();
        labels.dedup();
        let tx = self.conn.unchecked_transaction()?;
        for label in &labels {
            tx.execute(
                "DELETE FROM meeting_speakers WHERE meeting_id = ?1 AND speaker = ?2",
                params![id.to_string(), label],
            )?;
            if let Some(p) = person {
                tx.execute(
                    "INSERT INTO meeting_speakers (meeting_id, speaker, person_id)
                     VALUES (?1, ?2, ?3)",
                    params![id.to_string(), label, p.to_string()],
                )?;
            }
        }
        // A mistyped name shouldn't stay in the address book.
        tx.execute(
            "DELETE FROM people WHERE email IS NULL
                 AND id NOT IN (SELECT person_id FROM meeting_speakers)
                 AND id NOT IN (SELECT person_id FROM meeting_attendees)
                 AND id NOT IN (SELECT person_id FROM transcript_segments
                                WHERE person_id IS NOT NULL)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    // ---------- chat ----------

    /// Saves a question and its answer together (so a failed answer leaves
    /// no dangling question), returning the saved answer.
    /// `label` is what the chat shows for the question instead of its text
    /// (a recipe run shows `/action-items`, not the whole prompt).
    pub fn append_chat_exchange(
        &self,
        meeting: MeetingId,
        question: &str,
        label: Option<&str>,
        answer: &str,
        cites: &Cites,
    ) -> Result<ChatMessage> {
        let now = Utc::now();
        let cites_json =
            serde_json::to_string(cites).map_err(|e| StoreError::Invalid(e.to_string()))?;
        let tx = self.conn.unchecked_transaction()?;
        for (role, content, label, cites) in [
            ("user", question, label, "{}"),
            ("assistant", answer, None, cites_json.as_str()),
        ] {
            tx.execute(
                "INSERT INTO chat_messages (meeting_id, role, content, label, cites, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![meeting.to_string(), role, content, label, cites, ts(now)],
            )?;
        }
        tx.commit()?;
        Ok(ChatMessage {
            role: "assistant".into(),
            content: answer.into(),
            label: None,
            cites: cites.clone(),
            created_at: now,
        })
    }

    /// A meeting's chat, oldest first.
    pub fn chat(&self, meeting: MeetingId) -> Result<Vec<ChatMessage>> {
        let mut stmt = self.conn.prepare(
            "SELECT role, content, cites, created_at, label FROM chat_messages
             WHERE meeting_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([meeting.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (role, content, cites, created_at, label) = row?;
            Ok(ChatMessage {
                role,
                content,
                label,
                cites: serde_json::from_str(&cites).unwrap_or_default(),
                created_at: parse_ts(&created_at)?,
            })
        })
        .collect()
    }

    // ---------- chats about all meetings ----------

    /// Saves a question and its answer in `chat`, or in a new chat without one.
    /// Returns the chat; `None` if it was deleted while the answer was written.
    pub fn append_library_exchange(
        &self,
        chat: Option<Uuid>,
        exchange: &LibraryExchange,
    ) -> Result<Option<Uuid>> {
        let now = ts(Utc::now());
        let tx = self.conn.unchecked_transaction()?;
        let id = match chat {
            Some(id) => {
                let found = tx.execute(
                    "UPDATE library_chats SET updated_at = ?2 WHERE id = ?1",
                    params![id.to_string(), now],
                )?;
                if found == 0 {
                    return Ok(None);
                }
                id
            }
            None => {
                let id = Uuid::now_v7();
                let title = exchange.label.as_ref().unwrap_or(&exchange.question);
                tx.execute(
                    "INSERT INTO library_chats (id, title, updated_at) VALUES (?1, ?2, ?3)",
                    params![id.to_string(), title, now],
                )?;
                id
            }
        };
        tx.execute(
            "INSERT INTO library_exchanges (chat_id, question, label, answer, cites, meetings)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id.to_string(),
                exchange.question,
                exchange.label,
                exchange.answer,
                exchange.cites.to_string(),
                exchange.meetings.to_string()
            ],
        )?;
        tx.commit()?;
        Ok(Some(id))
    }

    /// Chats about all meetings, the last one used first.
    pub fn library_chats(&self) -> Result<Vec<LibraryChat>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, updated_at FROM library_chats
             ORDER BY updated_at DESC,
                      (SELECT MAX(e.id) FROM library_exchanges e WHERE e.chat_id = library_chats.id) DESC
             LIMIT 100",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (id, title, updated_at) = row?;
            Ok(LibraryChat {
                id: Uuid::parse_str(&id).map_err(|e| StoreError::Invalid(e.to_string()))?,
                title,
                updated_at: parse_ts(&updated_at)?,
            })
        })
        .collect()
    }

    /// What was asked and answered in a chat about all meetings, oldest first.
    pub fn library_chat(&self, chat: Uuid) -> Result<Vec<LibraryExchange>> {
        let mut stmt = self.conn.prepare(
            "SELECT question, label, answer, cites, meetings FROM library_exchanges
             WHERE chat_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([chat.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let json =
            |s: &str| serde_json::from_str(s).map_err(|e| StoreError::Invalid(e.to_string()));
        rows.map(|row| {
            let (question, label, answer, cites, meetings) = row?;
            Ok(LibraryExchange {
                question,
                label,
                answer,
                cites: json(&cites)?,
                meetings: json(&meetings)?,
            })
        })
        .collect()
    }

    pub fn delete_library_chat(&self, chat: Uuid) -> Result<()> {
        self.conn.execute(
            "DELETE FROM library_chats WHERE id = ?1",
            [chat.to_string()],
        )?;
        Ok(())
    }

    // ---------- search ----------

    /// Full-text search across titles, notes and transcripts of meetings that
    /// aren't in the trash. Accepts whatever the user types: words are matched
    /// in any order, and the last word as a prefix (search as you type).
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let Some(fts) = fts_query(query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT meeting_id, field, snippet(search_index, 2, '[', ']', '…', 12)
             FROM search_index
             WHERE search_index MATCH ?1
               AND meeting_id IN (SELECT id FROM meetings WHERE deleted_at IS NULL)
             ORDER BY rank LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![fts, limit as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (id, field, snippet) = row?;
            Ok(SearchHit {
                meeting_id: parse_uuid(&id)?,
                field,
                snippet,
            })
        })
        .collect()
    }

    /// Meetings that mention any of `words`, in their text or among their people,
    /// best first. A word few meetings have counts for more, and meetings that
    /// fit much worse than the best one are left out.
    pub fn mentioning(&self, words: &[String], limit: usize) -> Result<Vec<MeetingId>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM meetings WHERE deleted_at IS NULL AND id IN (
                 SELECT meeting_id FROM search_index WHERE search_index MATCH ?1
                 UNION
                 SELECT a.meeting_id FROM meeting_attendees a JOIN people p ON p.id = a.person_id
                  WHERE p.name LIKE ?2
                 UNION
                 SELECT s.meeting_id FROM meeting_speakers s JOIN people p ON p.id = s.person_id
                  WHERE p.name LIKE ?2
                 UNION
                 SELECT meeting_id FROM transcript_segments WHERE speaker LIKE ?3
                 UNION
                 SELECT meeting_id FROM speaker_links WHERE same_as LIKE ?3)",
        )?;
        let total: i64 = self
            .conn
            .query_row("SELECT count(*) FROM meetings", [], |r| r.get(0))?;
        let mut scores: HashMap<String, f64> = HashMap::new();
        for word in words {
            // Letters and digits only, so it can't be read as search syntax.
            let word: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            if word.is_empty() {
                continue;
            }
            let found = stmt
                .query_map(
                    params![
                        format!("\"{word}\""),
                        format!("%{word}%"),
                        format!("{}%", notabo_core::name_label(&format!("%{word}")))
                    ],
                    |r| r.get::<_, String>(0),
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let weight = (1.0 + total as f64 / found.len().max(1) as f64).ln();
            for id in found {
                *scores.entry(id).or_default() += weight;
            }
        }
        let best = scores.values().copied().fold(0.0, f64::max);
        let mut fit: Vec<(String, f64)> = scores
            .into_iter()
            .filter(|(_, s)| *s >= best / 2.0)
            .collect();
        // Ids are in time order (UUIDv7), so ties go to the newest.
        fit.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        fit.iter()
            .take(limit)
            .map(|(id, _)| parse_uuid(id))
            .collect()
    }

    /// Meetings with something in them that started in a stretch of time, newest first.
    pub fn meetings_between(
        &self,
        from: Option<DateTime<Utc>>,
        to: Option<DateTime<Utc>>,
        limit: usize,
    ) -> Result<Vec<MeetingId>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM meetings m
             WHERE deleted_at IS NULL
               AND (?1 IS NULL OR started_at >= ?1) AND (?2 IS NULL OR started_at < ?2)
               AND (enhanced_notes IS NOT NULL OR trim(raw_notes) <> ''
                    OR EXISTS (SELECT 1 FROM transcript_segments WHERE meeting_id = m.id))
             ORDER BY started_at DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![from.map(ts), to.map(ts), limit as i64], |r| {
            r.get::<_, String>(0)
        })?;
        rows.map(|id| parse_uuid(&id?)).collect()
    }

    // ---------- people ----------

    /// Adds a person, or updates the one with the same email. A name that is
    /// just the email doesn't replace a real one.
    pub fn upsert_person(
        &self,
        name: &str,
        email: Option<&str>,
        company_domain: Option<&str>,
    ) -> Result<Person> {
        let email = email.map(|e| e.trim().to_ascii_lowercase());
        if let Some(email) = &email
            && let Some(id) = self
                .conn
                .query_row("SELECT id FROM people WHERE email = ?1", [email], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
        {
            self.conn.execute(
                "UPDATE people SET name = CASE WHEN lower(?2) = email THEN name ELSE ?2 END,
                        company_domain = COALESCE(?3, company_domain)
                 WHERE id = ?1",
                params![id, name, company_domain],
            )?;
            return self.person(parse_uuid(&id)?);
        }
        let id = Uuid::now_v7();
        self.conn.execute(
            "INSERT INTO people (id, name, email, company_domain) VALUES (?1, ?2, ?3, ?4)",
            params![id.to_string(), name, email, company_domain],
        )?;
        self.person(id)
    }

    /// The person with this name, added if new.
    pub fn person_named(&self, name: &str) -> Result<Person> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StoreError::Invalid("a person needs a name".into()));
        }
        let known = self
            .people()?
            .into_iter()
            .map(|(p, _)| p)
            .find(|p| p.display_name().to_lowercase() == name.to_lowercase());
        match known {
            Some(p) => Ok(p),
            None => self.upsert_person(name, None, None),
        }
    }

    pub fn person(&self, id: PersonId) -> Result<Person> {
        self.conn.query_row(
            "SELECT id, name, email, company_domain FROM people WHERE id = ?1",
            [id.to_string()],
            |r| Ok(read_person(r)),
        )?
    }

    pub fn add_attendee(&self, meeting: MeetingId, person: PersonId) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO meeting_attendees (meeting_id, person_id) VALUES (?1, ?2)",
            params![meeting.to_string(), person.to_string()],
        )?;
        Ok(())
    }

    /// Everyone in a meeting: invited, or named as a speaker.
    pub fn attendees(&self, meeting: MeetingId) -> Result<Vec<Person>> {
        self.people_in(
            meeting,
            "SELECT person_id FROM meeting_attendees WHERE meeting_id = ?1
             UNION SELECT person_id FROM meeting_speakers WHERE meeting_id = ?1",
        )
    }

    fn invited(&self, meeting: MeetingId) -> Result<Vec<Person>> {
        self.people_in(
            meeting,
            "SELECT person_id FROM meeting_attendees WHERE meeting_id = ?1",
        )
    }

    fn people_in(&self, meeting: MeetingId, ids: &str) -> Result<Vec<Person>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, name, email, company_domain FROM people
             WHERE id IN ({ids}) ORDER BY name"
        ))?;
        let rows = stmt.query_map([meeting.to_string()], |r| Ok(read_person(r)))?;
        rows.map(|r| r?).collect()
    }

    /// Everyone in the address book, by name, with how many meetings
    /// (not in the trash) they attended.
    pub fn people(&self) -> Result<Vec<(Person, usize)>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.name, p.email, p.company_domain,
                    (SELECT COUNT(*) FROM meetings m WHERE m.deleted_at IS NULL AND m.id IN
                        (SELECT meeting_id FROM meeting_attendees WHERE person_id = p.id
                         UNION SELECT meeting_id FROM meeting_speakers WHERE person_id = p.id))
             FROM people p ORDER BY p.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| Ok((read_person(r), r.get::<_, i64>(4)?)))?;
        rows.map(|row| {
            let (person, n) = row?;
            Ok((person?, n as usize))
        })
        .collect()
    }

    // ---------- templates and recipes ----------

    pub fn upsert_template(&self, t: &Template) -> Result<()> {
        self.conn.execute(
            "INSERT INTO templates (id, name, instructions, built_in) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET name = ?2, instructions = ?3, built_in = ?4",
            params![t.id, t.name, t.instructions, t.built_in],
        )?;
        Ok(())
    }

    pub fn delete_template(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM templates WHERE id = ?1", [id])?;
        // Notes that used it fall back to the default template.
        self.conn.execute(
            "UPDATE meetings SET template_id = NULL WHERE template_id = ?1",
            [id],
        )?;
        Ok(())
    }

    /// The template a meeting's notes are written with (`None`: the default).
    pub fn set_meeting_template(&self, id: MeetingId, template_id: Option<&str>) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE meetings SET template_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![id.to_string(), template_id, ts(Utc::now())],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(id));
        }
        Ok(())
    }

    pub fn templates(&self) -> Result<Vec<Template>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, instructions, built_in FROM templates ORDER BY name")?;
        let rows = stmt.query_map([], |r| {
            Ok(Template {
                id: r.get(0)?,
                name: r.get(1)?,
                instructions: r.get(2)?,
                built_in: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn upsert_recipe(&self, r: &Recipe) -> Result<()> {
        self.conn.execute(
            "INSERT INTO recipes (id, slash_command, name, prompt, scope, built_in)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET slash_command = ?2, name = ?3, prompt = ?4,
                                           scope = ?5, built_in = ?6",
            params![
                r.id,
                r.slash_command,
                r.name,
                r.prompt,
                enum_str(r.scope),
                r.built_in
            ],
        )?;
        Ok(())
    }

    pub fn delete_recipe(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM recipes WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn recipes(&self) -> Result<Vec<Recipe>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, slash_command, name, prompt, scope, built_in FROM recipes ORDER BY slash_command",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, bool>(5)?,
            ))
        })?;
        rows.map(|row| {
            let (id, slash_command, name, prompt, scope, built_in) = row?;
            Ok(Recipe {
                id,
                slash_command,
                name,
                prompt,
                scope: parse_enum::<RecipeScope>(&scope)?,
                built_in,
            })
        })
        .collect()
    }

    // ---------- settings ----------

    /// A stored setting (JSON text), if set. Never used for secrets.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?2",
            params![key, value],
        )?;
        Ok(())
    }

    // ---------- helpers ----------

    /// Updates one column (`set` uses `?2`) and `updated_at`.
    fn update(&self, id: MeetingId, set: &str, value: &str) -> Result<()> {
        let n = self.conn.execute(
            &format!("UPDATE meetings SET {set}, updated_at = ?3 WHERE id = ?1"),
            params![id.to_string(), value, ts(Utc::now())],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(id));
        }
        Ok(())
    }

    /// Replaces a meeting's search entry for one field.
    fn reindex(&self, id: MeetingId, field: &str, body: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM search_index WHERE meeting_id = ?1 AND field = ?2",
            params![id.to_string(), field],
        )?;
        if !body.trim().is_empty() {
            self.conn.execute(
                "INSERT INTO search_index (meeting_id, field, body) VALUES (?1, ?2, ?3)",
                params![id.to_string(), field, body],
            )?;
        }
        Ok(())
    }

    fn summaries(&self, tail: &str, limit: usize, offset: usize) -> Result<Vec<MeetingSummary>> {
        self.summaries_with(tail, params![limit as i64, offset as i64])
    }

    fn summaries_with(
        &self,
        tail: &str,
        with: impl rusqlite::Params,
    ) -> Result<Vec<MeetingSummary>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, title, started_at, ended_at, deleted_at,
                    COALESCE(platform, (SELECT json_extract(e.details, '$.platform')
                                        FROM meeting_events e WHERE e.meeting_id = meetings.id))
             FROM meetings {tail}"
        ))?;
        let rows = stmt.query_map(with, |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?;
        rows.map(|row| {
            let (id, title, started_at, ended_at, deleted_at, platform) = row?;
            Ok(MeetingSummary {
                id: parse_uuid(&id)?,
                title,
                started_at: parse_ts(&started_at)?,
                ended_at: ended_at.as_deref().map(parse_ts).transpose()?,
                deleted_at: deleted_at.as_deref().map(parse_ts).transpose()?,
                platform: platform.as_deref().map(parse_enum).transpose()?,
            })
        })
        .collect()
    }
}

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Switches the file to WAL mode. On a new file this needs an exclusive lock,
/// and SQLite returns "database is locked" right away when another process
/// holds it, without waiting the busy timeout, so retry until the timeout.
/// Once the file is in WAL mode, this is a no-op that takes no lock.
fn enable_wal(conn: &Connection) -> Result<()> {
    let deadline = std::time::Instant::now() + BUSY_TIMEOUT;
    let mut wait = Duration::from_millis(2);
    loop {
        match conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0)) {
            Ok(_) => return Ok(()),
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_millis(100));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Applies pending migrations. `BEGIN IMMEDIATE` takes the write lock before
/// reading the version, so two processes opening a new file can't both migrate.
fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: usize = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > MIGRATIONS.len() {
        return Err(StoreError::TooNew {
            found: current,
            known: MIGRATIONS.len(),
        });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i + 1)?;
    }
    tx.commit()?;
    Ok(())
}

/// Turns free text into a safe FTS5 query: each word quoted (so `"`, `-`,
/// `:` or `OR` can't break the syntax), all words required, last one a prefix.
fn fts_query(input: &str) -> Option<String> {
    let words: Vec<String> = input
        .split_whitespace()
        .map(|w| w.replace('"', ""))
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .collect();
    let last = words.len().checked_sub(1)?;
    Some(
        words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                if i == last {
                    format!("\"{w}\"*")
                } else {
                    format!("\"{w}\"")
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn ts(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_ts(s: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|_| StoreError::Invalid(format!("timestamp {s}")))
}

fn parse_uuid(s: &str) -> Result<Uuid> {
    s.parse()
        .map_err(|_| StoreError::Invalid(format!("id {s}")))
}

fn channel_str(c: Channel) -> &'static str {
    match c {
        Channel::Mic => "mic",
        Channel::System => "system",
    }
}

fn parse_channel(s: &str) -> Result<Channel> {
    match s {
        "mic" => Ok(Channel::Mic),
        "system" => Ok(Channel::System),
        other => Err(StoreError::Invalid(format!("channel {other}"))),
    }
}

/// A unit enum's serde name, e.g. `MeetingPlatform::GoogleMeet` → `google_meet`.
/// "Sam" and "Sam Lee": one name is the start of the other, in whole words.
fn may_be_same(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    a.split_whitespace()
        .zip(b.split_whitespace())
        .all(|(x, y)| x == y)
}

fn enum_str<T: Serialize>(v: T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        other => unreachable!("not a unit enum: {other:?}"),
    }
}

fn parse_enum<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
    serde_json::from_value(serde_json::Value::String(s.to_string()))
        .map_err(|_| StoreError::Invalid(format!("value {s}")))
}

fn read_record(r: &Row<'_>) -> Result<MeetingRecord> {
    let get = |i: usize| -> Result<Option<String>> { Ok(r.get::<_, Option<String>>(i)?) };
    let required = |i: usize| -> Result<String> { Ok(r.get::<_, String>(i)?) };
    let enhanced = get(9)?
        .map(|json| serde_json::from_str::<Vec<NoteBlock>>(&json))
        .transpose()
        .map_err(|e| StoreError::Invalid(format!("enhanced notes: {e}")))?;
    Ok(MeetingRecord {
        meeting: Meeting {
            id: parse_uuid(&required(0)?)?,
            title: required(1)?,
            started_at: parse_ts(&required(2)?)?,
            ended_at: get(3)?.as_deref().map(parse_ts).transpose()?,
            platform: get(4)?
                .as_deref()
                .map(parse_enum::<MeetingPlatform>)
                .transpose()?,
            kind: get(5)?
                .as_deref()
                .map(parse_enum::<MeetingKind>)
                .transpose()?,
            calendar_event_id: get(6)?,
            template_id: get(7)?,
        },
        raw_notes: required(8)?,
        enhanced_notes: enhanced,
        created_at: parse_ts(&required(10)?)?,
        updated_at: parse_ts(&required(11)?)?,
        deleted_at: get(12)?.as_deref().map(parse_ts).transpose()?,
        enhanced_edited: r.get::<_, i64>(13)? != 0,
    })
}

fn read_person(r: &Row<'_>) -> Result<Person> {
    read_person_at(r, 0)
}

/// A person whose columns start at `i`.
fn read_person_at(r: &Row<'_>, i: usize) -> Result<Person> {
    Ok(Person {
        id: parse_uuid(&r.get::<_, String>(i)?)?,
        name: r.get(i + 1)?,
        email: r.get(i + 2)?,
        company_domain: r.get(i + 3)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_query_is_safe_for_any_input() {
        assert_eq!(fts_query("acme"), Some("\"acme\"*".into()));
        assert_eq!(fts_query("acme pri"), Some("\"acme\" \"pri\"*".into()));
        assert_eq!(
            fts_query("  \"quoted\"  -x"),
            Some("\"quoted\" \"-x\"*".into())
        );
        assert_eq!(
            fts_query("OR AND NOT"),
            Some("\"OR\" \"AND\" \"NOT\"*".into())
        );
        assert_eq!(fts_query("   "), None);
        assert_eq!(fts_query("\" - :"), None);
    }

    #[test]
    fn enum_names_round_trip() {
        assert_eq!(enum_str(MeetingPlatform::GoogleMeet), "google_meet");
        assert_eq!(
            parse_enum::<MeetingKind>("customer_call").unwrap(),
            MeetingKind::CustomerCall
        );
        assert!(parse_enum::<MeetingKind>("nope").is_err());
    }
}
