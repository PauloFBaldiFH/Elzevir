-- SPDX-License-Identifier: GPL-3.0-or-later
-- The Items kept in a kit (docs/specs/circulation/kits.md, items 14 to 22). An Item is in one
-- kit at most; neither is deleted while it is.
CREATE TABLE IF NOT EXISTS kit_items (
    item_id       INTEGER PRIMARY KEY REFERENCES items(id),
    kit_id        INTEGER NOT NULL REFERENCES items(id),
    since         TEXT NOT NULL,
    -- The day a count first missed it.
    missing_since TEXT,
    CHECK (item_id <> kit_id)
) STRICT;
CREATE INDEX IF NOT EXISTS kit_items_by_kit ON kit_items(kit_id);

-- An Item in a kit is as far from its own shelf as one that is lent. The day is that of the
-- kit's loan, and none while the kit is here.
DROP VIEW IF EXISTS items_out;
CREATE VIEW items_out (item_id, due) AS
    SELECT item_id, due FROM loans
    UNION ALL
    SELECT item_id, due FROM interlibrary_sendings WHERE ended_at IS NULL
    UNION ALL
    SELECT k.item_id, (SELECT l.due FROM loans l WHERE l.item_id = k.kit_id) FROM kit_items k;

CREATE TRIGGER IF NOT EXISTS kit_item_added AFTER INSERT ON kit_items BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
    DELETE FROM items_not_found WHERE item_id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS kit_item_removed AFTER DELETE ON kit_items BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;
