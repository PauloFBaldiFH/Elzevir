-- SPDX-License-Identifier: GPL-3.0-or-later
-- 169: a kept cover or an outside address that comes, goes or moves reindexes its
-- Instance, so the index knows which Instances have a cover from a source for the home
-- carousel (docs/specs/opac/cover-carousel.md, item 4). The notes go to the table the
-- availability triggers fill, which every command turns into reindex effects.
CREATE TRIGGER cover_index_added AFTER INSERT ON covers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (NEW.instance_id);
END;
CREATE TRIGGER cover_index_removed AFTER DELETE ON covers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (OLD.instance_id);
END;
CREATE TRIGGER cover_index_moved AFTER UPDATE OF instance_id ON covers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (OLD.instance_id);
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (NEW.instance_id);
END;
CREATE TRIGGER cover_index_link_added AFTER INSERT ON cover_links BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (NEW.instance_id);
END;
CREATE TRIGGER cover_index_link_removed AFTER DELETE ON cover_links BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (OLD.instance_id);
END;
CREATE TRIGGER cover_index_link_changed AFTER UPDATE OF instance_id, source ON cover_links BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (OLD.instance_id);
    INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (NEW.instance_id);
END;
