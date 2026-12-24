-- SPDX-License-Identifier: GPL-3.0-or-later
-- 331: the Works with no Instance, in an index of their own (docs/specs/catalog/moving.md,
-- item 28). Triggers note every Work that may have entered or left that state, or whose
-- title or contributors' names changed while in it, whichever command makes the change;
-- the command handler turns the notes into reindex effects before the command commits and
-- empties the table, as `authority_changes` does. `born` marks a Work stored by the same
-- command: with an Instance by its end, as in every import, it never was in the index and
-- asks for nothing. The Works already without an Instance are queued once.
CREATE TABLE IF NOT EXISTS lone_work_changes (
    work_id INTEGER PRIMARY KEY,
    born    INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TRIGGER IF NOT EXISTS lone_work_stored AFTER INSERT ON works BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id, born) VALUES (NEW.id, 1);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_retitled AFTER UPDATE OF title, sort_key ON works
    WHEN NOT EXISTS (SELECT 1 FROM instances WHERE work_id = NEW.id) BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_removed AFTER DELETE ON works BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (OLD.id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_first_instance AFTER INSERT ON instances
    WHEN NOT EXISTS (SELECT 1 FROM instances WHERE work_id = NEW.work_id AND id <> NEW.id) BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (NEW.work_id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_last_instance AFTER DELETE ON instances
    WHEN NOT EXISTS (SELECT 1 FROM instances WHERE work_id = OLD.work_id) BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (OLD.work_id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_instance_moved AFTER UPDATE OF work_id ON instances
    WHEN NEW.work_id <> OLD.work_id BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (OLD.work_id), (NEW.work_id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_contributor_added AFTER INSERT ON contributions
    WHEN NOT EXISTS (SELECT 1 FROM instances WHERE work_id = NEW.work_id) BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (NEW.work_id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_contributor_changed
    AFTER UPDATE OF agent_id, work_id ON contributions
    WHEN NOT EXISTS (SELECT 1 FROM instances WHERE work_id = NEW.work_id) BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (NEW.work_id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_contributor_removed AFTER DELETE ON contributions
    WHEN NOT EXISTS (SELECT 1 FROM instances WHERE work_id = OLD.work_id) BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id) VALUES (OLD.work_id);
END;
CREATE TRIGGER IF NOT EXISTS lone_work_contributor_renamed AFTER UPDATE OF heading ON agents BEGIN
    INSERT OR IGNORE INTO lone_work_changes (work_id)
        SELECT work_id FROM contributions c WHERE agent_id = NEW.id
           AND NOT EXISTS (SELECT 1 FROM instances WHERE work_id = c.work_id);
END;
INSERT INTO effect_outbox (audit_seq, kind, payload)
    SELECT (SELECT max(seq) FROM audit_log), 'catalog.reindex_lone_work',
           json_object('work', id)
    FROM works w WHERE NOT EXISTS (SELECT 1 FROM instances WHERE work_id = w.id)
                   AND EXISTS (SELECT 1 FROM audit_log) ORDER BY id;
