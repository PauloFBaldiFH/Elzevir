-- SPDX-License-Identifier: GPL-3.0-or-later
-- 254: the list of servers records are copied from
-- (docs/specs/catalog/copy-cataloging.md, section 1). A number is never given again once a
-- server is removed (`AUTOINCREMENT`), so no server starts with the History of another.
CREATE TABLE IF NOT EXISTS source_servers (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    row_version     INTEGER NOT NULL DEFAULT 1 CHECK (row_version >= 1),
    position        INTEGER NOT NULL,
    name            TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    records         TEXT NOT NULL CHECK (records IN ('bibliographic', 'authority')),
    state           TEXT NOT NULL CHECK (state IN ('in_use', 'listed', 'hidden')),
    timeout_seconds INTEGER NOT NULL CHECK (timeout_seconds BETWEEN 1 AND 60),
    country         TEXT CHECK (length(country) = 2),
    kind            TEXT NOT NULL CHECK (kind IN ('sru', 'z3950')),
    url             TEXT,
    version         TEXT,
    record_schema   TEXT,
    host            TEXT,
    port            INTEGER CHECK (port BETWEEN 1 AND 65535),
    -- One or more names, separated by commas, as Koha keeps them.
    databases       TEXT,
    syntax          TEXT,
    encoding        TEXT,
    UNIQUE (kind, name),
    CHECK (CASE kind
        WHEN 'sru' THEN url IS NOT NULL AND version IS NOT NULL AND record_schema IS NOT NULL
            AND host IS NULL AND port IS NULL AND databases IS NULL
            AND syntax IS NULL AND encoding IS NULL
        ELSE host IS NOT NULL AND port IS NOT NULL AND databases IS NOT NULL
            AND syntax IS NOT NULL AND encoding IS NOT NULL
            AND url IS NULL AND version IS NULL AND record_schema IS NULL
    END)
) STRICT;
-- The index an SRU server gives each search field.
CREATE TABLE IF NOT EXISTS source_server_fields (
    server_id  INTEGER NOT NULL REFERENCES source_servers (id) ON DELETE CASCADE,
    field      TEXT NOT NULL,
    index_name TEXT NOT NULL,
    PRIMARY KEY (server_id, field)
) STRICT, WITHOUT ROWID;
-- What each operator chose for their own searches; without a line, the library's choice.
CREATE TABLE IF NOT EXISTS source_server_marks (
    staff_id  INTEGER NOT NULL REFERENCES staff_accounts (id) ON DELETE CASCADE,
    server_id INTEGER NOT NULL REFERENCES source_servers (id) ON DELETE CASCADE,
    asked     INTEGER NOT NULL CHECK (asked IN (0, 1)),
    PRIMARY KEY (staff_id, server_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS source_server_marks_by_server ON source_server_marks (server_id);
-- One line once the servers of `elzevir.toml` entered the list.
CREATE TABLE IF NOT EXISTS source_server_entry (
    id INTEGER PRIMARY KEY CHECK (id = 1)
) STRICT;
-- Keeping the list is work of whoever keeps the settings of cataloguing
-- (docs/specs/operations/staff-profiles.md, item 43f).
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'catalog_servers' FROM staff_permissions WHERE permission = 'catalog_policy';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'catalog_servers' FROM staff_profile_permissions
    WHERE permission = 'catalog_policy';
