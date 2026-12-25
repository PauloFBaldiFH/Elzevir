-- SPDX-License-Identifier: GPL-3.0-or-later
-- The cash registers of the desks and their sessions
-- (docs/specs/circulation/cash-register.md, items 1 to 27). Amounts are in cents. Which
-- payment methods are cash is a column of `patron_payment_methods` that
-- `cash::add_columns` adds when missing.
CREATE TABLE IF NOT EXISTS cash_registers (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    branch_id   INTEGER NOT NULL REFERENCES branches (id),
    name        TEXT NOT NULL COLLATE NOCASE CHECK (length(name) BETWEEN 1 AND 100),
    description TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 500),
    float       INTEGER NOT NULL DEFAULT 0 CHECK (float >= 0),
    is_default  INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    row_version INTEGER NOT NULL DEFAULT 1,
    UNIQUE (branch_id, name),
    CHECK (is_default = 0 OR is_archived = 0)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS cash_registers_default
    ON cash_registers (branch_id) WHERE is_default = 1;

-- `expected` is written with each count and kept as it was when the session closes: nothing
-- enters a session that was counted. A session that came from Koha was never counted.
CREATE TABLE IF NOT EXISTS cash_sessions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    register_id INTEGER NOT NULL REFERENCES cash_registers (id),
    state       TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'counted', 'closed')),
    float       INTEGER NOT NULL CHECK (float >= 0),
    opened_by   INTEGER,
    opened_at   TEXT NOT NULL,
    expected    INTEGER,
    closed_by   INTEGER,
    closed_at   TEXT,
    reason      TEXT NOT NULL DEFAULT '' CHECK (length(reason) <= 500),
    CHECK ((state = 'open') = (expected IS NULL)),
    CHECK ((state = 'closed') = (closed_at IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS cash_sessions_open
    ON cash_sessions (register_id) WHERE state = 'open';
CREATE INDEX IF NOT EXISTS cash_sessions_by_register ON cash_sessions (register_id, id);

CREATE TABLE IF NOT EXISTS cash_counts (
    session_id INTEGER NOT NULL REFERENCES cash_sessions (id),
    number     INTEGER NOT NULL CHECK (number >= 1),
    counted    INTEGER NOT NULL CHECK (counted >= 0),
    counted_by INTEGER,
    counted_at TEXT NOT NULL,
    PRIMARY KEY (session_id, number)
) STRICT, WITHOUT ROWID;

-- Above zero when the money was put in, below when it was taken out.
CREATE TABLE IF NOT EXISTS cash_movements (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES cash_sessions (id),
    amount     INTEGER NOT NULL CHECK (amount <> 0),
    reason     TEXT NOT NULL CHECK (length(reason) BETWEEN 1 AND 500),
    moved_by   INTEGER,
    moved_at   TEXT NOT NULL,
    send_id    TEXT NOT NULL UNIQUE
) STRICT;
CREATE INDEX IF NOT EXISTS cash_movements_by_session ON cash_movements (session_id, id);

-- The session of each account line that moved money. The line itself does not change.
CREATE TABLE IF NOT EXISTS cash_session_lines (
    line_id    INTEGER PRIMARY KEY REFERENCES account_lines (id),
    session_id INTEGER NOT NULL REFERENCES cash_sessions (id),
    in_drawer  INTEGER NOT NULL CHECK (in_drawer IN (0, 1))
) STRICT;
CREATE INDEX IF NOT EXISTS cash_session_lines_by_session ON cash_session_lines (session_id);
