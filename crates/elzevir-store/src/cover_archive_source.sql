-- SPDX-License-Identifier: GPL-3.0-or-later
-- 123: a cover may be the picture of an Internet Archive item, kept with the item's
-- identifier (docs/specs/catalog/covers.md, item 32). SQLite cannot change a CHECK, so
-- the table is written again with the same rows, ids and order.
CREATE TABLE covers_new (
    id                  INTEGER PRIMARY KEY,
    instance_id         INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    position            INTEGER NOT NULL,
    source              TEXT NOT NULL
        CHECK (source IN ('local', 'open_library', 'internet_archive')),
    open_library_number INTEGER
        CHECK ((source = 'open_library') = (open_library_number IS NOT NULL)),
    archive_identifier  TEXT
        CHECK ((source = 'internet_archive') = (archive_identifier IS NOT NULL)
               AND (archive_identifier IS NULL
                    OR (length(archive_identifier) BETWEEN 1 AND 100
                        AND archive_identifier NOT GLOB '*[^A-Za-z0-9._-]*'))),
    media_type          TEXT NOT NULL CHECK (media_type IN ('image/png', 'image/jpeg')),
    image               BLOB NOT NULL CHECK (length(image) > 0),
    image_width         INTEGER NOT NULL CHECK (image_width BETWEEN 1 AND 600),
    image_height        INTEGER NOT NULL CHECK (image_height BETWEEN 1 AND 800),
    thumbnail           BLOB NOT NULL CHECK (length(thumbnail) > 0),
    thumbnail_width     INTEGER NOT NULL CHECK (thumbnail_width BETWEEN 1 AND 140),
    thumbnail_height    INTEGER NOT NULL CHECK (thumbnail_height BETWEEN 1 AND 200),
    added_by            INTEGER REFERENCES staff_accounts (id),
    added_at            INTEGER NOT NULL,
    sketch              TEXT
        CHECK (sketch IS NULL OR (length(sketch) = 162 AND sketch NOT GLOB '*[^0-9a-f]*')),
    UNIQUE (instance_id, position)
) STRICT;
INSERT INTO covers_new (id, instance_id, position, source, open_library_number, media_type,
                        image, image_width, image_height, thumbnail, thumbnail_width,
                        thumbnail_height, added_by, added_at, sketch)
    SELECT id, instance_id, position, source, open_library_number, media_type, image,
           image_width, image_height, thumbnail, thumbnail_width, thumbnail_height, added_by,
           added_at, sketch
    FROM covers;
DROP TABLE covers;
ALTER TABLE covers_new RENAME TO covers;
