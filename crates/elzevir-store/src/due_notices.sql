-- SPDX-License-Identifier: GPL-3.0-or-later
-- 81: notices before and on the due date (docs/specs/circulation/due-notices.md). A row of
-- preferences belongs to a patron or, as the default of new patrons, to a category; it
-- means an e-mail. `days` is set for the notice before the due date only. `notices` and
-- `notice_texts` take the two new kinds, so both are rebuilt.
CREATE TABLE due_notice_preferences (
    patron_id   INTEGER REFERENCES patrons (id),
    category_id INTEGER REFERENCES patron_categories (id),
    kind        TEXT NOT NULL CHECK (kind IN ('ADVANCE', 'DUE')),
    days        INTEGER CHECK (days BETWEEN 1 AND 30),
    digest      INTEGER NOT NULL CHECK (digest IN (0, 1)),
    CHECK ((patron_id IS NULL) <> (category_id IS NULL)),
    CHECK ((kind = 'ADVANCE') = (days IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX due_notice_preferences_once
    ON due_notice_preferences (coalesce(patron_id, 0), coalesce(category_id, 0), kind);
CREATE TABLE notices_new (
    id         INTEGER PRIMARY KEY,
    patron_id  INTEGER NOT NULL REFERENCES patrons (id),
    kind       TEXT NOT NULL CHECK (kind IN ('OVERDUE', 'HOLD', 'ADVANCE', 'DUE')),
    level      INTEGER CHECK (level BETWEEN 1 AND 3),
    branch_id  INTEGER NOT NULL REFERENCES branches (id),
    transport  TEXT NOT NULL CHECK (transport IN ('email', 'print')),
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
CREATE TABLE notice_texts_new (
    kind    TEXT PRIMARY KEY
            CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE')),
    subject TEXT NOT NULL,
    body    TEXT NOT NULL
);
INSERT INTO notice_texts_new SELECT * FROM notice_texts;
DROP TABLE notice_texts;
ALTER TABLE notice_texts_new RENAME TO notice_texts;
