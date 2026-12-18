-- SPDX-License-Identifier: GPL-3.0-or-later
-- 207: order lines in the acquisitions' search index (docs/specs/acquisitions/orders.md,
-- item 23). Triggers note every line added, removed or changed in what staff search it
-- by (its basket, record, fund and status), and the lines of a basket whose name, vendor
-- or day changed or of a vendor renamed, whichever command or switch makes it; the
-- command handler turns the notes into reindex effects before the command commits and
-- empties the table, as `vendor_changes` does for vendors. A record's title and ISBNs
-- reach its lines through the catalog's own reindex effects. The lines already stored
-- are queued once, so the index finds them in the outbox.
--
-- The notes have no key and are read without repeats: with a key, `INSERT OR IGNORE` here
-- failed on the key when a record's deletion set its lines' record to null and then noted
-- the deleted record on them in the same statement chain.
CREATE TABLE IF NOT EXISTS order_line_changes (
    line_id INTEGER NOT NULL
) STRICT;
CREATE TRIGGER IF NOT EXISTS order_line_index_added AFTER INSERT ON order_lines BEGIN
    INSERT INTO order_line_changes (line_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS order_line_index_changed
    AFTER UPDATE OF basket_id, instance_id, deleted_instance_id, fund_id, status
    ON order_lines BEGIN
    INSERT INTO order_line_changes (line_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS order_line_index_removed AFTER DELETE ON order_lines BEGIN
    INSERT INTO order_line_changes (line_id) VALUES (OLD.id);
END;
CREATE TRIGGER IF NOT EXISTS order_line_index_basket_changed
    AFTER UPDATE OF name, vendor_id, created_on ON baskets BEGIN
    INSERT INTO order_line_changes (line_id)
        SELECT id FROM order_lines WHERE basket_id = NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS order_line_index_vendor_renamed
    AFTER UPDATE OF name ON vendors BEGIN
    INSERT INTO order_line_changes (line_id)
        SELECT order_lines.id FROM order_lines
        JOIN baskets ON baskets.id = order_lines.basket_id
        WHERE baskets.vendor_id = NEW.id;
END;
INSERT INTO effect_outbox (audit_seq, kind, payload)
    SELECT (SELECT max(seq) FROM audit_log), 'acquisitions.reindex_order_line',
           json_object('line', id)
    FROM order_lines WHERE EXISTS (SELECT 1 FROM audit_log) ORDER BY id;
