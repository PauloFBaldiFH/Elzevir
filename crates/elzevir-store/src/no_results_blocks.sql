-- SPDX-License-Identifier: GPL-3.0-or-later
-- 353: a new place for blocks, under a search of the OPAC that found nothing
-- (docs/specs/opac/searches-without-result.md, item 23; Koha's `OPACNoResultsFound`).
-- SQLite cannot change a CHECK, so `contents` is rebuilt as in migration 194, keeping its
-- ids and rows; the former names of pages, their history and what the contents say in other
-- languages, which dropping `contents` would delete, are kept aside and put back.
CREATE TEMP TABLE kept_former_slugs AS SELECT slug, page_id FROM page_former_slugs;
CREATE TEMP TABLE kept_content_versions AS
    SELECT id, page_id, title, format, body, author_id, saved_at FROM content_versions;
CREATE TEMP TABLE kept_content_translations AS
    SELECT content_id, language, title, format, body, author_id, updated_at, row_version
    FROM content_translations;
CREATE TABLE contents_new (
    id           INTEGER PRIMARY KEY,
    kind         TEXT NOT NULL CHECK (kind IN ('news', 'page', 'block')),
    title        TEXT NOT NULL,
    body         TEXT NOT NULL,
    audience     TEXT NOT NULL CHECK (audience IN ('staff', 'opac', 'both')),
    place        TEXT CHECK (place IN ('opac_home', 'opac_footer', 'opac_sign_in',
                                       'opac_no_results', 'staff_home', 'staff_sign_in',
                                       'staff_routing_slip')),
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
    -- Migration 145's rule: a page or an entry of the home areas or the footer may be
    -- blocks; news, the sign-in areas, the text of an empty search and the
    -- routing slip stay Markdown.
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
INSERT OR IGNORE INTO page_former_slugs (slug, page_id) SELECT slug, page_id FROM kept_former_slugs;
DROP TABLE kept_former_slugs;
INSERT OR IGNORE INTO content_versions (id, page_id, title, format, body, author_id, saved_at)
    SELECT id, page_id, title, format, body, author_id, saved_at FROM kept_content_versions;
DROP TABLE kept_content_versions;
INSERT OR IGNORE INTO content_translations (content_id, language, title, format, body, author_id,
                                            updated_at, row_version)
    SELECT content_id, language, title, format, body, author_id, updated_at, row_version
    FROM kept_content_translations;
DROP TABLE kept_content_translations;
