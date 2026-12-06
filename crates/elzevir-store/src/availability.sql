-- SPDX-License-Identifier: GPL-3.0-or-later
-- The Instances whose Items changed availability during the command being written, for
-- the "available now" filter (docs/specs/catalog/advanced-search.md, item 33). Triggers
-- note every change, whichever command or switch makes it; the command handler turns the
-- notes into reindex effects before the command commits and empties the table.
CREATE TABLE availability_changes (
    instance_id INTEGER PRIMARY KEY
) STRICT;
CREATE TRIGGER availability_loan_added AFTER INSERT ON loans BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER availability_loan_removed AFTER DELETE ON loans BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;
CREATE TRIGGER availability_status_changed
    AFTER UPDATE OF not_for_loan, damaged, lost, withdrawn, restricted ON items BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (NEW.instance_id);
END;
CREATE TRIGGER availability_item_moved AFTER UPDATE OF instance_id ON items BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (OLD.instance_id);
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (NEW.instance_id);
END;
CREATE TRIGGER availability_hold_added AFTER INSERT ON holds WHEN NEW.found = 'W' BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER availability_hold_changed AFTER UPDATE OF found, item_id ON holds
    WHEN OLD.found IS 'W' OR NEW.found IS 'W' BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id IN (OLD.item_id, NEW.item_id);
END;
CREATE TRIGGER availability_hold_removed AFTER DELETE ON holds WHEN OLD.found = 'W' BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;
CREATE TRIGGER availability_transfer_added AFTER INSERT ON transfers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER availability_transfer_changed AFTER UPDATE OF arrived_at ON transfers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER availability_transfer_removed AFTER DELETE ON transfers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;
