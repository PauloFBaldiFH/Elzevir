-- SPDX-License-Identifier: GPL-3.0-or-later
-- 142: parts and host (docs/specs/catalog/parts-and-host.md). A host entry is a statement
-- of the part's Instance; these tables only index it, and the writer rebuilds them from
-- the statements each time an Instance's statements are written.
--
-- The control number each Instance came with (`001` and `003`, item 7); the agency is
-- empty when the record had none.
CREATE TABLE control_numbers (
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    number      TEXT NOT NULL CHECK (number <> ''),
    agency      TEXT NOT NULL
) STRICT;
CREATE INDEX control_numbers_by_number ON control_numbers (number, agency);
-- The control numbers each host entry of a part names, in order (items 8 and 11).
CREATE TABLE host_keys (
    part_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    entry   INTEGER NOT NULL CHECK (entry >= 0),
    rank    INTEGER NOT NULL CHECK (rank >= 0),
    number  TEXT NOT NULL CHECK (number <> ''),
    agency  TEXT NOT NULL,
    PRIMARY KEY (part_id, entry, rank)
) STRICT, WITHOUT ROWID;
CREATE INDEX host_keys_by_number ON host_keys (number);
-- The host of this catalog each entry names, when exactly one record has its number.
CREATE TABLE instance_hosts (
    part_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    entry   INTEGER NOT NULL CHECK (entry >= 0),
    host_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    PRIMARY KEY (part_id, entry),
    CHECK (host_id <> part_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX instance_hosts_by_host ON instance_hosts (host_id);
