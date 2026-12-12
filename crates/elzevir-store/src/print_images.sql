-- SPDX-License-Identifier: GPL-3.0-or-later
-- 174: library images, the pictures card designs place
-- (docs/specs/circulation/patron-cards.md, items 7 to 9). The file is kept as uploaded,
-- with what was read from it once: its kind, its SHA-256 and its size in pixels. The
-- domain checks the file before a row is written; the checks here keep each value in range.
-- The table step can run again, for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS print_images (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(name) BETWEEN 1 AND 100),
    media_type  TEXT NOT NULL CHECK (media_type IN ('image/png', 'image/jpeg')),
    bytes       BLOB NOT NULL CHECK (length(bytes) BETWEEN 1 AND 1048576),
    sha256      TEXT NOT NULL CHECK (length(sha256) = 64),
    width       INTEGER NOT NULL CHECK (width BETWEEN 1 AND 4000),
    height      INTEGER NOT NULL CHECK (height BETWEEN 1 AND 4000),
    state       TEXT NOT NULL DEFAULT 'in_use' CHECK (state IN ('in_use', 'retired')),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
