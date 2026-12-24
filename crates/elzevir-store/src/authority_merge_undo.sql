-- SPDX-License-Identifier: GPL-3.0-or-later
-- What undoes a merge of two agents or two subjects (evolution roadmap item W3-04; ADR 0026,
-- level 3; docs/specs/catalog/authority-merge.md, items 55 to 64). A merge made before this
-- table kept nothing. Every step can run again.
CREATE TABLE IF NOT EXISTS authority_merge_undo (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id    INTEGER NOT NULL REFERENCES operation_batches (id),
    -- The audit entry: a linking merges up to 1,000 pairs in one.
    audit_seq   INTEGER NOT NULL,
    class       TEXT NOT NULL CHECK (class IN ('agent', 'subject')),
    removed     INTEGER NOT NULL,
    kept        INTEGER NOT NULL CHECK (kept <> removed),
    -- What undoes it; empty once undone, or once the authority kept was deleted.
    manifest    TEXT CHECK (json_valid(manifest)),
    -- Once undone, the number the authority removed has since.
    returned_as INTEGER,
    CHECK (manifest IS NULL OR returned_as IS NULL),
    UNIQUE (audit_seq, class, removed)
) STRICT;
CREATE INDEX IF NOT EXISTS authority_merge_undo_by_kept
    ON authority_merge_undo (class, kept) WHERE manifest IS NOT NULL;
CREATE INDEX IF NOT EXISTS authority_merge_undo_by_removed
    ON authority_merge_undo (class, removed);

-- The links of each Work the merge changed, before and after it.
CREATE TABLE IF NOT EXISTS authority_merge_works (
    merge_id INTEGER NOT NULL REFERENCES authority_merge_undo (id),
    work_id  INTEGER NOT NULL,
    before   TEXT NOT NULL CHECK (json_valid(before)),
    after    TEXT NOT NULL CHECK (json_valid(after)),
    PRIMARY KEY (merge_id, work_id)
) STRICT, WITHOUT ROWID;
