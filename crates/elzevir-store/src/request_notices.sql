-- SPDX-License-Identifier: GPL-3.0-or-later
-- The notices of a request between libraries (docs/specs/circulation/interlibrary-loan.md,
-- section 7). Notices, their texts and the preferences take new kinds, so the four are
-- rebuilt; it runs with foreign keys off (schema.rs, `NOTICE_REBUILDS`). From here on the
-- writer alone checks the kinds, as for the texts in other languages, so that the next
-- kind rebuilds nothing.
CREATE TABLE notices_new (
    id         INTEGER PRIMARY KEY,
    patron_id  INTEGER NOT NULL REFERENCES patrons (id),
    kind       TEXT NOT NULL CHECK (kind <> ''),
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
    expires    TEXT CHECK ((kind IN ('MEMBERSHIP_EXPIRY', 'MEMBERSHIP_RENEWED'))
                           = (expires IS NOT NULL))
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
    kind    TEXT PRIMARY KEY CHECK (kind <> ''),
    subject TEXT NOT NULL,
    body    TEXT NOT NULL
);
INSERT INTO notice_texts_new (kind, subject, body) SELECT kind, subject, body FROM notice_texts;
DROP TABLE notice_texts;
ALTER TABLE notice_texts_new RENAME TO notice_texts;

CREATE TABLE notice_short_texts_new (
    kind TEXT PRIMARY KEY CHECK (kind <> ''),
    body TEXT NOT NULL
);
INSERT INTO notice_short_texts_new (kind, body) SELECT kind, body FROM notice_short_texts;
DROP TABLE notice_short_texts;
ALTER TABLE notice_short_texts_new RENAME TO notice_short_texts;

CREATE TABLE due_notice_preferences_new (
    patron_id   INTEGER REFERENCES patrons (id),
    category_id INTEGER REFERENCES patron_categories (id),
    kind        TEXT NOT NULL CHECK (kind <> ''),
    days        INTEGER CHECK (days BETWEEN 1 AND 30),
    digest      INTEGER NOT NULL CHECK (digest IN (0, 1)),
    email       INTEGER NOT NULL DEFAULT 1 CHECK (email IN (0, 1)),
    sms         INTEGER NOT NULL DEFAULT 0 CHECK (sms IN (0, 1)),
    CHECK ((patron_id IS NULL) <> (category_id IS NULL)),
    CHECK ((kind = 'ADVANCE') = (days IS NOT NULL)),
    CHECK (email = 1 OR sms = 1),
    CHECK (digest = 0 OR kind IN ('ADVANCE', 'DUE', 'RENEWAL', 'HOLD', 'HOLD_REMINDER'))
) STRICT;
INSERT INTO due_notice_preferences_new (patron_id, category_id, kind, days, digest, email, sms)
    SELECT patron_id, category_id, kind, days, digest, email, sms FROM due_notice_preferences;
DROP TABLE due_notice_preferences;
ALTER TABLE due_notice_preferences_new RENAME TO due_notice_preferences;
CREATE UNIQUE INDEX due_notice_preferences_once
    ON due_notice_preferences (coalesce(patron_id, 0), coalesce(category_id, 0), kind);
-- Everyone starts with the message by e-mail (item 60).
INSERT INTO due_notice_preferences (category_id, kind, digest)
    SELECT id, 'REQUEST', 0 FROM patron_categories
     WHERE id NOT IN (SELECT category_id FROM due_notice_preferences
                       WHERE kind = 'REQUEST' AND category_id IS NOT NULL);
INSERT INTO due_notice_preferences (patron_id, kind, digest)
    SELECT id, 'REQUEST', 0 FROM patrons
     WHERE anonymized_at IS NULL
       AND id NOT IN (SELECT patron_id FROM due_notice_preferences
                       WHERE kind = 'REQUEST' AND patron_id IS NOT NULL);

-- What a message says of its request, until it goes (item 65). `said` is the reason, the
-- news, or the patron's note.
CREATE TABLE IF NOT EXISTS notice_requests (
    notice_id  INTEGER PRIMARY KEY REFERENCES notices (id) ON DELETE CASCADE,
    request_id INTEGER NOT NULL,
    title      TEXT NOT NULL,
    author     TEXT NOT NULL,
    said       TEXT NOT NULL
) STRICT;
