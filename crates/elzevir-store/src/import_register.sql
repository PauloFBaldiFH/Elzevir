-- SPDX-License-Identifier: GPL-3.0-or-later
-- The number of each import of records, and what it did to the catalog (evolution roadmap
-- item W3-06; docs/specs/catalog/undoing-an-import.md, items 1 to 13). Every step can run
-- again.

-- Which batches of the register are imports, and where the records came from.
CREATE TABLE IF NOT EXISTS import_batches (
    batch_id  INTEGER PRIMARY KEY REFERENCES operation_batches (id) ON DELETE CASCADE,
    way       TEXT NOT NULL CHECK (way IN ('file', 'prepared', 'recipe', 'mixed')),
    name      TEXT CHECK (length(name) BETWEEN 1 AND 200),
    origin    TEXT,
    -- The prepared set and the selection whose pages the import writes, so that each page
    -- finds the number the first one took.
    staged    TEXT,
    selection TEXT,
    -- When what undoes it was thrown away, in Unix seconds.
    emptied_at INTEGER,
    CHECK ((staged IS NULL) = (selection IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS import_batches_by_pages
    ON import_batches (staged, selection) WHERE staged IS NOT NULL;

-- What the import did, by record: the record is its Instance.
CREATE TABLE IF NOT EXISTS import_batch_rows (
    batch_id        INTEGER NOT NULL REFERENCES import_batches (batch_id) ON DELETE CASCADE,
    instance_id     INTEGER NOT NULL,
    -- 2 Work, 3 Instance, 4 Item, as in `audit_entities`.
    entity_kind     INTEGER NOT NULL CHECK (entity_kind BETWEEN 2 AND 4),
    entity_id       INTEGER NOT NULL,
    -- Whether the import created it; otherwise it changed it.
    created         INTEGER NOT NULL CHECK (created IN (0, 1)),
    -- The last entry of the audit log of this import that wrote it.
    audit_seq       INTEGER NOT NULL,
    -- Of what the import changed, the images; none when it only noted the number the record
    -- has where it came from.
    before          TEXT CHECK (json_valid(before)),
    after           TEXT CHECK (json_valid(after)),
    -- Of an Instance it changed, the records it had been read from.
    source_before   BLOB,
    original_before BLOB,
    -- 0 as the import left it, 1 undone, 2 left at the undoing.
    state           INTEGER NOT NULL DEFAULT 0 CHECK (state BETWEEN 0 AND 2),
    -- Why it was left.
    obstacle        TEXT,
    PRIMARY KEY (batch_id, instance_id, entity_kind, entity_id),
    CHECK ((before IS NULL) = (after IS NULL)),
    CHECK (created = 0 OR before IS NULL)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS import_batch_rows_by_entity
    ON import_batch_rows (entity_kind, entity_id);
-- The undoing goes from the last record written to the first.
CREATE INDEX IF NOT EXISTS import_batch_rows_to_undo
    ON import_batch_rows (batch_id, audit_seq) WHERE state = 0;

-- What came along and is of no one record.
CREATE TABLE IF NOT EXISTS import_batch_made (
    batch_id INTEGER NOT NULL REFERENCES import_batches (batch_id) ON DELETE CASCADE,
    kind     TEXT NOT NULL
             CHECK (kind IN ('hub', 'agent', 'subject', 'term', 'sublocation', 'collection')),
    made_id  INTEGER NOT NULL,
    -- 0 as the import left it, 1 gone with the undoing, 2 left because something uses it.
    state    INTEGER NOT NULL DEFAULT 0 CHECK (state BETWEEN 0 AND 2),
    -- The entry of the audit log that took it away: a record that comes back from the bin
    -- does not take what has its number by then for it.
    gone_seq INTEGER,
    CHECK ((state = 1) = (gone_seq IS NOT NULL)),
    PRIMARY KEY (batch_id, kind, made_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS import_batch_made_gone
    ON import_batch_made (kind, made_id) WHERE gone_seq IS NOT NULL;

-- What the undoing asks of each record it takes away, without reading the whole table: which
-- statements name it, and the numbers it has where it came from.
CREATE INDEX IF NOT EXISTS statements_of_named
    ON statements (entity_kind, entity_id) WHERE entity_kind IS NOT NULL;
CREATE INDEX IF NOT EXISTS import_identities_by_instance ON import_identities (instance_id);
CREATE INDEX IF NOT EXISTS item_origins_by_item ON item_origins (item_id);
