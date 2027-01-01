-- SPDX-License-Identifier: GPL-3.0-or-later
-- The contributors of one edition (docs/specs/catalog/authorities.md, items 90 to 97):
-- `bf:contribution` of a `bf:Instance`. There is no main entry here: only a Work has one.
CREATE TABLE IF NOT EXISTS instance_contributions (
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    agent_id    INTEGER NOT NULL REFERENCES agents (id),
    role        INTEGER REFERENCES terms (id),
    role_term   TEXT,
    PRIMARY KEY (instance_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS instance_contributions_by_agent ON instance_contributions (agent_id);

-- The `$0` and `$1` of each, as `contribution_identifiers` of a Work.
CREATE TABLE IF NOT EXISTS instance_contribution_identifiers (
    instance_id  INTEGER NOT NULL,
    contribution INTEGER NOT NULL,
    position     INTEGER NOT NULL,
    kind         INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
    value        TEXT NOT NULL,
    PRIMARY KEY (instance_id, contribution, position),
    FOREIGN KEY (instance_id, contribution)
        REFERENCES instance_contributions (instance_id, position) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS instance_contribution_identifier_value
    ON instance_contribution_identifiers (kind, value);

-- Every use of an agent: by a Work (no Instance), or by one Instance, with its Work.
CREATE VIEW IF NOT EXISTS authority_uses (agent_id, work_id, instance_id) AS
    SELECT agent_id, work_id, NULL FROM contributions
    UNION ALL
    SELECT c.agent_id, i.work_id, c.instance_id
    FROM instance_contributions c JOIN instances i ON i.id = c.instance_id;

-- The links of each Instance that a merge of two agents changed, before and after it, as
-- `authority_merge_works`.
CREATE TABLE IF NOT EXISTS authority_merge_instances (
    merge_id    INTEGER NOT NULL REFERENCES authority_merge_undo (id),
    instance_id INTEGER NOT NULL,
    before      TEXT NOT NULL CHECK (json_valid(before)),
    after       TEXT NOT NULL CHECK (json_valid(after)),
    PRIMARY KEY (merge_id, instance_id)
) STRICT, WITHOUT ROWID;

-- Usage orders the suggestions, as the triggers of `contributions` (authority_index.sql).
CREATE TRIGGER IF NOT EXISTS authority_index_edition_contribution_added
    AFTER INSERT ON instance_contributions BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', NEW.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_edition_contribution_changed
    AFTER UPDATE OF agent_id, instance_id ON instance_contributions BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        VALUES ('agent', OLD.agent_id), ('agent', NEW.agent_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_edition_contribution_removed
    AFTER DELETE ON instance_contributions BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('agent', OLD.agent_id);
END;
-- An edition that goes to another Work changes which Works use its contributors.
CREATE TRIGGER IF NOT EXISTS authority_index_edition_moved AFTER UPDATE OF work_id ON instances BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        SELECT 'agent', agent_id FROM instance_contributions WHERE instance_id = NEW.id;
END;
