-- SPDX-License-Identifier: GPL-3.0-or-later
-- 307: what a news item, page or area entry says in other languages
-- (docs/specs/opac/language.md, item 16), one row for each content and language; its own
-- text stays in `contents`. Removing a content removes these. A later migration that
-- rebuilds `contents` must keep these rows aside first, as migration 145 does for
-- `page_former_slugs`, since the rebuild's DROP would cascade here; and one that rewrites
-- stored block documents rewrites these bodies too.
CREATE TABLE IF NOT EXISTS content_translations (
    content_id  INTEGER NOT NULL REFERENCES contents (id) ON DELETE CASCADE,
    language    TEXT NOT NULL,
    title       TEXT NOT NULL,
    format      TEXT NOT NULL CHECK (format IN ('markdown', 'blocks')),
    body        TEXT NOT NULL CHECK (format = 'markdown' OR json_valid(body)),
    author_id   INTEGER REFERENCES staff_accounts (id),
    updated_at  INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (content_id, language)
) WITHOUT ROWID;
