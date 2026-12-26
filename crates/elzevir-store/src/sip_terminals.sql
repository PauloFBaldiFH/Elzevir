-- SPDX-License-Identifier: GPL-3.0-or-later
-- The self-check terminals (docs/specs/circulation/sip2.md, items 35 to 39). A number is
-- never given again (`AUTOINCREMENT`), so no terminal starts with the History of another.
-- Run again, it adds only what is missing.
CREATE TABLE IF NOT EXISTS sip_terminals (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    row_version   INTEGER NOT NULL DEFAULT 1 CHECK (row_version >= 1),
    name          TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(name) BETWEEN 1 AND 80),
    staff_id      INTEGER NOT NULL UNIQUE REFERENCES staff_accounts (id),
    branch_id     INTEGER NOT NULL REFERENCES branches (id),
    terminator    TEXT NOT NULL CHECK (terminator IN ('crlf', 'cr')),
    encoding      TEXT NOT NULL CHECK (encoding IN ('latin-1', 'utf-8')),
    keeps_excess  INTEGER NOT NULL CHECK (keeps_excess IN (0, 1)),
    writeoff_type TEXT CHECK (length(writeoff_type) = 2),
    active        INTEGER NOT NULL CHECK (active IN (0, 1))
) STRICT;
CREATE INDEX IF NOT EXISTS sip_terminals_by_branch ON sip_terminals (branch_id);
-- One line once the terminals of `elzevir.toml` entered.
CREATE TABLE IF NOT EXISTS sip_terminal_entry (
    id INTEGER PRIMARY KEY CHECK (id = 1)
) STRICT;
-- Keeping the terminals is work of whoever decides how circulation works
-- (docs/specs/operations/staff-profiles.md, item 43p).
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'self_check_terminals' FROM staff_permissions
    WHERE permission = 'circulation_policy';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'self_check_terminals' FROM staff_profile_permissions
    WHERE permission = 'circulation_policy';
