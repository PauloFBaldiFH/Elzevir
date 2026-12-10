-- SPDX-License-Identifier: GPL-3.0-or-later
-- Searches the team saves under a name (docs/specs/catalog/advanced-search.md, items 54
-- to 56): the listing's address parameters, `q=…&f=…`, without its path. Written only
-- by `catalog.change_saved_search`.
CREATE TABLE saved_searches (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    address     TEXT NOT NULL CHECK (length(address) BETWEEN 1 AND 2000),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
