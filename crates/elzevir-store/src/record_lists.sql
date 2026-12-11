-- SPDX-License-Identifier: GPL-3.0-or-later
-- 154: lists of Instances (docs/specs/opac/lists.md, items 1 to 5 and 8). A list belongs
-- to the library (no patron), which staff publish in the OPAC, or to one patron, whose
-- lists are private (task 9.8, part b); Koha keeps both in `virtualshelves`. Deleting an
-- Instance deletes its entries, as Koha's `virtualshelfcontents` cascade does. The library
-- lists permission leaves cataloguing, so every account and profile that catalogues keeps
-- the work (item 8).
CREATE TABLE record_lists (
    id             INTEGER PRIMARY KEY,
    patron_id      INTEGER REFERENCES patrons (id),
    name           TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    sort           TEXT NOT NULL CHECK (sort IN ('title', 'author', 'date', 'call_number', 'added')),
    published      INTEGER NOT NULL DEFAULT 0 CHECK (published IN (0, 1)),
    sharees_change INTEGER NOT NULL DEFAULT 0 CHECK (sharees_change IN (0, 1)),
    created_at     INTEGER NOT NULL,
    changed_at     INTEGER NOT NULL,
    row_version    INTEGER NOT NULL DEFAULT 1,
    -- Only library lists are published, and only patron lists are shared.
    CHECK (patron_id IS NULL OR published = 0),
    CHECK (patron_id IS NOT NULL OR sharees_change = 0)
) STRICT;
CREATE INDEX record_lists_by_patron ON record_lists (patron_id, name COLLATE NOCASE);
-- The number of an entry orders entries added in the same second, the one added last
-- first, as the sort by date added shows them (item 3).
CREATE TABLE record_list_entries (
    id          INTEGER PRIMARY KEY,
    list_id     INTEGER NOT NULL REFERENCES record_lists (id) ON DELETE CASCADE,
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    added_at    INTEGER NOT NULL,
    added_by    INTEGER REFERENCES patrons (id),
    UNIQUE (list_id, instance_id)
) STRICT;
CREATE INDEX record_list_entries_by_instance ON record_list_entries (instance_id);
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'public_lists' FROM staff_permissions
    WHERE permission = 'cataloguing';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'public_lists' FROM staff_profile_permissions
    WHERE permission = 'cataloguing';
