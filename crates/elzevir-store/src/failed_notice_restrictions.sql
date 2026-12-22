-- SPDX-License-Identifier: GPL-3.0-or-later
-- 270 (schema.rs, `PATRON_CHOICES_VERSION`): a patron may also be restricted because a notice failed
-- (docs/specs/circulation/notices.md, items 17a to 17e), so the table is rebuilt with the
-- wider check and everything else of `manual_restrictions.sql`. Nothing points at its rows.
-- The kind's name is Koha's (`borrower_debarments.type`).
DROP TABLE IF EXISTS patron_restrictions_new;
CREATE TABLE patron_restrictions_new (
    id          INTEGER PRIMARY KEY,
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    kind        TEXT NOT NULL CHECK (
        kind IN ('SUSPENSION', 'OVERDUES', 'NOTICE_FAILURE_SUSPENSION', 'MANUAL')),
    expires     TEXT,
    created_at  TEXT NOT NULL,
    type_name   TEXT,
    reason      TEXT,
    patron_text TEXT,
    staff_id    INTEGER,
    CHECK (kind = 'MANUAL'
           OR (type_name IS NULL AND reason IS NULL AND patron_text IS NULL AND staff_id IS NULL))
);
INSERT INTO patron_restrictions_new
       (id, patron_id, kind, expires, created_at, type_name, reason, patron_text, staff_id)
SELECT id, patron_id, kind, expires, created_at, type_name, reason, patron_text, staff_id
  FROM patron_restrictions;
DROP TABLE patron_restrictions;
ALTER TABLE patron_restrictions_new RENAME TO patron_restrictions;
CREATE UNIQUE INDEX patron_restrictions_one_per_rule
    ON patron_restrictions (patron_id, kind) WHERE kind <> 'MANUAL';
CREATE INDEX patron_restrictions_by_patron ON patron_restrictions (patron_id);
