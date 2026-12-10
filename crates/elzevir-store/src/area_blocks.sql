-- SPDX-License-Identifier: GPL-3.0-or-later
-- 145: an entry of the OPAC home, staff home or OPAC footer area may be written in blocks
-- as a page may (docs/specs/interface/page-builder.md, item 32); which block types the
-- footer takes is the server's rule. SQLite cannot change a CHECK, so `contents` is
-- rebuilt as in migration 124, keeping its ids, its rows and the former names of pages,
-- which dropping `contents` would delete.
CREATE TEMP TABLE kept_former_slugs AS SELECT slug, page_id FROM page_former_slugs;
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
    state        TEXT CHECK (state IN ('draft', 'published')),
    on_home      INTEGER CHECK (on_home IN (0, 1)),
    in_footer    INTEGER CHECK (in_footer IN (0, 1)),
    -- Migration 129's rule, widened: a page or an entry of the home areas or the
    -- footer may be blocks; news and the sign-in areas stay Markdown.
    format       TEXT NOT NULL DEFAULT 'markdown'
        CHECK (format = 'markdown'
               OR (format = 'blocks' AND json_valid(body)
                   AND (kind = 'page'
                        OR coalesce(place, '') IN ('opac_home', 'staff_home', 'opac_footer')))),
    CHECK (kind <> 'news' OR published_on IS NOT NULL),
    CHECK (kind <> 'block' OR (published_on IS NULL AND expires_on IS NULL)),
    CHECK (published_on IS NULL OR expires_on IS NULL OR expires_on >= published_on),
    CHECK ((kind = 'block') = (place IS NOT NULL)),
    CHECK (place IS NULL OR audience = CASE WHEN place LIKE 'staff%' THEN 'staff' ELSE 'opac' END),
    CHECK ((kind = 'page') = (slug IS NOT NULL)),
    CHECK ((kind = 'page') = (state IS NOT NULL)),
    CHECK ((kind = 'page') = (on_home IS NOT NULL)),
    CHECK ((kind = 'page') = (in_footer IS NOT NULL)),
    -- The footer is drawn the same for every OPAC reader (item 5).
    CHECK (in_footer IS NOT 1 OR (audience <> 'staff' AND branch_id IS NULL))
) STRICT;
INSERT INTO contents_new (id, kind, title, body, audience, place, branch_id, published_on,
                          expires_on, position, author_id, updated_at, row_version, slug,
                          state, on_home, in_footer, format)
    SELECT id, kind, title, body, audience, place, branch_id, published_on, expires_on,
           position, author_id, updated_at, row_version, slug, state, on_home, in_footer, format
    FROM contents;
DROP TABLE contents;
ALTER TABLE contents_new RENAME TO contents;
CREATE UNIQUE INDEX contents_by_slug ON contents (slug) WHERE slug IS NOT NULL;
INSERT INTO page_former_slugs (slug, page_id) SELECT slug, page_id FROM kept_former_slugs;
DROP TABLE kept_former_slugs;
