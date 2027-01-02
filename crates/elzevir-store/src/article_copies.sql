-- SPDX-License-Identifier: GPL-3.0-or-later
-- What only a request for a copy from our own shelves has
-- (docs/specs/circulation/article-copies.md). That a request is one of them, and the choices
-- of the library, are columns added by `interlibrary::columns`.
CREATE TABLE IF NOT EXISTS article_copies (
    request_id    INTEGER PRIMARY KEY REFERENCES interlibrary_requests(id) ON DELETE CASCADE,
    -- The record, and its title as it was: it may leave the catalog once the request ended.
    instance_id   INTEGER REFERENCES instances(id) ON DELETE SET NULL,
    title         TEXT NOT NULL,
    item_id       INTEGER REFERENCES items(id) ON DELETE SET NULL,
    format        TEXT NOT NULL CHECK (format IN ('paper', 'file')),
    chapters      TEXT NOT NULL DEFAULT '',
    contents_only INTEGER NOT NULL DEFAULT 0 CHECK (contents_only IN (0, 1)),
    -- The addresses of its files, one in each line.
    files         TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE INDEX IF NOT EXISTS article_copies_by_instance
    ON article_copies(instance_id) WHERE instance_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS article_copies_by_item
    ON article_copies(item_id) WHERE item_id IS NOT NULL;

-- The numbers the requests had in Koha, so that a second switch adds none twice. Koha counts
-- these apart from the requests to other libraries.
CREATE TABLE IF NOT EXISTS koha_article_copy_keys (
    request_id INTEGER PRIMARY KEY,
    local_id   INTEGER NOT NULL
) STRICT;

-- Who has the back office of circulation handles them, as in Koha. Running it again gives
-- nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'article_copies' FROM staff_permissions
    WHERE permission = 'circulation_back_office';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'article_copies' FROM staff_profile_permissions
    WHERE permission = 'circulation_back_office';
