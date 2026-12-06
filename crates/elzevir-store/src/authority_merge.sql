-- SPDX-License-Identifier: GPL-3.0-or-later
-- 129: variant forms of agents and subjects, and the merges that removed an authority
-- (docs/specs/catalog/authority-merge.md, items 5 and 7). A variant is only a name, in
-- the order it was added; the merge keeps the audit entry that removed the authority, so
-- a link to it can lead to the one kept.
CREATE TABLE agent_variants (
    agent_id INTEGER NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    heading  TEXT NOT NULL CHECK (length(heading) BETWEEN 1 AND 2000),
    PRIMARY KEY (agent_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX agent_variants_by_heading ON agent_variants (heading COLLATE NOCASE);
CREATE TABLE subject_variants (
    subject_id INTEGER NOT NULL REFERENCES subjects (id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    heading    TEXT NOT NULL CHECK (length(heading) BETWEEN 1 AND 2000),
    PRIMARY KEY (subject_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX subject_variants_by_heading ON subject_variants (heading COLLATE NOCASE);
CREATE TABLE authority_merges (
    class     TEXT NOT NULL CHECK (class IN ('agent', 'subject')),
    removed   INTEGER NOT NULL,
    kept      INTEGER NOT NULL,
    audit_seq INTEGER NOT NULL,
    PRIMARY KEY (class, removed)
) STRICT, WITHOUT ROWID;
CREATE INDEX authority_merges_by_kept ON authority_merges (class, kept);
