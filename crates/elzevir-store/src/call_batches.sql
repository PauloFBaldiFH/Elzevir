-- SPDX-License-Identifier: GPL-3.0-or-later
-- The batches that apply call numbers to many Items (CN-17; docs/specs/catalog/call-number.md,
-- section 43). Every step can run again.

-- Which batches of the register are of this kind, and by which rules the numbers came.
CREATE TABLE IF NOT EXISTS call_batches (
    batch_id INTEGER PRIMARY KEY REFERENCES operation_batches (id) ON DELETE CASCADE,
    rules    TEXT NOT NULL
) STRICT;

-- What the batch did to each Item it did not find already right.
CREATE TABLE IF NOT EXISTS call_batch_rows (
    batch_id INTEGER NOT NULL REFERENCES call_batches (batch_id) ON DELETE CASCADE,
    item_id  INTEGER NOT NULL,
    -- 0 changed, 1 given back, 2 left at the undoing, 3 left by the batch.
    state    INTEGER NOT NULL CHECK (state BETWEEN 0 AND 3),
    -- The number before, null when the Item had none.
    before   TEXT,
    after    TEXT NOT NULL,
    -- Why the Item was left, for state 3.
    obstacle TEXT,
    PRIMARY KEY (batch_id, item_id),
    CHECK ((state = 3) = (obstacle IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS call_batch_rows_by_item ON call_batch_rows (item_id);
