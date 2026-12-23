-- SPDX-License-Identifier: GPL-3.0-or-later
-- Restrictions placed by the staff, beside the ones the rules make
-- (docs/specs/circulation/suspension.md, items 14 to 21; evolution roadmap item W2-11).
-- One table keeps one rule of who may borrow. A patron still has at most one restriction of
-- each rule, and as many of the staff's as they place.
--
-- `type_name` is the name the type had then, so the register may drop a type; `staff_id`
-- is the account that placed it, without a reference, as on the account lines.
CREATE TABLE IF NOT EXISTS restriction_types (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

DROP TABLE IF EXISTS patron_restrictions_new;
CREATE TABLE patron_restrictions_new (
    id          INTEGER PRIMARY KEY,
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    kind        TEXT NOT NULL CHECK (kind IN ('SUSPENSION', 'OVERDUES', 'MANUAL')),
    expires     TEXT,
    created_at  TEXT NOT NULL,
    type_name   TEXT,
    reason      TEXT,
    patron_text TEXT,
    staff_id    INTEGER,
    CHECK (kind = 'MANUAL'
           OR (type_name IS NULL AND reason IS NULL AND patron_text IS NULL AND staff_id IS NULL))
);
INSERT INTO patron_restrictions_new (id, patron_id, kind, expires, created_at)
    SELECT id, patron_id, kind, expires, created_at FROM patron_restrictions;
DROP TABLE patron_restrictions;
ALTER TABLE patron_restrictions_new RENAME TO patron_restrictions;
CREATE UNIQUE INDEX patron_restrictions_one_per_rule
    ON patron_restrictions (patron_id, kind) WHERE kind <> 'MANUAL';
CREATE INDEX patron_restrictions_by_patron ON patron_restrictions (patron_id);
