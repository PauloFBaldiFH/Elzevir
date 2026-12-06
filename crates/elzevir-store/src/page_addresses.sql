-- SPDX-License-Identifier: GPL-3.0-or-later
-- 119: every page has one address name, unique among pages, and news and blocks have
-- none; a page's former names answer with a redirect to its current one
-- (docs/specs/interface/page-builder.md, items 1, 2 and 6). SQLite cannot add a CHECK, so
-- `contents` is rebuilt as in migration 112, keeping its ids.
CREATE TABLE contents_new (
    id           INTEGER PRIMARY KEY,
    kind         TEXT NOT NULL CHECK (kind IN ('news', 'page', 'block')),
    title        TEXT NOT NULL,
    body         TEXT NOT NULL,
    audience     TEXT NOT NULL CHECK (audience IN ('staff', 'opac', 'both')),
    place        TEXT CHECK (place IN ('opac_home', 'opac_footer', 'opac_sign_in',
                                       'staff_home', 'staff_sign_in')),
    branch_id    INTEGER REFERENCES branches (id),
    published_on TEXT,
    expires_on   TEXT,
    position     INTEGER CHECK (position BETWEEN 1 AND 9999),
    author_id    INTEGER REFERENCES staff_accounts (id),
    updated_at   INTEGER NOT NULL,
    row_version  INTEGER NOT NULL DEFAULT 1,
    slug         TEXT CHECK (length(slug) BETWEEN 1 AND 80 AND slug NOT GLOB '*[^a-z0-9-]*'
                             AND slug GLOB '*[^0-9]*' AND slug NOT GLOB '-*'
                             AND slug NOT GLOB '*-' AND slug NOT GLOB '*--*'),
    CHECK ((kind = 'news') = (published_on IS NOT NULL)),
    CHECK (kind = 'news' OR expires_on IS NULL),
    CHECK ((kind = 'block') = (place IS NOT NULL)),
    CHECK (place IS NULL OR audience = CASE WHEN place LIKE 'staff%' THEN 'staff' ELSE 'opac' END),
    CHECK ((kind = 'page') = (slug IS NOT NULL))
) STRICT;
INSERT INTO contents_new (id, kind, title, body, audience, place, branch_id, published_on,
                          expires_on, position, author_id, updated_at, row_version, slug)
    SELECT id, kind, title, body, audience, place, branch_id, published_on, expires_on,
           position, author_id, updated_at, row_version, slug
    FROM contents;
DROP TABLE contents;
ALTER TABLE contents_new RENAME TO contents;
CREATE UNIQUE INDEX contents_by_slug ON contents (slug) WHERE slug IS NOT NULL;
CREATE TABLE page_former_slugs (
    slug    TEXT PRIMARY KEY,
    page_id INTEGER NOT NULL REFERENCES contents (id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX page_former_slugs_by_page ON page_former_slugs (page_id);
