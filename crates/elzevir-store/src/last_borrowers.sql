-- Who returned each Item last, for damage noticed after the return
-- (docs/specs/circulation/lgpd.md, items 56 to 60). It names patrons who keep no reading
-- history, so it is filled only where the library chose a number, and the daily run empties it.
CREATE TABLE IF NOT EXISTS item_last_borrowers (
    id          INTEGER PRIMARY KEY,
    item_id     INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    returned_at TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS item_last_borrowers_item ON item_last_borrowers (item_id, returned_at);
CREATE INDEX IF NOT EXISTS item_last_borrowers_patron ON item_last_borrowers (patron_id);
