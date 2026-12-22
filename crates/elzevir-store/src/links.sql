-- SPDX-License-Identifier: GPL-3.0-or-later
-- The numbers each linking entry of a Work or an Instance gives the other resource
-- (docs/specs/catalog/linking-entries.md, item 13). The entry is a statement; these tables
-- only index it, and the writer rebuilds the rows of an entity from its statements each
-- time they are written. What a number names is found when it is read.
--
-- `relationship` is what the entry says, so the records that name a popular one are listed
-- without reading their statements. `rule` 0 is a control number, with its agency; any other is a rule of `match_keys`.
CREATE TABLE IF NOT EXISTS work_link_keys (
    owner_id INTEGER NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    entry    INTEGER NOT NULL CHECK (entry >= 0),
    rank     INTEGER NOT NULL CHECK (rank >= 0),
    relationship TEXT NOT NULL CHECK (relationship <> ''),
    rule     INTEGER NOT NULL CHECK (rule >= 0),
    key      TEXT NOT NULL CHECK (key <> ''),
    agency   TEXT NOT NULL,
    PRIMARY KEY (owner_id, entry, rank)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS work_link_keys_by_key ON work_link_keys (key, rule);
CREATE TABLE IF NOT EXISTS instance_link_keys (
    owner_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    entry    INTEGER NOT NULL CHECK (entry >= 0),
    rank     INTEGER NOT NULL CHECK (rank >= 0),
    relationship TEXT NOT NULL CHECK (relationship <> ''),
    rule     INTEGER NOT NULL CHECK (rule >= 0),
    key      TEXT NOT NULL CHECK (key <> ''),
    agency   TEXT NOT NULL,
    PRIMARY KEY (owner_id, entry, rank)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS instance_link_keys_by_key ON instance_link_keys (key, rule);
