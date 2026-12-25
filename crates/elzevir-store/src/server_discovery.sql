-- SPDX-License-Identifier: GPL-3.0-or-later
-- 381: the last discovery of servers to copy records from
-- (docs/specs/catalog/copy-cataloging.md, items 41 to 41e), one line, and what it found.
-- Another discovery takes its place.
CREATE TABLE IF NOT EXISTS server_discovery (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    state        TEXT NOT NULL CHECK (state IN ('running', 'paused', 'finished')),
    started      TEXT NOT NULL,
    -- Two letters each, parted by a comma; empty for every country.
    countries    TEXT NOT NULL,
    pages        INTEGER NOT NULL CHECK (pages >= 0),
    pages_failed INTEGER NOT NULL CHECK (pages_failed BETWEEN 0 AND pages)
) STRICT;
CREATE TABLE IF NOT EXISTS discovered_servers (
    -- What tells it from any other: protocol, kind of records and address.
    key       TEXT PRIMARY KEY,
    entry     TEXT NOT NULL CHECK (json_valid(entry)),
    libraries INTEGER NOT NULL CHECK (libraries > 0),
    place     TEXT NOT NULL,
    outcome   TEXT CHECK (outcome IN ('usable', 'password', 'moved', 'useless', 'failed')),
    verdict   TEXT CHECK (json_valid(verdict)),
    checked   TEXT,
    CHECK ((outcome IS NULL) = (verdict IS NULL) AND (outcome IS NULL) = (checked IS NULL))
) STRICT, WITHOUT ROWID;
