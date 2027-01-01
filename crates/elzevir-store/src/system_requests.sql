-- The writes that another system asked for with a key of its own, for a day, so that asking
-- again does not write again (docs/specs/operations/staff-api.md, item 15).
CREATE TABLE IF NOT EXISTS system_requests (
    staff_id     INTEGER NOT NULL REFERENCES system_accounts (staff_id) ON DELETE CASCADE,
    request_key  TEXT NOT NULL,
    -- SHA-256 of what was asked; never what was asked.
    content      TEXT NOT NULL CHECK (length(content) = 64),
    -- In seconds since 1970.
    at           INTEGER NOT NULL,
    patron_id    INTEGER NOT NULL REFERENCES patrons (id) ON DELETE CASCADE,
    -- What it made, in JSON: numbers and days.
    made         TEXT NOT NULL CHECK (json_valid(made)),
    PRIMARY KEY (staff_id, request_key)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS system_requests_by_time ON system_requests (at);
CREATE INDEX IF NOT EXISTS system_requests_by_patron ON system_requests (patron_id);
