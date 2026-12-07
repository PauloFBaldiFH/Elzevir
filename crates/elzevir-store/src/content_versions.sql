-- SPDX-License-Identifier: GPL-3.0-or-later
-- 147: the history of a page (docs/specs/interface/page-builder.md, item 35). Each save
-- of a page keeps what it said before (title, format and body) with who wrote it and
-- when, up to 20 versions per page; the writer drops the oldest. Removing a page removes
-- its history. A later migration that rebuilds `contents` must keep these rows aside
-- first, as migration 145 does for `page_former_slugs`, since the rebuild's DROP would
-- cascade here; and one that rewrites stored block documents rewrites these bodies too.
CREATE TABLE content_versions (
    id        INTEGER PRIMARY KEY,
    page_id   INTEGER NOT NULL REFERENCES contents (id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    format    TEXT NOT NULL CHECK (format IN ('markdown', 'blocks')),
    body      TEXT NOT NULL CHECK (format = 'markdown' OR json_valid(body)),
    author_id INTEGER REFERENCES staff_accounts (id),
    saved_at  INTEGER NOT NULL
);

CREATE INDEX content_versions_by_page ON content_versions (page_id, id);
