-- Chats about all meetings, kept so they can be opened again.
CREATE TABLE library_chats (
    id          TEXT PRIMARY KEY,
    -- The first question, as asked.
    title       TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE INDEX library_chats_updated ON library_chats(updated_at);

-- A question and its answer. One that failed isn't kept.
CREATE TABLE library_exchanges (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    chat_id     TEXT NOT NULL REFERENCES library_chats(id) ON DELETE CASCADE,
    question    TEXT NOT NULL,
    -- Shown instead of the question (a recipe run: "/weekly-recap").
    label       TEXT,
    answer      TEXT NOT NULL,
    -- {"3": {meeting_id, title, span}}: where each [T3] in the answer points.
    cites       TEXT NOT NULL,
    -- [{id, title}]: the meetings it was answered from.
    meetings    TEXT NOT NULL
);
CREATE INDEX library_exchanges_chat ON library_exchanges(chat_id, id);
