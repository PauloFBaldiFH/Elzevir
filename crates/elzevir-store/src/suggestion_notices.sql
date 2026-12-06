-- SPDX-License-Identifier: GPL-3.0-or-later
-- 127: the message "purchase suggestion" (docs/specs/acquisitions/suggestions.md, item 24).
-- The preferences take the kind `SUGGESTION`, so the table is rebuilt. Koha sends the
-- suggestion letters by e-mail to every reader without asking, so every patron and every
-- category starts with that message by e-mail; a patron may turn it off.
CREATE TABLE due_notice_preferences_new (
    patron_id   INTEGER REFERENCES patrons (id),
    category_id INTEGER REFERENCES patron_categories (id),
    kind        TEXT NOT NULL
                CHECK (kind IN ('ADVANCE', 'DUE', 'RENEWAL', 'HOLD', 'CHECKOUT', 'CHECKIN',
                                'SUGGESTION')),
    days        INTEGER CHECK (days BETWEEN 1 AND 30),
    digest      INTEGER NOT NULL CHECK (digest IN (0, 1)),
    email       INTEGER NOT NULL DEFAULT 1 CHECK (email IN (0, 1)),
    sms         INTEGER NOT NULL DEFAULT 0 CHECK (sms IN (0, 1)),
    CHECK ((patron_id IS NULL) <> (category_id IS NULL)),
    CHECK ((kind = 'ADVANCE') = (days IS NOT NULL)),
    CHECK (email = 1 OR sms = 1),
    CHECK (kind NOT IN ('CHECKOUT', 'CHECKIN', 'SUGGESTION') OR digest = 0)
) STRICT;
INSERT INTO due_notice_preferences_new
    SELECT patron_id, category_id, kind, days, digest, email, sms FROM due_notice_preferences;
INSERT INTO due_notice_preferences_new (category_id, kind, digest)
    SELECT id, 'SUGGESTION', 0 FROM patron_categories;
INSERT INTO due_notice_preferences_new (patron_id, kind, digest)
    SELECT id, 'SUGGESTION', 0 FROM patrons WHERE anonymized_at IS NULL;
DROP TABLE due_notice_preferences;
ALTER TABLE due_notice_preferences_new RENAME TO due_notice_preferences;
CREATE UNIQUE INDEX due_notice_preferences_once
    ON due_notice_preferences (coalesce(patron_id, 0), coalesce(category_id, 0), kind);
