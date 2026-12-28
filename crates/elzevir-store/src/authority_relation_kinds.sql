-- SPDX-License-Identifier: GPL-3.0-or-later
-- A link between authorities may be to a broader or a narrower term
-- (docs/specs/catalog/authorities.md, item 74). A check of a table cannot change, so the
-- table is made again with the links it has.
DROP TABLE IF EXISTS authority_relations_kept;
CREATE TABLE authority_relations_kept (
    source INTEGER NOT NULL REFERENCES authority_nodes(id), position INTEGER NOT NULL,
    target INTEGER NOT NULL REFERENCES authority_nodes(id),
    kind TEXT NOT NULL CHECK(kind IN ('related','broader','narrower')),
    form TEXT, PRIMARY KEY(source,position)
) STRICT;
INSERT INTO authority_relations_kept(source,position,target,kind,form)
    SELECT source,position,target,kind,form FROM authority_relations;
DROP TABLE authority_relations;
ALTER TABLE authority_relations_kept RENAME TO authority_relations;
CREATE INDEX authority_relation_target ON authority_relations(target,kind);
