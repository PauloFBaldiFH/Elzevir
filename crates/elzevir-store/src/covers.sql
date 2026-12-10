-- SPDX-License-Identifier: GPL-3.0-or-later
-- 113: the covers of Instances, each the Instance's bf:coverArt
-- (docs/specs/catalog/covers.md, items 1 to 3), kept in the database in two sizes so the
-- backup carries them. Position 1 is the main cover.
CREATE TABLE covers (
    id                  INTEGER PRIMARY KEY,
    instance_id         INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    position            INTEGER NOT NULL,
    source              TEXT NOT NULL CHECK (source IN ('local', 'open_library')),
    open_library_number INTEGER
        CHECK ((source = 'open_library') = (open_library_number IS NOT NULL)),
    media_type          TEXT NOT NULL CHECK (media_type IN ('image/png', 'image/jpeg')),
    image               BLOB NOT NULL CHECK (length(image) > 0),
    image_width         INTEGER NOT NULL CHECK (image_width BETWEEN 1 AND 600),
    image_height        INTEGER NOT NULL CHECK (image_height BETWEEN 1 AND 800),
    thumbnail           BLOB NOT NULL CHECK (length(thumbnail) > 0),
    thumbnail_width     INTEGER NOT NULL CHECK (thumbnail_width BETWEEN 1 AND 140),
    thumbnail_height    INTEGER NOT NULL CHECK (thumbnail_height BETWEEN 1 AND 200),
    added_by            INTEGER REFERENCES staff_accounts (id),
    added_at            INTEGER NOT NULL,
    UNIQUE (instance_id, position)
) STRICT;
