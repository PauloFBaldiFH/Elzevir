-- SPDX-License-Identifier: GPL-3.0-or-later
-- 170: deleted Instances (docs/specs/catalog/item-batches.md, items 31 and 32). An
-- Instance deleted with the last of its Items moves to `deleted_instances` with its title,
-- its Work, its MARC record as exported, and when and by whom (Koha: `deletedbiblio` and
-- `deletedbiblio_metadata`). The ended holds keep an Instance's number once it is gone, as
-- Koha's `old_reserves.deleted_biblionumber` does, so they no longer refer to `instances`.
-- The store gives a new Instance a number above every deleted one, and a new Work a
-- number above every deleted Instance's Work, so a number in the history is never given
-- again. Every step can run again.
CREATE TABLE IF NOT EXISTS deleted_instances (
    id         INTEGER PRIMARY KEY,
    work_id    INTEGER NOT NULL,
    title      TEXT NOT NULL,
    -- The record as the MARC export writes it, as MARCXML, so it can be read back.
    marcxml    TEXT NOT NULL,
    deleted_at TEXT NOT NULL,
    -- No reference: the staff account may go, the record of the deletion stays.
    deleted_by INTEGER
) STRICT;

CREATE TABLE ended_holds_new (
    id                  INTEGER PRIMARY KEY,
    patron_id           INTEGER REFERENCES patrons (id),
    instance_id         INTEGER NOT NULL,
    item_id             INTEGER,
    pickup_id           INTEGER NOT NULL REFERENCES branches (id),
    placed_on           TEXT NOT NULL,
    ended_at            TEXT NOT NULL,
    outcome             TEXT NOT NULL CHECK (outcome IN ('CANCELLED', 'FILLED')),
    cancellation_reason TEXT
);
INSERT INTO ended_holds_new (id, patron_id, instance_id, item_id, pickup_id, placed_on,
                             ended_at, outcome, cancellation_reason)
SELECT id, patron_id, instance_id, item_id, pickup_id, placed_on, ended_at, outcome,
       cancellation_reason
FROM ended_holds;
DROP TABLE ended_holds;
ALTER TABLE ended_holds_new RENAME TO ended_holds;
CREATE INDEX ended_holds_by_patron ON ended_holds (patron_id, ended_at);
