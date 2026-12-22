-- SPDX-License-Identifier: GPL-3.0-or-later
-- 268 (schema.rs, `PATRON_CHOICES_VERSION`): a patron may also be restricted because a notice failed
-- (docs/specs/circulation/notices.md, items 17a to 17e), so the table is rebuilt with the
-- wider check. Nothing points at its rows. The kind's name is Koha's
-- (`borrower_debarments.type`).
CREATE TABLE patron_restrictions_new (
    id         INTEGER PRIMARY KEY,
    patron_id  INTEGER NOT NULL REFERENCES patrons (id),
    kind       TEXT NOT NULL
               CHECK (kind IN ('SUSPENSION', 'OVERDUES', 'NOTICE_FAILURE_SUSPENSION')),
    expires    TEXT,
    created_at TEXT NOT NULL
);
INSERT INTO patron_restrictions_new (id, patron_id, kind, expires, created_at)
SELECT id, patron_id, kind, expires, created_at FROM patron_restrictions;
DROP TABLE patron_restrictions;
ALTER TABLE patron_restrictions_new RENAME TO patron_restrictions;
CREATE UNIQUE INDEX patron_restrictions_one_per_kind
    ON patron_restrictions (patron_id, kind);
