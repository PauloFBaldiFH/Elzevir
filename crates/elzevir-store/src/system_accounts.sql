-- The accounts of other systems of the institution, their keys, and what they called
-- (docs/specs/operations/staff-api.md, items 1 to 9 and 26 to 29). Each is a row of
-- `staff_accounts` with no password; a row here makes it one of another system.
CREATE TABLE IF NOT EXISTS system_accounts (
    staff_id     INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    purpose      TEXT NOT NULL CHECK (length(purpose) BETWEEN 1 AND 200),
    responsible  TEXT NOT NULL CHECK (length(responsible) BETWEEN 1 AND 200),
    -- Where it may call from, a JSON list; from anywhere when empty.
    networks     TEXT NOT NULL CHECK (json_valid(networks)),
    row_version  INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE IF NOT EXISTS system_keys (
    id           INTEGER PRIMARY KEY,
    staff_id     INTEGER NOT NULL REFERENCES system_accounts (staff_id) ON DELETE CASCADE,
    identifier   TEXT NOT NULL UNIQUE,
    -- SHA-256 of the secret, which only the other system has. Gone when somebody ends the key,
    -- whose row stays because the calls name it.
    secret_hash  TEXT CHECK (length(secret_hash) = 64),
    made_on      TEXT NOT NULL,
    until        TEXT NOT NULL,
    last_used    TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS system_keys_by_account ON system_keys (staff_id);

CREATE TABLE IF NOT EXISTS system_calls (
    id           INTEGER PRIMARY KEY,
    at           TEXT NOT NULL,
    staff_id     INTEGER REFERENCES system_accounts (staff_id) ON DELETE CASCADE,
    key_id       INTEGER REFERENCES system_keys (id) ON DELETE CASCADE,
    origin       TEXT,
    method       TEXT NOT NULL,
    path         TEXT NOT NULL,
    status       INTEGER NOT NULL,
    took_ms      INTEGER NOT NULL,
    busy_before  INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX IF NOT EXISTS system_calls_by_account ON system_calls (staff_id, id);
CREATE INDEX IF NOT EXISTS system_calls_by_time ON system_calls (at);

-- The patrons a call opened. They leave with the anonymization of the patron.
CREATE TABLE IF NOT EXISTS system_call_patrons (
    call_id      INTEGER NOT NULL REFERENCES system_calls (id) ON DELETE CASCADE,
    patron_id    INTEGER NOT NULL REFERENCES patrons (id) ON DELETE CASCADE,
    PRIMARY KEY (call_id, patron_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS system_call_patrons_by_patron ON system_call_patrons (patron_id);
