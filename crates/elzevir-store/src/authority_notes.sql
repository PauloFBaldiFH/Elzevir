-- SPDX-License-Identifier: GPL-3.0-or-later
-- The notes and facts of an authority (docs/specs/catalog/authorities.md, items 105 to
-- 117). Those the library writes are of the agent or the subject; those an imported record
-- came with are of the record, beside its sources and facts.
CREATE TABLE IF NOT EXISTS agent_notes (
    agent_id INTEGER NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    kind     TEXT NOT NULL CHECK (length(kind) > 0),
    text     TEXT NOT NULL CHECK (length(text) BETWEEN 1 AND 2000),
    PRIMARY KEY (agent_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS subject_notes (
    subject_id INTEGER NOT NULL REFERENCES subjects (id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    kind       TEXT NOT NULL CHECK (length(kind) > 0),
    text       TEXT NOT NULL CHECK (length(text) BETWEEN 1 AND 2000),
    PRIMARY KEY (subject_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS authority_notes (
    node_id  INTEGER NOT NULL REFERENCES authority_nodes (id),
    position INTEGER NOT NULL,
    kind     TEXT NOT NULL CHECK (kind IN ('biography', 'scope', 'staff')),
    text     TEXT NOT NULL CHECK (length(text) > 0),
    PRIMARY KEY (node_id, position)
) STRICT, WITHOUT ROWID;
