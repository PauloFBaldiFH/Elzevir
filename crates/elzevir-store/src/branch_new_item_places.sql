-- SPDX-License-Identifier: GPL-3.0-or-later
-- 254: the shelving place where the new Items of a branch start (docs/specs/catalog/items.md,
-- item 44), one of the branch's own. The switch from Koha fills it from
-- `NewItemsDefaultLocation`. A place chosen here is in use, so the registries do not delete
-- it. `IF NOT EXISTS`, so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS branch_new_item_places (
    branch_id      INTEGER PRIMARY KEY REFERENCES branches (id) ON DELETE CASCADE,
    sublocation_id INTEGER NOT NULL REFERENCES sublocations (id)
) STRICT;
CREATE INDEX IF NOT EXISTS branch_new_item_places_by_place
    ON branch_new_item_places (sublocation_id);
