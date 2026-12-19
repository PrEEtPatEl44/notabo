-- Chat with a meeting: the conversation is kept per meeting.
CREATE TABLE chat_messages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    meeting_id  TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content     TEXT NOT NULL,
    -- {"3": [start_ms, end_ms]}: where each [T3] in an answer points, pinned
    -- when it was written (live transcripts renumber as lines arrive).
    cites       TEXT NOT NULL DEFAULT '{}',
    created_at  TEXT NOT NULL
);
CREATE INDEX chat_messages_meeting ON chat_messages(meeting_id, id);
