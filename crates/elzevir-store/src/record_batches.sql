-- SPDX-License-Identifier: GPL-3.0-or-later
-- The batches that change one property in many records (evolution roadmap item W3-05;
-- docs/specs/catalog/record-batches.md, items 1 and 22). Every step can run again.

-- Which batches of the register are of this kind: a merge of records is in the same domain.
CREATE TABLE IF NOT EXISTS record_batches (
    batch_id    INTEGER PRIMARY KEY REFERENCES operation_batches (id) ON DELETE CASCADE,
    -- 2 Work, 3 Instance, as in `audit_entities`.
    entity_kind INTEGER NOT NULL CHECK (entity_kind IN (2, 3))
) STRICT;

-- What the batch did to each record it did not find already right.
CREATE TABLE IF NOT EXISTS record_batch_rows (
    batch_id  INTEGER NOT NULL REFERENCES record_batches (batch_id) ON DELETE CASCADE,
    entity_id INTEGER NOT NULL,
    -- 0 changed, 1 given back, 2 left at the undoing, 3 left by the change.
    state     INTEGER NOT NULL CHECK (state BETWEEN 0 AND 3),
    -- The image before and after, of the property alone; of a record the batch changed.
    before    TEXT CHECK (json_valid(before)),
    after     TEXT CHECK (json_valid(after)),
    -- Why the record was left, for state 3.
    obstacle  TEXT,
    PRIMARY KEY (batch_id, entity_id),
    CHECK ((state = 3) = (before IS NULL AND after IS NULL AND obstacle IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS record_batch_rows_by_entity ON record_batch_rows (entity_id);
