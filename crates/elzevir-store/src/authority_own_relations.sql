-- SPDX-License-Identifier: GPL-3.0-or-later
-- The relations between authorities that the library writes
-- (docs/specs/catalog/authorities.md, items 118 to 124), beside those their records came
-- with (`authority_relations`). Each is kept once: a narrower one as the broader one of the
-- other side.
CREATE TABLE IF NOT EXISTS authority_own_relations (
    id             INTEGER PRIMARY KEY,
    source_agent   INTEGER REFERENCES agents (id) ON DELETE CASCADE,
    source_subject INTEGER REFERENCES subjects (id) ON DELETE CASCADE,
    target_agent   INTEGER REFERENCES agents (id) ON DELETE CASCADE,
    target_subject INTEGER REFERENCES subjects (id) ON DELETE CASCADE,
    kind           TEXT NOT NULL CHECK (kind IN ('broader', 'related')),
    CHECK ((source_agent IS NULL) <> (source_subject IS NULL)),
    CHECK ((target_agent IS NULL) <> (target_subject IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS authority_own_relation_source_agent
    ON authority_own_relations (source_agent) WHERE source_agent IS NOT NULL;
CREATE INDEX IF NOT EXISTS authority_own_relation_source_subject
    ON authority_own_relations (source_subject) WHERE source_subject IS NOT NULL;
CREATE INDEX IF NOT EXISTS authority_own_relation_target_agent
    ON authority_own_relations (target_agent) WHERE target_agent IS NOT NULL;
CREATE INDEX IF NOT EXISTS authority_own_relation_target_subject
    ON authority_own_relations (target_subject) WHERE target_subject IS NOT NULL;
