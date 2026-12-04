-- SPDX-License-Identifier: GPL-3.0-or-later
-- 93: message preferences (docs/specs/circulation/message-preferences.md, items 1 to 8).
-- The preferences take the hold, checkout and check-in messages and their transports, so
-- the table is rebuilt; the rows kept so far meant an e-mail. A category's hold notice
-- becomes the category's hold preference by e-mail, copied to each patron of the
-- category, and its table is emptied (item 8).
CREATE TABLE due_notice_preferences_new (
    patron_id   INTEGER REFERENCES patrons (id),
    category_id INTEGER REFERENCES patron_categories (id),
    kind        TEXT NOT NULL
                CHECK (kind IN ('ADVANCE', 'DUE', 'RENEWAL', 'HOLD', 'CHECKOUT', 'CHECKIN')),
    days        INTEGER CHECK (days BETWEEN 1 AND 30),
    digest      INTEGER NOT NULL CHECK (digest IN (0, 1)),
    email       INTEGER NOT NULL DEFAULT 1 CHECK (email IN (0, 1)),
    sms         INTEGER NOT NULL DEFAULT 0 CHECK (sms IN (0, 1)),
    CHECK ((patron_id IS NULL) <> (category_id IS NULL)),
    CHECK ((kind = 'ADVANCE') = (days IS NOT NULL)),
    CHECK (email = 1 OR sms = 1),
    CHECK (kind NOT IN ('CHECKOUT', 'CHECKIN') OR digest = 0)
) STRICT;
INSERT INTO due_notice_preferences_new (patron_id, category_id, kind, days, digest)
    SELECT patron_id, category_id, kind, days, digest FROM due_notice_preferences;
INSERT INTO due_notice_preferences_new (category_id, kind, digest)
    SELECT category_id, 'HOLD', 0 FROM hold_notice_preferences WHERE email = 1 OR print = 1;
INSERT INTO due_notice_preferences_new (patron_id, kind, digest)
    SELECT p.id, 'HOLD', 0 FROM patrons p
    JOIN hold_notice_preferences h ON h.category_id = p.category_id
    WHERE h.email = 1 OR h.print = 1;
DELETE FROM hold_notice_preferences;
DROP TABLE due_notice_preferences;
ALTER TABLE due_notice_preferences_new RENAME TO due_notice_preferences;
CREATE UNIQUE INDEX due_notice_preferences_once
    ON due_notice_preferences (coalesce(patron_id, 0), coalesce(category_id, 0), kind);
