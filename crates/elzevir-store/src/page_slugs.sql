-- SPDX-License-Identifier: GPL-3.0-or-later
-- 118: the address name of a page (docs/specs/interface/page-builder.md, items 1 and 6).
-- The column comes first and is filled by `contents::backfill_slugs`, since a name is made
-- from the title by Unicode decomposition, which SQL cannot do; migration 119 then
-- rebuilds the table with the rules.
ALTER TABLE contents ADD COLUMN slug TEXT;
