-- SPDX-License-Identifier: GPL-3.0-or-later
-- 137: agents and subjects in the authorities' search index (docs/specs/catalog/editing.md,
-- item 63). Triggers note every authority whose heading, variant forms or usage change,
-- whichever command or import makes the change; the command handler turns the notes into
-- reindex effects before the command commits and empties the table, as
-- `suggestion_changes` does for the acquisitions' index. The authorities already stored
-- are queued once, so a new index finds them in the outbox.
CREATE TABLE IF NOT EXISTS authority_changes (
    class TEXT NOT NULL CHECK (class IN ('agent', 'subject')),
    id    INTEGER NOT NULL,
    PRIMARY KEY (class, id)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER IF NOT EXISTS authority_index_agent_added AFTER INSERT ON agents BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_agent_renamed AFTER UPDATE OF heading ON agents BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_agent_removed AFTER DELETE ON agents BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', OLD.id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_subject_added AFTER INSERT ON subjects BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_subject_renamed AFTER UPDATE OF heading ON subjects BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_subject_removed AFTER DELETE ON subjects BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', OLD.id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_agent_variant_added AFTER INSERT ON agent_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', NEW.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_agent_variant_changed AFTER UPDATE ON agent_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        VALUES ('agent', OLD.agent_id), ('agent', NEW.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_agent_variant_removed AFTER DELETE ON agent_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', OLD.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_subject_variant_added AFTER INSERT ON subject_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', NEW.subject_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_subject_variant_changed AFTER UPDATE ON subject_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        VALUES ('subject', OLD.subject_id), ('subject', NEW.subject_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_subject_variant_removed AFTER DELETE ON subject_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', OLD.subject_id);
END;
-- An independent record's variant forms belong to its subject and, for a name, its agent.
CREATE TRIGGER IF NOT EXISTS authority_index_record_variant_added AFTER INSERT ON authority_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        SELECT 'subject', subject_id FROM authority_nodes WHERE id = NEW.node_id
        UNION ALL SELECT 'agent', agent_id FROM authority_nodes
            WHERE id = NEW.node_id AND agent_id IS NOT NULL;
END;
CREATE TRIGGER IF NOT EXISTS authority_index_record_variant_changed AFTER UPDATE ON authority_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        SELECT 'subject', subject_id FROM authority_nodes WHERE id IN (OLD.node_id, NEW.node_id)
        UNION ALL SELECT 'agent', agent_id FROM authority_nodes
            WHERE id IN (OLD.node_id, NEW.node_id) AND agent_id IS NOT NULL;
END;
CREATE TRIGGER IF NOT EXISTS authority_index_record_variant_removed AFTER DELETE ON authority_variants BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        SELECT 'subject', subject_id FROM authority_nodes WHERE id = OLD.node_id
        UNION ALL SELECT 'agent', agent_id FROM authority_nodes
            WHERE id = OLD.node_id AND agent_id IS NOT NULL;
END;
-- A merge moves an independent record, with its variant forms, to the authority kept.
CREATE TRIGGER IF NOT EXISTS authority_index_record_moved
    AFTER UPDATE OF agent_id, subject_id ON authority_nodes BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        SELECT 'subject', value FROM json_each(json_array(OLD.subject_id, NEW.subject_id))
        UNION ALL SELECT 'agent', value FROM json_each(json_array(OLD.agent_id, NEW.agent_id))
            WHERE value IS NOT NULL;
END;
-- Usage: how many Works name an authority orders the suggestions.
CREATE TRIGGER IF NOT EXISTS authority_index_contribution_added AFTER INSERT ON contributions BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', NEW.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_contribution_changed
    AFTER UPDATE OF agent_id, work_id ON contributions BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        VALUES ('agent', OLD.agent_id), ('agent', NEW.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_contribution_removed AFTER DELETE ON contributions BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', OLD.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_work_subject_added AFTER INSERT ON work_subjects BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', NEW.subject_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_work_subject_changed
    AFTER UPDATE OF subject_id, work_id ON work_subjects BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        VALUES ('subject', OLD.subject_id), ('subject', NEW.subject_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_work_subject_removed AFTER DELETE ON work_subjects BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', OLD.subject_id);
END;
INSERT INTO effect_outbox (audit_seq, kind, payload)
    SELECT (SELECT max(seq) FROM audit_log), 'authorities.reindex_authority', payload
    FROM (SELECT json_object('agent', id) AS payload FROM agents
          UNION ALL SELECT json_object('subject', id) FROM subjects WHERE uncontrolled = 0)
    WHERE EXISTS (SELECT 1 FROM audit_log);
