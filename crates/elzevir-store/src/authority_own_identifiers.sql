-- SPDX-License-Identifier: GPL-3.0-or-later
-- 263: the identifiers a library gives to an authority or takes from it
-- (docs/specs/catalog/authorities.md, items 65 to 73). An authority with a record has its
-- identifiers in `authority_identifiers`; these tables hold those of one without a record,
-- and what was taken from a record, whose original still has it. Created only if missing,
-- so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS agent_own_identifiers (
    agent_id INTEGER NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    kind     INTEGER NOT NULL,
    value    TEXT NOT NULL CHECK (length(value) > 0),
    PRIMARY KEY (agent_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS subject_own_identifiers (
    subject_id INTEGER NOT NULL REFERENCES subjects (id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    kind       INTEGER NOT NULL,
    value      TEXT NOT NULL CHECK (length(value) > 0),
    PRIMARY KEY (subject_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS authority_withdrawn_identifiers (
    node_id INTEGER NOT NULL REFERENCES authority_nodes (id) ON DELETE CASCADE,
    kind    INTEGER NOT NULL,
    value   TEXT NOT NULL CHECK (length(value) > 0),
    PRIMARY KEY (node_id, kind, value)
) STRICT, WITHOUT ROWID;
