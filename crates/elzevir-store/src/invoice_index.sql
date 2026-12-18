-- SPDX-License-Identifier: GPL-3.0-or-later
-- 211: invoices in the acquisitions' search index (docs/specs/acquisitions/receiving.md,
-- item 10). Triggers note every invoice added, removed or changed in what staff search it
-- by (its number and vendor), the invoices a line is received on or leaves, and the
-- invoices of a vendor renamed, whichever command or switch makes it; the command handler
-- turns the notes into reindex effects before the command commits and empties the table,
-- as `order_line_changes` does for lines. A record's title, author, publisher and ISBNs
-- reach its invoices through the catalog's own reindex effects. The invoices already
-- stored are queued once, so the index finds them in the outbox. The notes have no key,
-- as `order_line_changes`, and are read without repeats.
CREATE TABLE IF NOT EXISTS invoice_changes (
    invoice_id INTEGER NOT NULL
) STRICT;
CREATE TRIGGER IF NOT EXISTS invoice_index_added AFTER INSERT ON invoices BEGIN
    INSERT INTO invoice_changes (invoice_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS invoice_index_changed
    AFTER UPDATE OF number, vendor_id ON invoices BEGIN
    INSERT INTO invoice_changes (invoice_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS invoice_index_removed AFTER DELETE ON invoices BEGIN
    INSERT INTO invoice_changes (invoice_id) VALUES (OLD.id);
END;
CREATE TRIGGER IF NOT EXISTS invoice_index_line_received
    AFTER INSERT ON order_line_receipts WHEN NEW.invoice_id IS NOT NULL BEGIN
    INSERT INTO invoice_changes (invoice_id) VALUES (NEW.invoice_id);
END;
CREATE TRIGGER IF NOT EXISTS invoice_index_line_moved
    AFTER UPDATE OF invoice_id ON order_line_receipts BEGIN
    INSERT INTO invoice_changes (invoice_id)
        SELECT OLD.invoice_id WHERE OLD.invoice_id IS NOT NULL
        UNION ALL SELECT NEW.invoice_id WHERE NEW.invoice_id IS NOT NULL;
END;
CREATE TRIGGER IF NOT EXISTS invoice_index_line_left
    AFTER DELETE ON order_line_receipts WHEN OLD.invoice_id IS NOT NULL BEGIN
    INSERT INTO invoice_changes (invoice_id) VALUES (OLD.invoice_id);
END;
CREATE TRIGGER IF NOT EXISTS invoice_index_vendor_renamed
    AFTER UPDATE OF name ON vendors BEGIN
    INSERT INTO invoice_changes (invoice_id)
        SELECT id FROM invoices WHERE vendor_id = NEW.id;
END;
INSERT INTO effect_outbox (audit_seq, kind, payload)
    SELECT (SELECT max(seq) FROM audit_log), 'acquisitions.reindex_invoice',
           json_object('invoice', id)
    FROM invoices WHERE EXISTS (SELECT 1 FROM audit_log) ORDER BY id;
