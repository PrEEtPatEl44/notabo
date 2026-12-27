-- The calendar event a note is about, as it was last seen: the calendar itself
-- is only kept for a month and forgotten when it's disconnected. `details` is
-- JSON (notabo_core::event::Event); empty if the user said the note isn't about
-- an event. `by_hand`: the user chose, so it's never matched automatically.
CREATE TABLE meeting_events (
    meeting_id TEXT PRIMARY KEY REFERENCES meetings(id) ON DELETE CASCADE,
    details    TEXT,
    by_hand    INTEGER NOT NULL DEFAULT 0
);
