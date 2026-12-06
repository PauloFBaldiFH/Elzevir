-- SPDX-License-Identifier: GPL-3.0-or-later
-- 127: a content is written in Markdown, as every content before, or as a document of
-- blocks, which only a page may be (docs/specs/interface/page-builder.md, items 10 and
-- 17). The document is JSON that the database checks is well formed; the server reads it
-- into a typed value that refuses anything unknown. Every stored content stays Markdown.
ALTER TABLE contents ADD COLUMN format TEXT NOT NULL DEFAULT 'markdown'
    CHECK (format = 'markdown' OR (format = 'blocks' AND kind = 'page' AND json_valid(body)));
