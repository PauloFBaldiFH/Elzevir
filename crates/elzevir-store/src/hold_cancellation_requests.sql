-- The patrons' requests to cancel a hold waiting for pickup (docs/specs/circulation/holds.md,
-- items 41 to 46): the first request of each hold, gone with the hold. Created only if
-- missing, so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS hold_cancellation_requests (
    hold_id INTEGER PRIMARY KEY REFERENCES holds (id) ON DELETE CASCADE,
    requested_at TEXT NOT NULL
) STRICT;
