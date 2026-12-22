-- SPDX-License-Identifier: GPL-3.0-or-later
-- 265, second part: the notes patrons write about their loans (docs/specs/circulation/loan-notes.md). A
-- note outlives its loan until the staff see it (item 8), so `loan_id` is no foreign key.
-- `noted_at` is in milliseconds. The message to the branch keeps the note until it is sent.
-- Notices and their texts take the kind `CHECKOUT_NOTE`, so the two are rebuilt; it runs
-- with foreign keys off (schema.rs, `NOTICE_REBUILDS`). The library's choice goes to
-- `circulation_settings` in code (`circulation_settings::add_patron_choice_columns`).
CREATE TABLE IF NOT EXISTS loan_notes (
    loan_id   INTEGER PRIMARY KEY,
    item_id   INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    branch_id INTEGER REFERENCES branches (id) ON DELETE SET NULL,
    note      TEXT NOT NULL CHECK (note <> ''),
    noted_at  INTEGER NOT NULL,
    seen      INTEGER NOT NULL DEFAULT 0 CHECK (seen IN (0, 1))
) STRICT;
CREATE INDEX IF NOT EXISTS loan_notes_by_item ON loan_notes (item_id);
CREATE INDEX IF NOT EXISTS loan_notes_in_order ON loan_notes (seen, noted_at);
CREATE TABLE IF NOT EXISTS notice_loan_notes (
    notice_id INTEGER PRIMARY KEY REFERENCES notices (id) ON DELETE CASCADE,
    loan_id   INTEGER NOT NULL,
    title     TEXT NOT NULL,
    barcode   TEXT NOT NULL,
    note      TEXT NOT NULL
) STRICT;
CREATE TABLE notices_new (
    id         INTEGER PRIMARY KEY,
    patron_id  INTEGER NOT NULL REFERENCES patrons (id),
    kind       TEXT NOT NULL
               CHECK (kind IN ('OVERDUE', 'HOLD', 'ADVANCE', 'DUE', 'RENEWAL', 'CHECKOUT',
                               'CHECKIN', 'SUGGESTION_ACCEPTED', 'SUGGESTION_REJECTED',
                               'SUGGESTION_ORDERED', 'SUGGESTION_AVAILABLE',
                               'SERIAL_ALERT', 'MEMBERSHIP_EXPIRY', 'HOLD_REMINDER',
                               'HOLD_CANCELLATION', 'WELCOME', 'PASSWORD_CHANGE',
                               'ACCOUNT_PAYMENT', 'ACCOUNT_WRITEOFF', 'PATRON_MESSAGE',
                               'RENEWED', 'HOLDPLACED_PATRON', 'HOLDPLACED',
                               'CHECKOUT_NOTE')),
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
                         day, created_at, sent_at, hold_until, expires)
    SELECT id, patron_id, kind, level, branch_id, transport, to_address, status, day,
           created_at, sent_at, hold_until, expires
      FROM notices;
DROP TABLE notices;
ALTER TABLE notices_new RENAME TO notices;
CREATE UNIQUE INDEX notices_once
    ON notices (patron_id, kind, coalesce(level, 0), branch_id, transport, day)
    WHERE kind = 'OVERDUE';
CREATE INDEX notices_pending ON notices (id) WHERE status = 'pending';
CREATE INDEX notices_by_patron ON notices (patron_id, kind, id);
CREATE INDEX notices_by_status ON notices (status, transport, patron_id);
CREATE TABLE notice_texts_new (
    kind    TEXT PRIMARY KEY
            CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE',
                            'RENEWAL', 'CHECKOUT', 'CHECKIN', 'SUGGESTION_ACCEPTED',
                            'SUGGESTION_REJECTED', 'SUGGESTION_ORDERED',
                            'SUGGESTION_AVAILABLE', 'CLAIM', 'SERIAL_ALERT', 'ORDER',
                            'ORDER_CLAIM', 'MEMBERSHIP_EXPIRY', 'HOLD_REMINDER',
                            'HOLD_CANCELLATION', 'WELCOME', 'PASSWORD_CHANGE',
                            'ACCOUNT_PAYMENT', 'ACCOUNT_WRITEOFF', 'RENEWED',
                            'HOLDPLACED_PATRON', 'HOLDPLACED', 'CHECKOUT_NOTE')),
    subject TEXT NOT NULL,
    body    TEXT NOT NULL
);
INSERT INTO notice_texts_new SELECT * FROM notice_texts;
DROP TABLE notice_texts;
ALTER TABLE notice_texts_new RENAME TO notice_texts;
