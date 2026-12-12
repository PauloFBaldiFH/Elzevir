-- SPDX-License-Identifier: GPL-3.0-or-later
-- 176: the message "new serial issue" (docs/specs/serials/history-and-alerts.md, item 28).
-- The preferences take the kind `SERIAL`, so the table is rebuilt. Koha e-mails the alert
-- of a new issue to every reader who asked for it, without a messaging preference, so
-- every patron and every category starts with that message by e-mail; a patron may turn
-- it off. Owners that have the message already keep theirs, so the migration may run
-- again on a schema that tests rewind.
CREATE TABLE due_notice_preferences_new (
    patron_id   INTEGER REFERENCES patrons (id),
    category_id INTEGER REFERENCES patron_categories (id),
    kind        TEXT NOT NULL
                CHECK (kind IN ('ADVANCE', 'DUE', 'RENEWAL', 'HOLD', 'CHECKOUT', 'CHECKIN',
                                'SUGGESTION', 'SERIAL')),
    days        INTEGER CHECK (days BETWEEN 1 AND 30),
    digest      INTEGER NOT NULL CHECK (digest IN (0, 1)),
    email       INTEGER NOT NULL DEFAULT 1 CHECK (email IN (0, 1)),
    sms         INTEGER NOT NULL DEFAULT 0 CHECK (sms IN (0, 1)),
    CHECK ((patron_id IS NULL) <> (category_id IS NULL)),
    CHECK ((kind = 'ADVANCE') = (days IS NOT NULL)),
    CHECK (email = 1 OR sms = 1),
    CHECK (kind NOT IN ('CHECKOUT', 'CHECKIN', 'SUGGESTION', 'SERIAL') OR digest = 0)
) STRICT;
INSERT INTO due_notice_preferences_new
    SELECT patron_id, category_id, kind, days, digest, email, sms FROM due_notice_preferences;
INSERT INTO due_notice_preferences_new (category_id, kind, digest)
    SELECT id, 'SERIAL', 0 FROM patron_categories
    WHERE id NOT IN (SELECT category_id FROM due_notice_preferences
                     WHERE kind = 'SERIAL' AND category_id IS NOT NULL);
INSERT INTO due_notice_preferences_new (patron_id, kind, digest)
    SELECT id, 'SERIAL', 0 FROM patrons
    WHERE anonymized_at IS NULL
      AND id NOT IN (SELECT patron_id FROM due_notice_preferences
                     WHERE kind = 'SERIAL' AND patron_id IS NOT NULL);
DROP TABLE due_notice_preferences;
ALTER TABLE due_notice_preferences_new RENAME TO due_notice_preferences;
CREATE UNIQUE INDEX due_notice_preferences_once
    ON due_notice_preferences (coalesce(patron_id, 0), coalesce(category_id, 0), kind);
