-- SPDX-License-Identifier: GPL-3.0-or-later
CREATE TABLE IF NOT EXISTS authority_documents (
    sha256 TEXT PRIMARY KEY, original BLOB NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS authority_nodes (
    id INTEGER PRIMARY KEY, origin TEXT NOT NULL, agency TEXT NOT NULL, external_id TEXT NOT NULL,
    subject_id INTEGER NOT NULL UNIQUE REFERENCES subjects(id), agent_id INTEGER UNIQUE REFERENCES agents(id),
    projection TEXT NOT NULL, subject_version INTEGER NOT NULL, agent_version INTEGER,
    UNIQUE(origin,agency,external_id)
) STRICT;
CREATE TABLE IF NOT EXISTS authority_evidence (
    node_id INTEGER NOT NULL REFERENCES authority_nodes(id), document TEXT NOT NULL REFERENCES authority_documents(sha256),
    mapping TEXT NOT NULL, offset INTEGER NOT NULL, original_length INTEGER NOT NULL, encoding TEXT NOT NULL,
    unprojected TEXT NOT NULL, PRIMARY KEY(node_id,document,mapping)
) STRICT;
CREATE TABLE IF NOT EXISTS authority_identifiers (
    node_id INTEGER NOT NULL REFERENCES authority_nodes(id), position INTEGER NOT NULL, kind INTEGER NOT NULL,
    value TEXT NOT NULL, PRIMARY KEY(node_id,position)
) STRICT;
CREATE INDEX IF NOT EXISTS authority_identifier_value ON authority_identifiers(kind,value,node_id);
CREATE TABLE IF NOT EXISTS authority_variants (
    node_id INTEGER NOT NULL REFERENCES authority_nodes(id), position INTEGER NOT NULL,
    kind INTEGER NOT NULL, heading TEXT NOT NULL, form TEXT NOT NULL, PRIMARY KEY(node_id,position)
) STRICT;
CREATE TABLE IF NOT EXISTS authority_relations (
    source INTEGER NOT NULL REFERENCES authority_nodes(id), position INTEGER NOT NULL,
    target INTEGER NOT NULL REFERENCES authority_nodes(id), kind TEXT NOT NULL CHECK(kind='related'),
    form TEXT, PRIMARY KEY(source,position)
) STRICT;
CREATE TABLE IF NOT EXISTS authority_sources (
    node_id INTEGER NOT NULL REFERENCES authority_nodes(id), position INTEGER NOT NULL, citation TEXT NOT NULL,
    PRIMARY KEY(node_id,position)
) STRICT;
CREATE INDEX IF NOT EXISTS contribution_identifier_value ON contribution_identifiers(kind,value);
CREATE INDEX IF NOT EXISTS subject_identifier_value ON subject_identifiers(kind,value);
