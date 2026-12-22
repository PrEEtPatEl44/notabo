-- Who each transcript speaker is. `speaker` is the label on the meeting's
-- system-audio lines ('' when they have none), so lines that arrive later get
-- the name too.
CREATE TABLE meeting_speakers (
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    speaker    TEXT NOT NULL,
    person_id  TEXT NOT NULL REFERENCES people(id),
    PRIMARY KEY (meeting_id, speaker)
);
