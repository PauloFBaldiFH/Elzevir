-- SPDX-License-Identifier: GPL-3.0-or-later
-- The words staff find a patron by: the name and the values of the searchable additional
-- fields, in a text index of the database's own (docs/specs/circulation/patrons.md, item 47;
-- evolution roadmap item W2-08). Patrons stay out of the catalog's search index.
--
-- The triggers keep the index in the command that changes the patron, whichever command it
-- is, so a new writer cannot forget it, and an anonymized or deleted patron leaves it in
-- the same transaction. With `secure-delete` the words leave the index's own pages at once,
-- and not when a later merge gets to them.
CREATE VIRTUAL TABLE IF NOT EXISTS patron_names USING fts5 (
    name, fields, tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3'
);
INSERT INTO patron_names (patron_names, rank) VALUES ('secure-delete', 1);

-- What the index holds of each patron, in one place for the first fill and the triggers.
DROP VIEW IF EXISTS patron_name_words;
CREATE VIEW patron_name_words AS
    SELECT p.id AS patron_id,
           p.surname || ' ' || coalesce(p.first_name, '') AS name,
           coalesce((SELECT group_concat(coalesce(o.label, v.text), ' ')
                     FROM patron_field_values v
                     JOIN patron_fields f ON f.id = v.field_id AND f.searchable = 1
                     LEFT JOIN patron_field_options o ON o.id = v.option_id
                     WHERE v.patron_id = p.id), '') AS fields
    FROM patrons p
    WHERE p.anonymized_at IS NULL;

DELETE FROM patron_names;
INSERT INTO patron_names (rowid, name, fields)
    SELECT patron_id, name, fields FROM patron_name_words;

CREATE TRIGGER IF NOT EXISTS patron_names_added AFTER INSERT ON patrons BEGIN
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words WHERE patron_id = NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS patron_names_changed
    AFTER UPDATE OF surname, first_name, anonymized_at ON patrons BEGIN
    DELETE FROM patron_names WHERE rowid = NEW.id;
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words WHERE patron_id = NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS patron_names_removed AFTER DELETE ON patrons BEGIN
    DELETE FROM patron_names WHERE rowid = OLD.id;
END;

CREATE TRIGGER IF NOT EXISTS patron_names_value_added AFTER INSERT ON patron_field_values
    WHEN (SELECT searchable FROM patron_fields WHERE id = NEW.field_id) = 1 BEGIN
    DELETE FROM patron_names WHERE rowid = NEW.patron_id;
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words WHERE patron_id = NEW.patron_id;
END;
CREATE TRIGGER IF NOT EXISTS patron_names_value_removed AFTER DELETE ON patron_field_values
    WHEN (SELECT searchable FROM patron_fields WHERE id = OLD.field_id) = 1 BEGIN
    DELETE FROM patron_names WHERE rowid = OLD.patron_id;
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words WHERE patron_id = OLD.patron_id;
END;
CREATE TRIGGER IF NOT EXISTS patron_names_value_changed
    AFTER UPDATE OF patron_id, field_id, option_id, text ON patron_field_values BEGIN
    DELETE FROM patron_names WHERE rowid IN (OLD.patron_id, NEW.patron_id);
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words
        WHERE patron_id IN (OLD.patron_id, NEW.patron_id);
END;

-- A renamed option and a field that starts or stops being searchable reach every patron who
-- has a value of it.
CREATE TRIGGER IF NOT EXISTS patron_names_option_renamed
    AFTER UPDATE OF label ON patron_field_options
    WHEN OLD.label <> NEW.label
         AND (SELECT searchable FROM patron_fields WHERE id = NEW.field_id) = 1 BEGIN
    DELETE FROM patron_names
        WHERE rowid IN (SELECT patron_id FROM patron_field_values
                        WHERE field_id = NEW.field_id AND option_id = NEW.id);
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words
        WHERE patron_id IN (SELECT patron_id FROM patron_field_values
                            WHERE field_id = NEW.field_id AND option_id = NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS patron_names_field_changed
    AFTER UPDATE OF searchable ON patron_fields
    WHEN OLD.searchable <> NEW.searchable BEGIN
    DELETE FROM patron_names
        WHERE rowid IN (SELECT patron_id FROM patron_field_values WHERE field_id = NEW.id);
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words
        WHERE patron_id IN (SELECT patron_id FROM patron_field_values WHERE field_id = NEW.id);
END;
