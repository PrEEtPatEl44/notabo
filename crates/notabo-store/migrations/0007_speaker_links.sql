-- Whose voice a numbered speaker turned out to be, by what the meeting app
-- showed: `same_as` is that person's label (notabo_core::name_label). The
-- lines keep their number, so a link that proves wrong can be taken back.
CREATE TABLE speaker_links (
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    speaker    TEXT NOT NULL,
    same_as    TEXT NOT NULL,
    PRIMARY KEY (meeting_id, speaker)
);
