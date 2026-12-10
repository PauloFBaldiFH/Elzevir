-- SPDX-License-Identifier: GPL-3.0-or-later
-- One Agent and one Subject per heading (bibliographic-model.md, items 5 and 6). Earlier
-- imports made one per occurrence of a heading, keyed by origin, Work and position: an
-- unlinked heading now has no key, and a linked one is keyed by its origin and links.
CREATE TEMP TABLE agent_merge AS
  SELECT id AS old, kind, heading, name_parts,
         CASE WHEN json_array_length(identity, '$[3]') = 0 THEN ''
              ELSE json_array(json_extract(identity, '$[0]'), json_extract(identity, '$[3]'))
         END AS identity
  FROM agents
  WHERE json_valid(identity) AND json_type(identity) = 'array'
    AND json_array_length(identity) = 4 AND json_type(identity, '$[3]') = 'array'
    AND id NOT IN (SELECT agent_id FROM authority_nodes WHERE agent_id IS NOT NULL);
INSERT OR IGNORE INTO agents (kind, heading, identity, name_parts)
  SELECT kind, heading, identity, max(name_parts) FROM agent_merge
  GROUP BY kind, heading, identity;
CREATE TEMP TABLE agent_target AS
  SELECT m.old, a.id AS new FROM agent_merge m
  JOIN agents a ON a.kind = m.kind AND a.heading = m.heading AND a.identity = m.identity;
UPDATE contributions SET agent_id = (SELECT new FROM agent_target WHERE old = agent_id)
  WHERE agent_id IN (SELECT old FROM agent_target WHERE old <> new);
DELETE FROM agents WHERE id IN (SELECT old FROM agent_target WHERE old <> new);
DROP TABLE agent_target;
DROP TABLE agent_merge;
CREATE TEMP TABLE subject_merge AS
  SELECT id AS old, kind, heading, thesaurus, subdivisions, name_parts,
         CASE WHEN json_array_length(identity, '$[3]') = 0 THEN ''
              ELSE json_array(json_extract(identity, '$[0]'), json_extract(identity, '$[3]'))
         END AS identity
  FROM subjects
  WHERE json_valid(identity) AND json_type(identity) = 'array'
    AND json_array_length(identity) = 4 AND json_type(identity, '$[3]') = 'array'
    AND id NOT IN (SELECT subject_id FROM authority_nodes);
INSERT OR IGNORE INTO subjects (kind, heading, thesaurus, subdivisions, identity, name_parts)
  SELECT kind, heading, thesaurus, subdivisions, identity, max(name_parts) FROM subject_merge
  GROUP BY kind, heading, thesaurus, subdivisions, identity;
CREATE TEMP TABLE subject_target AS
  SELECT m.old, s.id AS new FROM subject_merge m
  JOIN subjects s ON s.kind = m.kind AND s.heading = m.heading
   AND s.thesaurus IS m.thesaurus AND s.subdivisions = m.subdivisions
   AND s.identity = m.identity;
UPDATE work_subjects SET subject_id = (SELECT new FROM subject_target WHERE old = subject_id)
  WHERE subject_id IN (SELECT old FROM subject_target WHERE old <> new);
DELETE FROM subjects WHERE id IN (SELECT old FROM subject_target WHERE old <> new);
DROP TABLE subject_target;
DROP TABLE subject_merge;
