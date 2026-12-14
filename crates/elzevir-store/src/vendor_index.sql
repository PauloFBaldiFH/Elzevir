-- SPDX-License-Identifier: GPL-3.0-or-later
-- 188: vendors in the acquisitions' search index (docs/specs/acquisitions/vendors.md,
-- item 24). Triggers note every vendor added, removed or changed in its name, its
-- activity or its other names, whichever command or switch makes it; the command handler
-- turns the notes into reindex effects before the command commits and empties the table,
-- as `suggestion_changes` does for suggestions. The vendors already stored are queued
-- once, so the index finds them in the outbox.
CREATE TABLE IF NOT EXISTS vendor_changes (
    vendor_id INTEGER PRIMARY KEY
) STRICT;
CREATE TRIGGER IF NOT EXISTS vendor_index_added AFTER INSERT ON vendors BEGIN
    INSERT OR IGNORE INTO vendor_changes (vendor_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS vendor_index_changed AFTER UPDATE OF name, active ON vendors BEGIN
    INSERT OR IGNORE INTO vendor_changes (vendor_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS vendor_index_removed AFTER DELETE ON vendors BEGIN
    INSERT OR IGNORE INTO vendor_changes (vendor_id) VALUES (OLD.id);
END;
CREATE TRIGGER IF NOT EXISTS vendor_index_other_name_added
    AFTER INSERT ON vendor_other_names BEGIN
    INSERT OR IGNORE INTO vendor_changes (vendor_id) VALUES (NEW.vendor_id);
END;
CREATE TRIGGER IF NOT EXISTS vendor_index_other_name_changed
    AFTER UPDATE ON vendor_other_names BEGIN
    INSERT OR IGNORE INTO vendor_changes (vendor_id) VALUES (NEW.vendor_id);
END;
CREATE TRIGGER IF NOT EXISTS vendor_index_other_name_removed
    AFTER DELETE ON vendor_other_names BEGIN
    INSERT OR IGNORE INTO vendor_changes (vendor_id) VALUES (OLD.vendor_id);
END;
INSERT INTO effect_outbox (audit_seq, kind, payload)
    SELECT (SELECT max(seq) FROM audit_log), 'acquisitions.reindex_vendor',
           json_object('vendor', id)
    FROM vendors WHERE EXISTS (SELECT 1 FROM audit_log) ORDER BY id;
