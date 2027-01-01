-- SPDX-License-Identifier: GPL-3.0-or-later
-- The works authors send to the repository
-- (docs/specs/repository/academic-output.md, sections 4 and 5). What is written is one text
-- of JSON (`SentWork`): nobody searches it, and it is not in the catalog. The bytes stay in
-- the digital repository's storage, named by `object_hash`. A number is never given again.
CREATE TABLE IF NOT EXISTS submissions (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    patron_id     INTEGER NOT NULL REFERENCES patrons (id) ON DELETE CASCADE,
    -- The last three come with what the library decides (section 6).
    state         TEXT NOT NULL CHECK (state IN ('draft', 'waiting', 'withdrawn',
                                               'to_correct', 'approved', 'refused')),
    work          TEXT NOT NULL CHECK (json_valid(work)),
    changed_at    INTEGER NOT NULL,
    row_version   INTEGER NOT NULL DEFAULT 1,
    sent_on       TEXT CHECK (sent_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    declaration   TEXT CHECK (length(declaration) BETWEEN 1 AND 2000),
    declared_at   INTEGER,
    CHECK ((declaration IS NULL) = (declared_at IS NULL)),
    CHECK (state = 'draft' OR (sent_on IS NOT NULL AND declaration IS NOT NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS submissions_by_patron ON submissions (patron_id, changed_at);
CREATE INDEX IF NOT EXISTS submissions_by_state ON submissions (state, sent_on);

CREATE TABLE IF NOT EXISTS submission_files (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    submission_id INTEGER NOT NULL REFERENCES submissions (id) ON DELETE CASCADE,
    role          TEXT NOT NULL CHECK (role IN ('main', 'supplement')),
    name          TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    media_type    TEXT NOT NULL,
    object_hash   BLOB NOT NULL REFERENCES repo_objects (sha256) ON DELETE RESTRICT,
    added_at      INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS submission_files_of ON submission_files (submission_id);
CREATE INDEX IF NOT EXISTS submission_files_by_hash ON submission_files (object_hash);
CREATE UNIQUE INDEX IF NOT EXISTS submission_main_file ON submission_files (submission_id)
    WHERE role = 'main';
