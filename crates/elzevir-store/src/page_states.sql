-- SPDX-License-Identifier: GPL-3.0-or-later
-- 120: a page is a draft or published, may have a window of days, and is linked from its
-- home's list, the OPAC footer, both or neither (docs/specs/interface/page-builder.md,
-- items 3 to 6). SQLite cannot change a CHECK, so `contents` is rebuilt as in migration
-- 119, keeping its ids; every page written before is published, without a window, in its
-- home's list and not in the footer, so no reader sees a change. Dropping `contents`
-- deletes the former names that follow it, so they are kept aside and put back.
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
                          state, on_home, in_footer)
    SELECT id, kind, title, body, audience, place, branch_id, published_on, expires_on,
           position, author_id, updated_at, row_version, slug,
           CASE WHEN kind = 'page' THEN 'published' END,
           CASE WHEN kind = 'page' THEN 1 END,
           CASE WHEN kind = 'page' THEN 0 END
    FROM contents;
DROP TABLE contents;
ALTER TABLE contents_new RENAME TO contents;
CREATE UNIQUE INDEX contents_by_slug ON contents (slug) WHERE slug IS NOT NULL;
INSERT INTO page_former_slugs (slug, page_id) SELECT slug, page_id FROM kept_former_slugs;
DROP TABLE kept_former_slugs;
