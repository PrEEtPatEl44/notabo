-- Whether the user edited the enhanced notes since they were generated,
-- so regenerating can warn before overwriting their edits.
ALTER TABLE meetings ADD COLUMN enhanced_edited INTEGER NOT NULL DEFAULT 0;
