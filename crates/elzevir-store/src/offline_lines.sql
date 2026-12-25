-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the desks did while the server was out (docs/specs/circulation/offline.md, items 17
-- to 26). The file itself is not kept.
CREATE TABLE IF NOT EXISTS offline_files (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    branch_id  INTEGER NOT NULL REFERENCES branches (id),
    sent_by    INTEGER,
    sent_at    TEXT NOT NULL,
    digest     TEXT NOT NULL,
    lines_read INTEGER NOT NULL,
    lines_new  INTEGER NOT NULL,
    unread     INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS offline_files_by_digest ON offline_files (digest);

-- `identity` is what makes sending again harmless. A line forgets it only when it is too old
-- to be applied without a person (item 26); then it is NULL, which the unique key allows
-- many times. `made_at` is the time of the desk's clock.
CREATE TABLE IF NOT EXISTS offline_lines (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    file_id     INTEGER NOT NULL REFERENCES offline_files (id),
    identity    TEXT UNIQUE,
    branch_id   INTEGER NOT NULL REFERENCES branches (id),
    made_at     TEXT NOT NULL,
    act         TEXT NOT NULL CHECK (act IN ('checkout', 'return', 'payment')),
    card        TEXT,
    barcode     TEXT NOT NULL DEFAULT '',
    amount      INTEGER,
    is_repeat   INTEGER NOT NULL CHECK (is_repeat IN (0, 1)),
    state       TEXT NOT NULL DEFAULT 'received'
                CHECK (state IN ('received', 'waiting', 'applied', 'known', 'discarded')),
    waits       TEXT NOT NULL DEFAULT '',
    passed      TEXT NOT NULL DEFAULT '',
    patron_id   INTEGER REFERENCES patrons (id) ON DELETE SET NULL,
    -- No foreign key: history keeps the number of an Item in the bin.
    item_id     INTEGER,
    loan_id     INTEGER,
    credit_id   INTEGER,
    settled_by  INTEGER,
    settled_at  TEXT,
    reason      TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE INDEX IF NOT EXISTS offline_lines_by_state ON offline_lines (state, made_at, id);
CREATE INDEX IF NOT EXISTS offline_lines_by_item ON offline_lines (item_id) WHERE item_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS offline_lines_by_patron ON offline_lines (patron_id) WHERE patron_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS offline_lines_by_loan ON offline_lines (loan_id) WHERE loan_id IS NOT NULL;
