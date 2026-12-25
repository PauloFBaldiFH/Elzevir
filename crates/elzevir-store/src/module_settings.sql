-- Which modules the library switched on or off (docs/specs/operations/modules.md, items 21
-- to 28). A module without a row is as its registry says it starts. A row of a module this
-- program does not know is kept and ignored.
CREATE TABLE IF NOT EXISTS module_settings (
    module TEXT PRIMARY KEY,
    is_on INTEGER NOT NULL CHECK (is_on IN (0, 1)),
    row_version INTEGER NOT NULL
) STRICT;

-- As in `opac_rules.sql`, except that a deposit is something to use only while the
-- repository is on (item 27). It starts on.
DROP VIEW IF EXISTS opac_hidden_instances;
CREATE VIEW opac_hidden_instances (id) AS
SELECT i.id FROM instances i
WHERE i.opac_hidden = 1
   OR (EXISTS (SELECT 1 FROM opac_item_rules)
       AND coalesce((SELECT hide_emptied_records FROM opac_settings), 1) = 1
       AND EXISTS (SELECT 1 FROM items it WHERE it.instance_id = i.id)
       AND NOT EXISTS (
           SELECT 1 FROM items it WHERE it.instance_id = i.id
              AND NOT EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = it.id))
       AND NOT EXISTS (
           SELECT 1 FROM repo_deposits d WHERE d.instance_id = i.id AND d.state = 'published'
              AND NOT EXISTS (
                  SELECT 1 FROM module_settings m WHERE m.module = 'repository' AND m.is_on = 0))
       AND NOT EXISTS (
           SELECT 1 FROM statements s JOIN ontology_names p ON p.id = s.property
           WHERE s.parent IS NULL AND s.subject_kind = 3 AND s.subject_id = i.id
             AND p.name = 'electronicLocator'
             AND (s.iri LIKE 'http://_%' OR s.iri LIKE 'https://_%')));
