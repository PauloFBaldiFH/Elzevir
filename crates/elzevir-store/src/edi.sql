-- SPDX-License-Identifier: GPL-3.0-or-later
-- EDIFACT with vendors: the connections, the codes of the library, and the messages that
-- were received (docs/specs/acquisitions/edifact.md, items 25 to 34).
CREATE TABLE IF NOT EXISTS edi_connections (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    description TEXT NOT NULL CHECK (length(description) BETWEEN 1 AND 100),
    vendor_id   INTEGER NOT NULL REFERENCES vendors (id),
    code        TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(code) BETWEEN 1 AND 35),
    given_by    TEXT NOT NULL CHECK (given_by IN ('14', '31B', '91', '92')),
    quotes      INTEGER NOT NULL CHECK (quotes IN (0, 1)),
    responses   INTEGER NOT NULL CHECK (responses IN (0, 1)),
    invoices    INTEGER NOT NULL CHECK (invoices IN (0, 1)),
    is_on       INTEGER NOT NULL CHECK (is_on IN (0, 1)),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX IF NOT EXISTS edi_connections_by_vendor ON edi_connections (vendor_id);

-- The code of no branch is that of the whole library.
CREATE TABLE IF NOT EXISTS edi_own_codes (
    code      TEXT PRIMARY KEY COLLATE NOCASE CHECK (length(code) BETWEEN 1 AND 35),
    given_by  TEXT NOT NULL CHECK (given_by IN ('14', '31B', '91', '92')),
    branch_id INTEGER UNIQUE REFERENCES branches (id)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS edi_own_code_of_all
    ON edi_own_codes (branch_id IS NULL) WHERE branch_id IS NULL;

-- A file as it came.
CREATE TABLE IF NOT EXISTS edi_files (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL,
    bytes       BLOB NOT NULL,
    received_at TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS edi_messages (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    connection_id  INTEGER NOT NULL REFERENCES edi_connections (id),
    file_id        INTEGER NOT NULL REFERENCES edi_files (id),
    -- Where it is in the file, from 0.
    interchange_at INTEGER NOT NULL,
    message_at     INTEGER NOT NULL,
    sender         TEXT NOT NULL COLLATE NOCASE,
    interchange    TEXT NOT NULL,
    reference      TEXT NOT NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('quote', 'response', 'invoice')),
    number         TEXT NOT NULL,
    order_number   TEXT,
    lines          INTEGER NOT NULL,
    warnings       INTEGER NOT NULL,
    is_test        INTEGER NOT NULL CHECK (is_test IN (0, 1)),
    standing       TEXT NOT NULL DEFAULT 'waiting'
                   CHECK (standing IN ('waiting', 'done', 'set_aside')),
    -- Why it is not to be used.
    reason         TEXT CHECK ((reason IS NOT NULL) = (standing = 'set_aside')),
    row_version    INTEGER NOT NULL DEFAULT 1,
    UNIQUE (sender, interchange, reference, kind)
) STRICT;
CREATE INDEX IF NOT EXISTS edi_messages_by_connection ON edi_messages (connection_id);
CREATE INDEX IF NOT EXISTS edi_messages_by_file ON edi_messages (file_id);
CREATE INDEX IF NOT EXISTS edi_messages_by_standing ON edi_messages (standing, id);
