-- SPDX-License-Identifier: GPL-3.0-or-later
-- The branch that pulls for each hold in the queue (docs/adr/0033-which-branch-pulls-a-hold.md;
-- docs/specs/circulation/holds-to-pull.md, items 16 to 20), with what chose it and when. A hold
-- no branch can send has none, and says why.
CREATE TABLE IF NOT EXISTS hold_designations (
    hold_id INTEGER PRIMARY KEY REFERENCES holds (id) ON DELETE CASCADE,
    branch_id INTEGER REFERENCES branches (id) ON DELETE CASCADE,
    reason TEXT NOT NULL,
    chosen_at TEXT NOT NULL,
    CHECK ((branch_id IS NULL) = (reason IN ('no_copy', 'closed', 'taken')))
) STRICT;
CREATE INDEX IF NOT EXISTS hold_designations_by_branch ON hold_designations (branch_id);
-- The Instances whose holds or Items changed during the command being written. Triggers note
-- every change, whichever command makes it, so none is forgotten; the command handler turns
-- the notes into effects before the command commits and empties the table.
CREATE TABLE IF NOT EXISTS designation_changes (
    instance_id INTEGER PRIMARY KEY
) STRICT;
CREATE TRIGGER IF NOT EXISTS designation_hold_added AFTER INSERT ON holds BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        VALUES (NEW.instance_id);
END;
CREATE TRIGGER IF NOT EXISTS designation_hold_changed AFTER UPDATE OF instance_id, item_id, pickup_id, priority, found, suspended, starts_on
    ON holds BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        VALUES (OLD.instance_id), (NEW.instance_id);
END;
CREATE TRIGGER IF NOT EXISTS designation_hold_removed AFTER DELETE ON holds BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        VALUES (OLD.instance_id);
END;
CREATE TRIGGER IF NOT EXISTS designation_item_added AFTER INSERT ON items BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        VALUES (NEW.instance_id);
END;
CREATE TRIGGER IF NOT EXISTS designation_item_changed AFTER UPDATE OF instance_id, home_branch, holding_branch, policy_id, not_for_loan,
    damaged, lost, withdrawn ON items BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        VALUES (OLD.instance_id), (NEW.instance_id);
END;
CREATE TRIGGER IF NOT EXISTS designation_item_removed AFTER DELETE ON items BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        VALUES (OLD.instance_id);
END;
CREATE TRIGGER IF NOT EXISTS designation_loan_added AFTER INSERT ON loans BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS designation_loan_removed AFTER DELETE ON loans BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;
CREATE TRIGGER IF NOT EXISTS designation_transfer_added AFTER INSERT ON transfers BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS designation_transfer_changed AFTER UPDATE OF arrived_at ON transfers BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS designation_transfer_removed AFTER DELETE ON transfers BEGIN
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;
-- A hold set aside has its Item, and so no branch that pulls.
CREATE TRIGGER IF NOT EXISTS designation_ends AFTER UPDATE OF found ON holds
    WHEN NEW.found IS NOT NULL BEGIN
    DELETE FROM hold_designations WHERE hold_id = NEW.id;
END;
