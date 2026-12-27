-- SPDX-License-Identifier: GPL-3.0-or-later
-- Migration 472: batches of requests between libraries
-- (docs/specs/circulation/interlibrary-loan.md, section 13). The batch of a request is the
-- column `interlibrary_requests.batch_id`, added by `circulation_columns::add_batch_column`.
-- AUTOINCREMENT: the History of a deleted batch is never that of another.
CREATE TABLE IF NOT EXISTS interlibrary_batches (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    branch_id   INTEGER NOT NULL REFERENCES branches(id),
    note        TEXT NOT NULL DEFAULT '' CHECK (length(note) <= 1000),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX IF NOT EXISTS interlibrary_batches_by_branch ON interlibrary_batches(branch_id);
