-- SPDX-License-Identifier: GPL-3.0-or-later
CREATE TABLE IF NOT EXISTS report_definitions (
    id INTEGER PRIMARY KEY,
    owner INTEGER NOT NULL REFERENCES staff_accounts(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 100),
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 100),
    UNIQUE(owner,name)
) STRICT;
CREATE TABLE IF NOT EXISTS report_revisions (
    report_id INTEGER NOT NULL REFERENCES report_definitions(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 100),
    mode TEXT NOT NULL CHECK(mode IN ('sql','blocks')),
    body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 8192),
    saved_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY(report_id,revision)
) STRICT;
