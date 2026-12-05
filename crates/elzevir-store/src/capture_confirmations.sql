-- Immutable result IDs survive subsequent record removal.
CREATE TABLE capture_confirmations (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    fingerprint BLOB NOT NULL CHECK(length(fingerprint) = 32),
    work_id INTEGER NOT NULL,
    instance_id INTEGER NOT NULL,
    audit_seq INTEGER NOT NULL REFERENCES audit_log(seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE capture_institution (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    scope BLOB NOT NULL CHECK(length(scope) = 16)
) STRICT;
INSERT INTO capture_institution VALUES (1, randomblob(16));
