-- Migration 1: initial schema.
-- Migrations run in order inside one transaction each; PRAGMA user_version
-- records the last one applied. Never edit a released migration: add a new one.
CREATE TABLE meetings (
    id                TEXT PRIMARY KEY,
    title             TEXT NOT NULL,
    started_at        TEXT NOT NULL,
    ended_at          TEXT,
    platform          TEXT,
    kind              TEXT,
    calendar_event_id TEXT,
    template_id       TEXT,
    raw_notes         TEXT NOT NULL DEFAULT '',
    enhanced_notes    TEXT,            -- JSON array of NoteBlock
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    deleted_at        TEXT             -- set = in the trash
);
CREATE INDEX meetings_by_start ON meetings(deleted_at, started_at);

CREATE TABLE people (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL,
    email          TEXT UNIQUE,
    company_domain TEXT
);

CREATE TABLE transcript_segments (
    id          INTEGER PRIMARY KEY,
    meeting_id  TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    channel     TEXT NOT NULL CHECK (channel IN ('mic', 'system')),
    speaker     TEXT,
    person_id   TEXT REFERENCES people(id),
    start_ms    INTEGER NOT NULL,
    end_ms      INTEGER NOT NULL,
    text        TEXT NOT NULL
);
CREATE INDEX transcript_by_meeting ON transcript_segments(meeting_id, start_ms);

CREATE TABLE meeting_attendees (
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    person_id  TEXT NOT NULL REFERENCES people(id),
    PRIMARY KEY (meeting_id, person_id)
);

CREATE TABLE templates (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    instructions TEXT NOT NULL,
    built_in     INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE recipes (
    id            TEXT PRIMARY KEY,
    slash_command TEXT NOT NULL UNIQUE,
    name          TEXT NOT NULL,
    prompt        TEXT NOT NULL,
    scope         TEXT NOT NULL CHECK (scope IN ('single_meeting', 'multi_meeting')),
    built_in      INTEGER NOT NULL DEFAULT 0
);

-- Full-text search across titles, notes and transcript text. Title and note
-- rows are replaced on edit; transcript rows are appended per segment.
CREATE VIRTUAL TABLE search_index USING fts5(
    meeting_id UNINDEXED,
    field,
    body,
    tokenize = 'porter unicode61'
);
