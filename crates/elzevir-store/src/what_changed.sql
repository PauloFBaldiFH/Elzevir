-- SPDX-License-Identifier: GPL-3.0-or-later
-- 332: the staff screens and the policy choices each version of this installation had
-- (docs/specs/operations/what-changed.md, items 1 to 5). Created only if missing, so the
-- step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS release_photographs (
    id       INTEGER PRIMARY KEY,
    version  TEXT NOT NULL UNIQUE,
    first_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS release_entries (
    photograph INTEGER NOT NULL REFERENCES release_photographs (id) ON DELETE CASCADE,
    kind       TEXT NOT NULL CHECK (kind IN ('screen', 'choice')),
    key        TEXT NOT NULL,
    factory    TEXT,
    english    TEXT NOT NULL,
    portuguese TEXT NOT NULL,
    PRIMARY KEY (photograph, kind, key),
    CHECK ((kind = 'choice') = (factory IS NOT NULL))
) WITHOUT ROWID;
