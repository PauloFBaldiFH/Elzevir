-- SPDX-License-Identifier: GPL-3.0-or-later
-- 129: the reader's notice of the library's decision on a purchase suggestion
-- (docs/specs/acquisitions/suggestions.md, item 24). Notices, texts and short texts take
-- the four kinds of the decisions, so the three are rebuilt; each notice keeps the title,
-- author and reason it was queued with, as Koha writes the letter when it queues it.
-- It runs with foreign keys off (schema.rs, `NOTICE_KINDS_VERSION`): the notices' Items
-- point at `notices` throughout, and dropping the old table would refuse them.
CREATE TABLE notices_new (
    id         INTEGER PRIMARY KEY,
    patron_id  INTEGER NOT NULL REFERENCES patrons (id),
    kind       TEXT NOT NULL
               CHECK (kind IN ('OVERDUE', 'HOLD', 'ADVANCE', 'DUE', 'RENEWAL', 'CHECKOUT',
                               'CHECKIN', 'SUGGESTION_ACCEPTED', 'SUGGESTION_REJECTED',
                               'SUGGESTION_ORDERED', 'SUGGESTION_AVAILABLE')),
    level      INTEGER CHECK (level BETWEEN 1 AND 3),
    branch_id  INTEGER NOT NULL REFERENCES branches (id),
    transport  TEXT NOT NULL CHECK (transport IN ('email', 'print', 'mobile')),
    to_address TEXT,
    status     TEXT NOT NULL DEFAULT 'pending'
               CHECK (status IN ('pending', 'sent', 'failed')),
    day        TEXT NOT NULL,
    created_at TEXT NOT NULL,
    sent_at    TEXT,
    hold_until TEXT
);
INSERT INTO notices_new SELECT * FROM notices;
DROP TABLE notices;
ALTER TABLE notices_new RENAME TO notices;
CREATE UNIQUE INDEX notices_once
    ON notices (patron_id, kind, coalesce(level, 0), branch_id, transport, day)
    WHERE kind = 'OVERDUE';
CREATE INDEX notices_pending ON notices (id) WHERE status = 'pending';
-- The notice a checkout or check-in joins: the patron's latest of the kind.
CREATE INDEX notices_by_patron ON notices (patron_id, kind, id);
CREATE TABLE notice_suggestions (
    notice_id INTEGER PRIMARY KEY REFERENCES notices (id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    author    TEXT,
    reason    TEXT
) STRICT;
CREATE TABLE notice_texts_new (
    kind    TEXT PRIMARY KEY
            CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE',
                            'RENEWAL', 'CHECKOUT', 'CHECKIN', 'SUGGESTION_ACCEPTED',
                            'SUGGESTION_REJECTED', 'SUGGESTION_ORDERED',
                            'SUGGESTION_AVAILABLE')),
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
                         'SUGGESTION_AVAILABLE')),
    body TEXT NOT NULL
);
INSERT INTO notice_short_texts_new SELECT * FROM notice_short_texts;
DROP TABLE notice_short_texts;
ALTER TABLE notice_short_texts_new RENAME TO notice_short_texts;
