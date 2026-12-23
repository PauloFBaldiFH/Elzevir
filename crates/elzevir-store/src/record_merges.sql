-- SPDX-License-Identifier: GPL-3.0-or-later
-- The merges of records and the register they enter (evolution roadmap item W3-04; ADR 0026,
-- decisions 8 to 10; docs/specs/catalog/record-merge.md, items 12 to 14). Every step can run
-- again.

-- Operations undone as a whole, by number: the register of W2-23
-- (ADR 0026, decision 10). It says nothing of a patron and holds no image.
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

-- Which record went into which.
CREATE TABLE IF NOT EXISTS record_merges (
    batch_id    INTEGER PRIMARY KEY REFERENCES operation_batches (id),
    -- The audit entry of the merge: that of the deletion of the absorbed record.
    audit_seq   INTEGER NOT NULL UNIQUE,
    -- 1 Hub, 2 Work, 3 Instance, as in `audit_entities`.
    entity_kind INTEGER NOT NULL CHECK (entity_kind BETWEEN 1 AND 3),
    absorbed_id INTEGER NOT NULL,
    kept_id     INTEGER NOT NULL CHECK (kept_id <> absorbed_id),
    -- 0 once undone.
    active      INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1)),
    -- The control number the absorbed record had: entries that name it lead to the kept one.
    number      TEXT,
    agency      TEXT NOT NULL DEFAULT '',
    -- What undoes it; empty once what the merge put in the bin was deleted for good.
    manifest    TEXT CHECK (json_valid(manifest))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS record_merges_by_absorbed
    ON record_merges (entity_kind, absorbed_id) WHERE active = 1;
CREATE INDEX IF NOT EXISTS record_merges_by_kept
    ON record_merges (entity_kind, kept_id) WHERE active = 1;
CREATE INDEX IF NOT EXISTS record_merges_by_number
    ON record_merges (number) WHERE active = 1 AND number IS NOT NULL;
