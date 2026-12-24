-- How posting the consent message in a note's call went last: whether it got
-- there and, if not, why. Never the message itself, or who was in the call.
CREATE TABLE consent_posts (
    meeting_id TEXT PRIMARY KEY REFERENCES meetings(id) ON DELETE CASCADE,
    app        TEXT NOT NULL,
    posted     INTEGER NOT NULL,
    reason     TEXT,
    at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
