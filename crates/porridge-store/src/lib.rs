//! Local SQLite store. Everything the app knows lives here, and the MCP server
//! and chat retrieval read from the same file.

use porridge_core::{Channel, Meeting, MeetingId, TranscriptSegment};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const SCHEMA: &str = include_str!("schema.sql");

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid stored value: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    conn: Connection,
}

/// A full-text search hit.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub meeting_id: MeetingId,
    pub field: String,
    pub snippet: String,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn insert_meeting(&self, m: &Meeting) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meetings (id, title, started_at, ended_at, calendar_event_id, template_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                m.id.to_string(),
                m.title,
                m.started_at.to_rfc3339(),
                m.ended_at.map(|t| t.to_rfc3339()),
                m.calendar_event_id,
                m.template_id,
            ],
        )?;
        self.index(m.id, "title", &m.title)
    }

    pub fn meeting_title(&self, id: MeetingId) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT title FROM meetings WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Stores a final transcript segment and indexes its text.
    pub fn append_segment(&self, s: &TranscriptSegment) -> Result<()> {
        if !s.is_final {
            return Err(StoreError::Invalid(
                "interim segments are not stored".into(),
            ));
        }
        let channel = match s.channel {
            Channel::Mic => "mic",
            Channel::System => "system",
        };
        self.conn.execute(
            "INSERT INTO transcript_segments (meeting_id, channel, speaker, start_ms, end_ms, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                s.meeting_id.to_string(),
                channel,
                s.speaker,
                s.start_ms as i64,
                s.end_ms as i64,
                s.text
            ],
        )?;
        self.index(s.meeting_id, "transcript", &s.text)
    }

    pub fn transcript(&self, id: MeetingId) -> Result<Vec<(Channel, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT channel, text FROM transcript_segments WHERE meeting_id = ?1 ORDER BY start_ms",
        )?;
        let rows = stmt.query_map([id.to_string()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (channel, text) = row?;
            let channel = match channel.as_str() {
                "mic" => Channel::Mic,
                "system" => Channel::System,
                other => return Err(StoreError::Invalid(format!("channel {other}"))),
            };
            Ok((channel, text))
        })
        .collect()
    }

    /// Full-text search across titles, notes and transcripts.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let mut stmt = self.conn.prepare(
            "SELECT meeting_id, field, snippet(search_index, 2, '[', ']', '…', 12)
             FROM search_index WHERE search_index MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![query, limit as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (id, field, snippet) = row?;
            let meeting_id = id
                .parse()
                .map_err(|_| StoreError::Invalid(format!("meeting id {id}")))?;
            Ok(SearchHit {
                meeting_id,
                field,
                snippet,
            })
        })
        .collect()
    }

    fn index(&self, id: MeetingId, field: &str, body: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO search_index (meeting_id, field, body) VALUES (?1, ?2, ?3)",
            params![id.to_string(), field, body],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    fn meeting(title: &str) -> Meeting {
        Meeting {
            id: Uuid::now_v7(),
            title: title.into(),
            started_at: Utc::now(),
            ended_at: None,
            platform: None,
            kind: None,
            calendar_event_id: None,
            template_id: None,
        }
    }

    fn segment(id: MeetingId, channel: Channel, at: u64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            meeting_id: id,
            channel,
            speaker: None,
            person_id: None,
            start_ms: at,
            end_ms: at + 1000,
            text: text.into(),
            is_final: true,
        }
    }

    #[test]
    fn stores_and_searches_transcript() {
        let store = Store::open_in_memory().unwrap();
        let m = meeting("Acme renewal");
        store.insert_meeting(&m).unwrap();
        store
            .append_segment(&segment(
                m.id,
                Channel::System,
                2000,
                "Pricing looks too high",
            ))
            .unwrap();
        store
            .append_segment(&segment(m.id, Channel::Mic, 0, "Thanks for joining"))
            .unwrap();

        let transcript = store.transcript(m.id).unwrap();
        assert_eq!(transcript[0], (Channel::Mic, "Thanks for joining".into()));
        assert_eq!(transcript.len(), 2);

        let hits = store.search("pricing", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].meeting_id, m.id);
        assert_eq!(hits[0].field, "transcript");
        assert_eq!(
            store.meeting_title(m.id).unwrap().as_deref(),
            Some("Acme renewal")
        );
    }

    #[test]
    fn rejects_interim_segments() {
        let store = Store::open_in_memory().unwrap();
        let m = meeting("x");
        store.insert_meeting(&m).unwrap();
        let mut s = segment(m.id, Channel::Mic, 0, "partial");
        s.is_final = false;
        assert!(store.append_segment(&s).is_err());
    }
}
