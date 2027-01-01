-- SPDX-License-Identifier: GPL-3.0-or-later
-- The lists of values that the record templates offer for a field
-- (docs/specs/catalog/record-templates.md, item 22). A record keeps the text it was given,
-- and nothing here is part of one.

CREATE TABLE IF NOT EXISTS value_lists (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL CHECK (name <> ''),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE IF NOT EXISTS value_list_values (
    list_id  INTEGER NOT NULL REFERENCES value_lists (id) ON DELETE CASCADE,
    -- The library's order, from 1.
    position INTEGER NOT NULL,
    value    TEXT NOT NULL CHECK (value <> ''),
    PRIMARY KEY (list_id, position),
    UNIQUE (list_id, value)
) STRICT, WITHOUT ROWID;
