-- The captions and transcripts of recordings (docs/specs/repository/deposit.md, "Audio and
-- video on the record"). A file is the text of one recording at most.
CREATE TABLE IF NOT EXISTS repo_file_texts (
    file_id      BLOB PRIMARY KEY REFERENCES repo_files(id) ON DELETE CASCADE,
    recording_id BLOB NOT NULL REFERENCES repo_files(id) ON DELETE CASCADE,
    kind         TEXT NOT NULL CHECK (kind IN ('captions', 'transcript')),
    CHECK (file_id != recording_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS repo_file_texts_by_recording ON repo_file_texts (recording_id);
