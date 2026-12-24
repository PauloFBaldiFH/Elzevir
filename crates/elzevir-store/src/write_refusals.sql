-- SPDX-License-Identifier: GPL-3.0-or-later
-- 324: how many changes were refused because the write queue was full, by day
-- (docs/specs/operations/system-health.md, item 14). It names no command and no person.
CREATE TABLE IF NOT EXISTS write_refusals (
    day     TEXT PRIMARY KEY,
    refused INTEGER NOT NULL CHECK (refused > 0),
    last_at TEXT NOT NULL
) STRICT;
