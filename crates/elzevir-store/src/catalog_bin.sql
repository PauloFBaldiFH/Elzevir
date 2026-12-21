-- SPDX-License-Identifier: GPL-3.0-or-later
-- The bin of the catalog (evolution roadmap item W3-02; ADR 0026; docs/specs/catalog/
-- record-bin.md, items 1 to 10). A deleted Hub, Work, Instance or Item keeps its image, as
-- versioned JSON, from which it is restored. A deleted Work and a deleted Hub get tables of
-- their own; `deleted_instances` and `deleted_items` get the columns that
-- `record_bin::add_columns` adds when missing. Every step can run again.
CREATE TABLE IF NOT EXISTS deleted_works (
    id         INTEGER PRIMARY KEY,
    title      TEXT NOT NULL,
    image      TEXT CHECK (image IS NULL OR json_valid(image)),
    -- The audit entry of the command: everything it deleted is one deletion.
    audit_seq  INTEGER,
    deleted_at TEXT NOT NULL,
    -- No reference: the staff account may go, the record of the deletion stays.
    deleted_by INTEGER,
    purged_at  TEXT
) STRICT;
-- A Hub that became a series leaves only its number, with no image.
CREATE TABLE IF NOT EXISTS deleted_hubs (
    id         INTEGER PRIMARY KEY,
    title      TEXT NOT NULL,
    image      TEXT CHECK (image IS NULL OR json_valid(image)),
    audit_seq  INTEGER,
    deleted_at TEXT NOT NULL,
    deleted_by INTEGER,
    purged_at  TEXT
) STRICT;
-- The bytes the image of an Instance describes: the pictures of its covers, its source
-- record and its original record.
CREATE TABLE IF NOT EXISTS deleted_instance_files (
    id          INTEGER PRIMARY KEY,
    instance_id INTEGER NOT NULL REFERENCES deleted_instances (id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('picture', 'thumbnail', 'source', 'original')),
    -- The place of the cover, 0 for a record.
    position    INTEGER NOT NULL,
    content     BLOB NOT NULL,
    UNIQUE (instance_id, role, position)
) STRICT;
CREATE INDEX IF NOT EXISTS deleted_items_by_instance ON deleted_items (instance_id);

-- "Delete records" goes to who can delete a record today: who holds both "delete Items"
-- and "cataloguing" (staff-profiles.md, item 43c).
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'delete_records' FROM staff_permissions
    WHERE permission IN ('delete_items', 'cataloguing')
    GROUP BY staff_id HAVING count(*) = 2;
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'delete_records' FROM staff_profile_permissions
    WHERE permission IN ('delete_items', 'cataloguing')
    GROUP BY profile_id HAVING count(*) = 2;
