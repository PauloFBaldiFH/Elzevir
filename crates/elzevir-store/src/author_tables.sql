-- SPDX-License-Identifier: GPL-3.0-or-later
-- Version zero is the file baseline at takeover. Every later ID is the
-- publication revision. A rollback adds only a selection event.
CREATE TABLE IF NOT EXISTS author_table_versions (
    section TEXT NOT NULL,
    version INTEGER NOT NULL CHECK(version >= 0),
    format INTEGER NOT NULL,
    sha256 TEXT NOT NULL CHECK(length(sha256) = 64),
    content TEXT NOT NULL CHECK(length(CAST(content AS BLOB)) BETWEEN 1 AND 8388608),
    source TEXT NOT NULL,
    edition TEXT NOT NULL,
    audit_seq INTEGER NOT NULL REFERENCES audit_log(seq),
    PRIMARY KEY(section, version)
) STRICT;
CREATE TABLE IF NOT EXISTS author_table_events (
    section TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision > 0),
    version INTEGER NOT NULL CHECK(version <= revision),
    audit_seq INTEGER NOT NULL UNIQUE REFERENCES audit_log(seq),
    PRIMARY KEY(section, revision),
    FOREIGN KEY(section, version) REFERENCES author_table_versions(section, version)
) STRICT;
