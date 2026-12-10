-- SPDX-License-Identifier: GPL-3.0-or-later
-- 109: the images of news and pages (docs/specs/interface/news-and-pages.md, items 17 to
-- 19), kept once by their SHA-256 and in the database, so the backup carries them.
CREATE TABLE content_images (
    id          INTEGER PRIMARY KEY,
    sha256      TEXT NOT NULL UNIQUE CHECK (length(sha256) = 64),
    media_type  TEXT NOT NULL
        CHECK (media_type IN ('image/png', 'image/jpeg', 'image/gif', 'image/webp')),
    bytes       BLOB NOT NULL CHECK (length(bytes) BETWEEN 1 AND 5242880),
    uploader_id INTEGER REFERENCES staff_accounts (id),
    uploaded_at INTEGER NOT NULL
) STRICT;
