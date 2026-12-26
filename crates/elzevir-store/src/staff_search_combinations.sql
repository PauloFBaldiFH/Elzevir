-- SPDX-License-Identifier: GPL-3.0-or-later
-- The combination of fields each staff account last searched the catalog by
-- (docs/specs/catalog/advanced-search.md, item 64): the operator, field and mode of each row
-- and the order, without the words. Kept apart from `staff_preferences`, whose revision
-- guards a form: a search must not make an open form stale.
CREATE TABLE IF NOT EXISTS staff_search_combinations (
    staff_id    INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    combination TEXT NOT NULL CHECK (length(combination) BETWEEN 1 AND 400)
) STRICT;
