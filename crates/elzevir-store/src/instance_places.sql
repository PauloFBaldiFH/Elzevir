-- SPDX-License-Identifier: GPL-3.0-or-later
-- The places of publication of one edition (docs/specs/catalog/authorities.md, items 98 to
-- 104): `bf:place` of its `bf:Publication`, beside the text of the book, which
-- `instances.place` keeps as typed.
CREATE TABLE IF NOT EXISTS instance_places (
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    subject_id  INTEGER NOT NULL REFERENCES subjects (id),
    PRIMARY KEY (instance_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS instance_places_by_subject ON instance_places (subject_id);

-- The `$0` and `$1` of each, as `subject_identifiers` of a Work.
CREATE TABLE IF NOT EXISTS instance_place_identifiers (
    instance_id INTEGER NOT NULL,
    place       INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    kind        INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
    value       TEXT NOT NULL,
    PRIMARY KEY (instance_id, place, position),
    FOREIGN KEY (instance_id, place)
        REFERENCES instance_places (instance_id, position) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS instance_place_identifier_value
    ON instance_place_identifiers (kind, value);

-- Every use of a subject: by a Work (no Instance), or by one Instance, with its Work.
CREATE VIEW IF NOT EXISTS subject_uses (subject_id, work_id, instance_id) AS
    SELECT subject_id, work_id, NULL FROM work_subjects
    UNION ALL
    SELECT p.subject_id, i.work_id, p.instance_id
    FROM instance_places p JOIN instances i ON i.id = p.instance_id;

-- Usage orders the suggestions, as the triggers of `instance_contributions`.
CREATE TRIGGER IF NOT EXISTS authority_index_edition_place_added
    AFTER INSERT ON instance_places BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', NEW.subject_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_edition_place_changed
    AFTER UPDATE OF subject_id, instance_id ON instance_places BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        VALUES ('subject', OLD.subject_id), ('subject', NEW.subject_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_edition_place_removed
    AFTER DELETE ON instance_places BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id) VALUES ('subject', OLD.subject_id);
END;
CREATE TRIGGER IF NOT EXISTS authority_index_edition_place_moved
    AFTER UPDATE OF work_id ON instances BEGIN
    INSERT OR IGNORE INTO authority_changes (class, id)
        SELECT 'subject', subject_id FROM instance_places WHERE instance_id = NEW.id;
END;
