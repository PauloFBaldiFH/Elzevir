-- SPDX-License-Identifier: GPL-3.0-or-later
-- 246: operations over many entities, by number (docs/specs/circulation/patron-batches.md;
-- ADR 0026, decision 10). `operation_batches` holds no patron data and no catalog image:
-- the values before and after of a patron batch are in `patron_batch_rows`. Moments are
-- seconds. `change` is the change as JSON; `state` is 0 changed, 1 given back, 2 left since
-- it had changed.
CREATE TABLE IF NOT EXISTS operation_batches (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    domain      TEXT NOT NULL CHECK (domain IN ('patrons', 'records', 'items', 'imports')),
    change      TEXT NOT NULL CHECK (json_valid(change)),
    author_id   INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    started_at  INTEGER NOT NULL,
    finished_at INTEGER,
    asked       INTEGER NOT NULL CHECK (asked > 0),
    changed     INTEGER NOT NULL DEFAULT 0 CHECK (changed >= 0),
    undone_at   INTEGER,
    undone_by   INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    CHECK (undone_by IS NULL OR undone_at IS NOT NULL)
) STRICT;
CREATE TABLE IF NOT EXISTS patron_batch_rows (
    batch_id  INTEGER NOT NULL REFERENCES operation_batches (id) ON DELETE CASCADE,
    patron_id INTEGER NOT NULL REFERENCES patrons (id),
    before    TEXT NOT NULL,
    after     TEXT NOT NULL,
    state     INTEGER NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
    PRIMARY KEY (batch_id, patron_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS patron_batch_rows_by_patron ON patron_batch_rows (patron_id);
