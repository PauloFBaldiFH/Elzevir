-- SPDX-License-Identifier: GPL-3.0-or-later
-- 236: the notice that an enrolment is about to end
-- (docs/specs/circulation/expiry-notices.md). Notices, texts, short texts and preferences
-- take the kind `MEMBERSHIP_EXPIRY`, so the four are rebuilt; the notice keeps the last day
-- of the enrolment it was queued with. The rebuild also takes the kinds the next items of
-- the roadmap queue, so that the tables are rebuilt once: the reminder and the cancellation
-- of a hold (W2-22, W2-25), the welcome, password, payment and write-off notices (W2-25),
-- and a message the staff write to one patron (W2-24), which has no text of its own to change.
-- It runs with foreign keys off (schema.rs, `NOTICE_REBUILDS`): the notices' Items,
-- suggestions and serial issues point at `notices`.
CREATE TABLE notices_new (
    id         INTEGER PRIMARY KEY,
    patron_id  INTEGER NOT NULL REFERENCES patrons (id),
    kind       TEXT NOT NULL
               CHECK (kind IN ('OVERDUE', 'HOLD', 'ADVANCE', 'DUE', 'RENEWAL', 'CHECKOUT',
                               'CHECKIN', 'SUGGESTION_ACCEPTED', 'SUGGESTION_REJECTED',
                               'SUGGESTION_ORDERED', 'SUGGESTION_AVAILABLE',
                               'SERIAL_ALERT', 'MEMBERSHIP_EXPIRY', 'HOLD_REMINDER',
                               'HOLD_CANCELLATION', 'WELCOME', 'PASSWORD_CHANGE',
                               'ACCOUNT_PAYMENT', 'ACCOUNT_WRITEOFF', 'PATRON_MESSAGE')),
    level      INTEGER CHECK (level BETWEEN 1 AND 3),
    branch_id  INTEGER NOT NULL REFERENCES branches (id),
    transport  TEXT NOT NULL CHECK (transport IN ('email', 'print', 'mobile')),
    to_address TEXT,
    status     TEXT NOT NULL DEFAULT 'pending'
               CHECK (status IN ('pending', 'sent', 'failed')),
    day        TEXT NOT NULL,
    created_at TEXT NOT NULL,
    sent_at    TEXT,
    hold_until TEXT,
    expires    TEXT CHECK ((kind = 'MEMBERSHIP_EXPIRY') = (expires IS NOT NULL))
);
INSERT INTO notices_new (id, patron_id, kind, level, branch_id, transport, to_address, status,
                         day, created_at, sent_at, hold_until)
    SELECT id, patron_id, kind, level, branch_id, transport, to_address, status, day,
           created_at, sent_at, hold_until
      FROM notices;
DROP TABLE notices;
ALTER TABLE notices_new RENAME TO notices;
CREATE UNIQUE INDEX notices_once
    ON notices (patron_id, kind, coalesce(level, 0), branch_id, transport, day)
    WHERE kind = 'OVERDUE';
CREATE INDEX notices_pending ON notices (id) WHERE status = 'pending';
CREATE INDEX notices_by_patron ON notices (patron_id, kind, id);
-- The counts of the notice center, by what became of the notices (W2-25).
CREATE INDEX notices_by_status ON notices (status, transport, patron_id);
CREATE TABLE notice_texts_new (
    kind    TEXT PRIMARY KEY
            CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE',
                            'RENEWAL', 'CHECKOUT', 'CHECKIN', 'SUGGESTION_ACCEPTED',
                            'SUGGESTION_REJECTED', 'SUGGESTION_ORDERED',
                            'SUGGESTION_AVAILABLE', 'CLAIM', 'SERIAL_ALERT', 'ORDER',
                            'ORDER_CLAIM', 'MEMBERSHIP_EXPIRY', 'HOLD_REMINDER',
                            'HOLD_CANCELLATION', 'WELCOME', 'PASSWORD_CHANGE',
                            'ACCOUNT_PAYMENT', 'ACCOUNT_WRITEOFF')),
    subject TEXT NOT NULL,
    body    TEXT NOT NULL
);
INSERT INTO notice_texts_new SELECT * FROM notice_texts;
DROP TABLE notice_texts;
ALTER TABLE notice_texts_new RENAME TO notice_texts;
CREATE TABLE notice_short_texts_new (
    kind TEXT PRIMARY KEY
         CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE',
                         'RENEWAL', 'CHECKOUT', 'CHECKIN', 'SUGGESTION_ACCEPTED',
                         'SUGGESTION_REJECTED', 'SUGGESTION_ORDERED',
                         'SUGGESTION_AVAILABLE', 'SERIAL_ALERT', 'MEMBERSHIP_EXPIRY',
                         'HOLD_REMINDER', 'HOLD_CANCELLATION', 'WELCOME',
                         'PASSWORD_CHANGE', 'ACCOUNT_PAYMENT', 'ACCOUNT_WRITEOFF')),
    body TEXT NOT NULL
);
INSERT INTO notice_short_texts_new SELECT * FROM notice_short_texts;
DROP TABLE notice_short_texts;
ALTER TABLE notice_short_texts_new RENAME TO notice_short_texts;
CREATE TABLE due_notice_preferences_new (
    patron_id   INTEGER REFERENCES patrons (id),
    category_id INTEGER REFERENCES patron_categories (id),
    kind        TEXT NOT NULL
                CHECK (kind IN ('ADVANCE', 'DUE', 'RENEWAL', 'HOLD', 'CHECKOUT', 'CHECKIN',
                                'SUGGESTION', 'SERIAL', 'MEMBERSHIP_EXPIRY',
                                'HOLD_REMINDER')),
    days        INTEGER CHECK (days BETWEEN 1 AND 30),
    digest      INTEGER NOT NULL CHECK (digest IN (0, 1)),
    email       INTEGER NOT NULL DEFAULT 1 CHECK (email IN (0, 1)),
    sms         INTEGER NOT NULL DEFAULT 0 CHECK (sms IN (0, 1)),
    CHECK ((patron_id IS NULL) <> (category_id IS NULL)),
    CHECK ((kind = 'ADVANCE') = (days IS NOT NULL)),
    CHECK (email = 1 OR sms = 1),
    CHECK (kind NOT IN ('CHECKOUT', 'CHECKIN', 'SUGGESTION', 'SERIAL', 'MEMBERSHIP_EXPIRY')
           OR digest = 0)
) STRICT;
INSERT INTO due_notice_preferences_new
    SELECT patron_id, category_id, kind, days, digest, email, sms FROM due_notice_preferences;
DROP TABLE due_notice_preferences;
ALTER TABLE due_notice_preferences_new RENAME TO due_notice_preferences;
CREATE UNIQUE INDEX due_notice_preferences_once
    ON due_notice_preferences (coalesce(patron_id, 0), coalesce(category_id, 0), kind);
-- The patrons whose enrolment ends on a day, for the daily run and the work list.
CREATE INDEX IF NOT EXISTS patrons_by_expiry ON patrons (expires)
    WHERE anonymized_at IS NULL;
