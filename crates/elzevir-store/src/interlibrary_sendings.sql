-- SPDX-License-Identifier: GPL-3.0-or-later
-- The books of ours that went to a partner library
-- (docs/specs/circulation/interlibrary-loan.md, section 5). It is no loan, for a partner is
-- no patron, and the Item is as far from its shelf as one that is lent.
CREATE TABLE IF NOT EXISTS interlibrary_sendings (
    request_id INTEGER PRIMARY KEY REFERENCES interlibrary_requests(id) ON DELETE CASCADE,
    item_id    INTEGER REFERENCES items(id) ON DELETE SET NULL,
    barcode    TEXT NOT NULL,
    sent_at    TEXT NOT NULL,
    -- The end of the day we want it back, written as that of a loan.
    due        TEXT NOT NULL,
    -- When it came back, or when the library gave it up.
    ended_at   TEXT,
    -- The branch it came back to; none when it was given up.
    ended_branch INTEGER REFERENCES branches(id)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS interlibrary_sendings_away
    ON interlibrary_sendings(item_id) WHERE ended_at IS NULL;
CREATE INDEX IF NOT EXISTS interlibrary_sendings_by_item ON interlibrary_sendings(item_id);

-- Every Item that somebody has, and until when: the one place that says it, for whoever
-- asks if an Item is on its shelf and not who has it.
CREATE VIEW IF NOT EXISTS items_out (item_id, due) AS
    SELECT item_id, due FROM loans
    UNION ALL
    SELECT item_id, due FROM interlibrary_sendings WHERE ended_at IS NULL;

CREATE TRIGGER IF NOT EXISTS sending_added AFTER INSERT ON interlibrary_sendings BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
    DELETE FROM items_not_found WHERE item_id = NEW.item_id;
END;
CREATE TRIGGER IF NOT EXISTS sending_changed
AFTER UPDATE OF item_id, ended_at ON interlibrary_sendings BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
    INSERT OR IGNORE INTO designation_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
    DELETE FROM items_not_found WHERE item_id = NEW.item_id;
END;
