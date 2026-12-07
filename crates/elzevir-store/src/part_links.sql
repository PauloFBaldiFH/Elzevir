-- SPDX-License-Identifier: GPL-3.0-or-later
-- 145: the parts a host names (`774`, docs/specs/catalog/parts-and-host.md, item 12). As
-- for host entries (migration 143), the description is a statement of the host's Instance
-- and these tables only index it. The records stored before this step get the parts of
-- their source records' `774` first.
--
-- The control numbers each part named by a host gives, in order.
CREATE TABLE part_keys (
    host_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    entry   INTEGER NOT NULL CHECK (entry >= 0),
    rank    INTEGER NOT NULL CHECK (rank >= 0),
    number  TEXT NOT NULL CHECK (number <> ''),
    agency  TEXT NOT NULL,
    PRIMARY KEY (host_id, entry, rank)
) STRICT, WITHOUT ROWID;
CREATE INDEX part_keys_by_number ON part_keys (number);
-- The Instance of this catalog each named part resolves to.
CREATE TABLE instance_parts (
    host_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    entry   INTEGER NOT NULL CHECK (entry >= 0),
    part_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    PRIMARY KEY (host_id, entry),
    CHECK (host_id <> part_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX instance_parts_by_part ON instance_parts (part_id);
