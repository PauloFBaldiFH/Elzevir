-- SPDX-License-Identifier: GPL-3.0-or-later
-- The desk changes an Item without touching its record (docs/specs/opac/oai-pmh.md,
-- item 15b): while the Items go out, the record's datestamp follows. Run again, it adds
-- only what is missing.
CREATE TRIGGER IF NOT EXISTS harvest_items_changed
    AFTER UPDATE OF lost, damaged, withdrawn, not_for_loan, restricted, holding_branch ON items
    WHEN (SELECT harvest_items FROM catalog_settings WHERE id = 1) = 1
        AND (OLD.lost <> NEW.lost OR OLD.damaged <> NEW.damaged
            OR OLD.withdrawn <> NEW.withdrawn OR OLD.not_for_loan <> NEW.not_for_loan
            OR OLD.restricted <> NEW.restricted OR OLD.holding_branch <> NEW.holding_branch)
BEGIN
    UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
        WHERE instance_id = NEW.instance_id;
END;
