-- SPDX-License-Identifier: GPL-3.0-or-later
-- The last save of each block of the catalog (evolution roadmap item W3-03; ADR 0026,
-- decision 4; docs/specs/catalog/undo.md, items 2 to 6): the block's image before and after
-- it, in the format of the bin. Every step can run again.
CREATE TABLE IF NOT EXISTS last_saves (
    -- 1 Hub, 2 Work, 3 Instance, 4 Item, as in `audit_entities`.
    entity_kind INTEGER NOT NULL CHECK (entity_kind BETWEEN 1 AND 4),
    entity_id   INTEGER NOT NULL,
    -- The audit entry of the save: every block it changed has the same.
    audit_seq   INTEGER NOT NULL,
    before      TEXT NOT NULL CHECK (json_valid(before)),
    after       TEXT NOT NULL CHECK (json_valid(after)),
    PRIMARY KEY (entity_kind, entity_id)
) STRICT;
CREATE INDEX IF NOT EXISTS last_saves_by_save ON last_saves (audit_seq);

-- A deleted block has nothing to undo: what it was is in the bin.
CREATE TRIGGER IF NOT EXISTS last_saves_hub_deleted AFTER DELETE ON hubs BEGIN
    DELETE FROM last_saves WHERE entity_kind = 1 AND entity_id = old.id;
END;
CREATE TRIGGER IF NOT EXISTS last_saves_work_deleted AFTER DELETE ON works BEGIN
    DELETE FROM last_saves WHERE entity_kind = 2 AND entity_id = old.id;
END;
CREATE TRIGGER IF NOT EXISTS last_saves_instance_deleted AFTER DELETE ON instances BEGIN
    DELETE FROM last_saves WHERE entity_kind = 3 AND entity_id = old.id;
END;
CREATE TRIGGER IF NOT EXISTS last_saves_item_deleted AFTER DELETE ON items BEGIN
    DELETE FROM last_saves WHERE entity_kind = 4 AND entity_id = old.id;
END;

-- The last renaming of each authority (undo.md, items 17 to 22): the names it had before
-- and after. An agent and a subject of one authority record are renamed together, so one
-- renaming may have both.
CREATE TABLE IF NOT EXISTS last_renamings (
    class     TEXT NOT NULL CHECK (class IN ('agent', 'subject')),
    id        INTEGER NOT NULL,
    audit_seq INTEGER NOT NULL,
    before    TEXT NOT NULL CHECK (json_valid(before)),
    after     TEXT NOT NULL CHECK (json_valid(after)),
    PRIMARY KEY (class, id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS last_renamings_by_save ON last_renamings (audit_seq);
CREATE TRIGGER IF NOT EXISTS last_renamings_agent_deleted AFTER DELETE ON agents BEGIN
    DELETE FROM last_renamings WHERE class = 'agent' AND id = old.id;
END;
CREATE TRIGGER IF NOT EXISTS last_renamings_subject_deleted AFTER DELETE ON subjects BEGIN
    DELETE FROM last_renamings WHERE class = 'subject' AND id = old.id;
END;

-- What one deletion put in the bin is read by its audit entry (record-bin.md, items 35 to
-- 38).
CREATE INDEX IF NOT EXISTS deleted_hubs_by_deletion ON deleted_hubs (audit_seq);
CREATE INDEX IF NOT EXISTS deleted_works_by_deletion ON deleted_works (audit_seq);
CREATE INDEX IF NOT EXISTS deleted_instances_by_deletion ON deleted_instances (audit_seq);
CREATE INDEX IF NOT EXISTS deleted_items_by_deletion ON deleted_items (audit_seq);
