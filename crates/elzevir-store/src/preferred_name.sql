-- SPDX-License-Identifier: GPL-3.0-or-later
-- Staff find a patron by the preferred name too (docs/specs/circulation/patrons.md, items 52
-- and 68): the text index of names takes it beside the first name, and a change of it alone
-- changes the index. Runs again without changing anything.
DROP TRIGGER IF EXISTS patron_names_changed;
DROP VIEW IF EXISTS patron_name_words;
CREATE VIEW patron_name_words AS
    SELECT p.id AS patron_id,
           p.surname || ' ' || coalesce(p.first_name, '')
               || coalesce(' ' || p.preferred_name, '') AS name,
           coalesce((SELECT group_concat(coalesce(o.label, v.text), ' ')
                     FROM patron_field_values v
                     JOIN patron_fields f ON f.id = v.field_id AND f.searchable = 1
                     LEFT JOIN patron_field_options o ON o.id = v.option_id
                     WHERE v.patron_id = p.id), '') AS fields
    FROM patrons p
    WHERE p.anonymized_at IS NULL;
CREATE TRIGGER patron_names_changed
    AFTER UPDATE OF surname, first_name, preferred_name, anonymized_at ON patrons BEGIN
    DELETE FROM patron_names WHERE rowid = NEW.id;
    INSERT INTO patron_names (rowid, name, fields)
        SELECT patron_id, name, fields FROM patron_name_words WHERE patron_id = NEW.id;
END;

-- A new column is empty for everyone; these are the patrons of a step that runs again.
DELETE FROM patron_names
    WHERE rowid IN (SELECT id FROM patrons WHERE preferred_name IS NOT NULL);
INSERT INTO patron_names (rowid, name, fields)
    SELECT patron_id, name, fields FROM patron_name_words
    WHERE patron_id IN (SELECT id FROM patrons WHERE preferred_name IS NOT NULL);
