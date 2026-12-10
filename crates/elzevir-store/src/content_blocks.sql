-- SPDX-License-Identifier: GPL-3.0-or-later
-- 112: home page blocks, a third kind of content with a place and no days
-- (docs/specs/interface/appearance.md, items 10 to 13). SQLite cannot change a CHECK, so
-- `contents` is rebuilt; no table refers to it, and its ids stay, as `koha_keys` keeps
-- them. A block's audience is its place's interface.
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
    CHECK ((kind = 'news') = (published_on IS NOT NULL)),
    CHECK (kind = 'news' OR expires_on IS NULL),
    CHECK ((kind = 'block') = (place IS NOT NULL)),
    CHECK (place IS NULL OR audience = CASE WHEN place LIKE 'staff%' THEN 'staff' ELSE 'opac' END)
) STRICT;
INSERT INTO contents_new (id, kind, title, body, audience, branch_id, published_on,
                          expires_on, position, author_id, updated_at, row_version)
    SELECT id, kind, title, body, audience, branch_id, published_on, expires_on, position,
           author_id, updated_at, row_version
    FROM contents;
DROP TABLE contents;
ALTER TABLE contents_new RENAME TO contents;
