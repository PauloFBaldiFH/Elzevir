-- SPDX-License-Identifier: GPL-3.0-or-later
-- The sets offered for harvest and the records each one has or had (docs/specs/opac/
-- oai-pmh.md, items 11 to 11h). Run again, it adds only what is missing.
CREATE TABLE IF NOT EXISTS oai_sets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    spec        TEXT NOT NULL UNIQUE,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    -- The OPAC search that decides, as its address carries it.
    search      TEXT NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
-- A line stays when its record leaves the set, or the catalog, to tell it as deleted; so it
-- names the Instance without a reference.
CREATE TABLE IF NOT EXISTS oai_set_records (
    set_id      INTEGER NOT NULL REFERENCES oai_sets (id) ON DELETE CASCADE,
    instance_id INTEGER NOT NULL,
    -- 0 once it left.
    present     INTEGER NOT NULL CHECK (present IN (0, 1)),
    -- When it last entered or left, in UTC.
    changed_at  TEXT NOT NULL,
    PRIMARY KEY (set_id, instance_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS oai_set_records_by_instance ON oai_set_records (instance_id, set_id);
-- The last change the index had when a set last changed: an index with less than that is
-- being filled again, and says nothing of who left.
CREATE TABLE IF NOT EXISTS oai_sets_read (
    id     INTEGER PRIMARY KEY CHECK (id = 1),
    cursor INTEGER NOT NULL
) STRICT;
INSERT OR IGNORE INTO oai_sets_read (id, cursor) VALUES (1, 0);
