-- SPDX-License-Identifier: GPL-3.0-or-later
-- The Items a branch looked for to fill a hold and did not find
-- (docs/adr/0033-which-branch-pulls-a-hold.md, item 5; docs/specs/circulation/holds-to-pull.md,
-- items 24 to 27). The mark goes away when the barcode is read anywhere, or when the Item
-- becomes lost or withdrawn, which the triggers see whichever command does it.
CREATE TABLE IF NOT EXISTS items_not_found (
    item_id INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
    noted_at TEXT NOT NULL,
    -- The account, or none when the server's own command line said it.
    noted_by INTEGER
) STRICT;
CREATE TRIGGER IF NOT EXISTS designation_not_found AFTER INSERT ON items_not_found BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS designation_found_again AFTER DELETE ON items_not_found BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;
CREATE TRIGGER IF NOT EXISTS found_by_loan AFTER INSERT ON loans BEGIN
    DELETE FROM items_not_found WHERE item_id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS found_by_transfer AFTER INSERT ON transfers BEGIN
    DELETE FROM items_not_found WHERE item_id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS found_by_inventory AFTER UPDATE OF last_seen ON items BEGIN
    DELETE FROM items_not_found WHERE item_id = NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS not_found_no_more AFTER UPDATE OF lost, withdrawn ON items
    WHEN NEW.lost <> 0 OR NEW.withdrawn <> 0 BEGIN
    DELETE FROM items_not_found WHERE item_id = NEW.id;
END;
