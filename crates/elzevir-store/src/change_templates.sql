-- SPDX-License-Identifier: GPL-3.0-or-later
-- Templates of changes of many records, and batches whose images can go
-- (docs/specs/catalog/record-batches.md, items 42 to 50). Every step can run again.

-- A change kept under a name. Written only by `catalog.change_template`.
CREATE TABLE IF NOT EXISTS change_templates (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    change      TEXT NOT NULL CHECK (json_valid(change)),
    author_id   INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    saved_at    INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;

-- `record_batch_rows` again, for a record the batch changed to stay without its images.
DROP TABLE IF EXISTS record_batch_rows_new;
CREATE TABLE record_batch_rows_new (
    batch_id  INTEGER NOT NULL REFERENCES record_batches (batch_id) ON DELETE CASCADE,
    entity_id INTEGER NOT NULL,
    -- 0 changed, 1 given back, 2 left at the undoing, 3 left by the change.
    state     INTEGER NOT NULL CHECK (state BETWEEN 0 AND 3),
    -- The image before and after, of the property alone; of a record the batch changed,
    -- while the batch keeps them.
    before    TEXT CHECK (json_valid(before)),
    after     TEXT CHECK (json_valid(after)),
    -- Why the record was left, or what did not go back whole.
    obstacle  TEXT,
    PRIMARY KEY (batch_id, entity_id),
    CHECK ((before IS NULL) = (after IS NULL)),
    CHECK (state <> 3 OR (before IS NULL AND obstacle IS NOT NULL))
) STRICT, WITHOUT ROWID;
INSERT INTO record_batch_rows_new (batch_id, entity_id, state, before, after, obstacle)
    SELECT batch_id, entity_id, state, before, after, obstacle FROM record_batch_rows;
DROP TABLE record_batch_rows;
ALTER TABLE record_batch_rows_new RENAME TO record_batch_rows;
CREATE INDEX record_batch_rows_by_entity ON record_batch_rows (entity_id);
