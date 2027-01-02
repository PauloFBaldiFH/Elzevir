-- SPDX-License-Identifier: GPL-3.0-or-later
-- Where the staff took an Item for some days (docs/specs/catalog/temporary-places.md; ADR
-- 0039). The Item keeps its own location in `items`; the program compares the days with
-- today, so nothing has to be put back when they end.
CREATE TABLE IF NOT EXISTS item_temporary_places (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id        INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    sublocation_id INTEGER NOT NULL REFERENCES sublocations (id),
    reason         TEXT NOT NULL CHECK (trim(reason) <> '' AND length(reason) <= 200),
    first_day      TEXT NOT NULL,
    last_day       TEXT,
    -- When somebody said the Item was back on its shelf, after the last day.
    put_back_on    TEXT,
    -- Whether the record was last sent to the search index with this place as the Item's.
    in_search      INTEGER NOT NULL DEFAULT 0 CHECK (in_search IN (0, 1)),
    CHECK (last_day IS NULL OR first_day <= last_day)
) STRICT;
CREATE INDEX IF NOT EXISTS item_temporary_places_by_item ON item_temporary_places (item_id);
CREATE INDEX IF NOT EXISTS item_temporary_places_by_place
    ON item_temporary_places (sublocation_id);
