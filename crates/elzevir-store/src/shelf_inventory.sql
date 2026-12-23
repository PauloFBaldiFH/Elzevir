-- SPDX-License-Identifier: GPL-3.0-or-later
-- 275: the inventory sessions at the shelf and what was read in each
-- (docs/specs/catalog/inventory.md, section 6). `plan` is what the session counts, as its
-- command says it. No account or place is referenced: they may go, the session stays.
CREATE TABLE IF NOT EXISTS inventory_sessions (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    plan      TEXT NOT NULL,
    opened_at TEXT NOT NULL,
    opened_by INTEGER,
    closed_at TEXT,
    closed_by INTEGER
) STRICT;
-- `key` names the reading on the device that made it, so a reading sent again after the
-- network dropped is stored once. `in_place` says whether it counts as a neighbour for the
-- order of the next one; `problems` is the list the answer gave. `item_id` is history: it
-- keeps the number of a deleted Item, so one restored from the bin is still read.
CREATE TABLE IF NOT EXISTS inventory_readings (
    session_id INTEGER NOT NULL REFERENCES inventory_sessions (id) ON DELETE CASCADE,
    number     INTEGER NOT NULL,
    key        TEXT NOT NULL,
    barcode    TEXT NOT NULL,
    item_id    INTEGER,
    read_by    INTEGER,
    read_at    TEXT NOT NULL,
    in_place   INTEGER NOT NULL CHECK (in_place IN (0, 1)),
    problems   TEXT NOT NULL,
    PRIMARY KEY (session_id, number),
    UNIQUE (session_id, key)
) STRICT;
CREATE INDEX IF NOT EXISTS inventory_readings_by_item ON inventory_readings (item_id, session_id);
CREATE INDEX IF NOT EXISTS inventory_readings_by_barcode
    ON inventory_readings (session_id, barcode COLLATE NOCASE);
