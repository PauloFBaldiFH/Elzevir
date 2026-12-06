-- SPDX-License-Identifier: GPL-3.0-or-later
-- 133: purchase suggestions in the acquisitions' search index
-- (docs/specs/acquisitions/suggestions.md, item 25). Triggers note every suggestion added,
-- removed or changed in what the index holds, whichever command or switch makes it; the
-- command handler turns the notes into reindex effects before the command commits and
-- empties the table, as `availability_changes` does for the catalog. The suggestions
-- already stored are queued once, so a new index finds them in the outbox.
CREATE TABLE IF NOT EXISTS suggestion_changes (
    suggestion_id INTEGER PRIMARY KEY
) STRICT;
CREATE TRIGGER IF NOT EXISTS suggestion_index_added AFTER INSERT ON suggestions BEGIN
    INSERT OR IGNORE INTO suggestion_changes (suggestion_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS suggestion_index_changed
    AFTER UPDATE OF title, author, publisher, series, isbn, status, branch_id, archived
    ON suggestions BEGIN
    INSERT OR IGNORE INTO suggestion_changes (suggestion_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS suggestion_index_removed AFTER DELETE ON suggestions BEGIN
    INSERT OR IGNORE INTO suggestion_changes (suggestion_id) VALUES (OLD.id);
END;
INSERT INTO effect_outbox (audit_seq, kind, payload)
    SELECT (SELECT max(seq) FROM audit_log), 'acquisitions.reindex_suggestion',
           json_object('suggestion', id)
    FROM suggestions WHERE EXISTS (SELECT 1 FROM audit_log) ORDER BY id;
