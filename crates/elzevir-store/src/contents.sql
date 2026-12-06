-- SPDX-License-Identifier: GPL-3.0-or-later
-- 108: the news and pages the library publishes (docs/specs/interface/news-and-pages.md,
-- items 1 to 7). Only news have days: a publication day and maybe an expiry day. The
-- news and pages permission leaves administration, so every account and profile with
-- administration keeps writing them (item 6).
CREATE TABLE contents (
    id           INTEGER PRIMARY KEY,
    kind         TEXT NOT NULL CHECK (kind IN ('news', 'page')),
    title        TEXT NOT NULL,
    body         TEXT NOT NULL,
    audience     TEXT NOT NULL CHECK (audience IN ('staff', 'opac', 'both')),
    branch_id    INTEGER REFERENCES branches (id),
    published_on TEXT,
    expires_on   TEXT,
    position     INTEGER CHECK (position BETWEEN 1 AND 9999),
    author_id    INTEGER REFERENCES staff_accounts (id),
    updated_at   INTEGER NOT NULL,
    row_version  INTEGER NOT NULL DEFAULT 1,
    CHECK ((kind = 'news') = (published_on IS NOT NULL)),
    CHECK (kind = 'news' OR expires_on IS NULL)
) STRICT;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'news_and_pages' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'news_and_pages' FROM staff_profile_permissions
    WHERE permission = 'administration';
