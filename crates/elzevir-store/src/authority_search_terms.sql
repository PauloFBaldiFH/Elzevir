-- SPDX-License-Identifier: GPL-3.0-or-later
-- 254: the search-only terms of agents and subjects (docs/specs/catalog/authorities.md,
-- items 56 to 64). They are kept apart from the variant forms, so nothing that reads the
-- names of an authority (lists, exports, matching) meets one. Created only if missing, so
-- the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS agent_search_terms (
    agent_id INTEGER NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    term     TEXT NOT NULL CHECK (length(term) BETWEEN 1 AND 200),
    PRIMARY KEY (agent_id, position)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS subject_search_terms (
    subject_id INTEGER NOT NULL REFERENCES subjects (id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    term       TEXT NOT NULL CHECK (length(term) BETWEEN 1 AND 200),
    PRIMARY KEY (subject_id, position)
) STRICT, WITHOUT ROWID;
