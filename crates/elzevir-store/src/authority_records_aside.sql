-- SPDX-License-Identifier: GPL-3.0-or-later
-- The authority records that a merge set aside (docs/specs/catalog/authority-merge.md, items
-- 70 to 76): what each says, whole, and the record that stands for it.
CREATE TABLE IF NOT EXISTS authority_records_aside (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    origin      TEXT NOT NULL,
    agency      TEXT NOT NULL,
    external_id TEXT NOT NULL,
    projection  TEXT NOT NULL,
    -- The record it went into.
    kept        INTEGER NOT NULL REFERENCES authority_nodes (id),
    content     TEXT NOT NULL CHECK (json_valid(content)),
    UNIQUE (origin, agency, external_id)
) STRICT;
CREATE INDEX IF NOT EXISTS authority_record_aside_kept ON authority_records_aside (kept);

-- Every key that names an authority record, with the record it names now.
CREATE VIEW IF NOT EXISTS authority_record_keys AS
    SELECT origin, agency, external_id, id AS node, projection, 0 AS aside FROM authority_nodes
    UNION ALL
    SELECT origin, agency, external_id, kept, projection, 1 FROM authority_records_aside;
