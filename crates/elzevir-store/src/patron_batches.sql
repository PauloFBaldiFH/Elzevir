-- SPDX-License-Identifier: GPL-3.0-or-later
-- The patrons of a batch (docs/specs/circulation/patron-batches.md; ADR 0026, decision 10).
-- The batch itself is a row of `operation_batches`, which the merges of records made
-- (`record_merges.sql`) and which holds no patron data: the values before and after are
-- here. `state` is 0 changed, 1 given back, 2 left since it had changed.
CREATE TABLE IF NOT EXISTS patron_batch_rows (
    batch_id  INTEGER NOT NULL REFERENCES operation_batches (id) ON DELETE CASCADE,
    patron_id INTEGER NOT NULL REFERENCES patrons (id),
    before    TEXT NOT NULL,
    after     TEXT NOT NULL,
    state     INTEGER NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
    PRIMARY KEY (batch_id, patron_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS patron_batch_rows_by_patron ON patron_batch_rows (patron_id);
