-- A request that any of several titles meets (docs/specs/circulation/any-edition.md). Whose
-- it is and where it is picked up are in its holds, which are always the same for all.
CREATE TABLE IF NOT EXISTS hold_requests (
    id        INTEGER PRIMARY KEY,
    -- The Work whose editions serve; none for a group brought from another system.
    work_id   INTEGER REFERENCES works (id) ON DELETE SET NULL,
    placed_on TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS hold_requests_by_work ON hold_requests (work_id)
    WHERE work_id IS NOT NULL;
-- The editions the patron took out of the request, which do not come back to it by themselves
-- (item 14). An edition deleted or merged leaves its line, so that the choice still holds if
-- it comes back; the line goes with the request.
CREATE TABLE IF NOT EXISTS hold_request_exclusions (
    request_id  INTEGER NOT NULL REFERENCES hold_requests (id) ON DELETE CASCADE,
    instance_id INTEGER NOT NULL,
    PRIMARY KEY (request_id, instance_id)
) STRICT, WITHOUT ROWID;
