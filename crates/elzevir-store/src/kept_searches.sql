-- SPDX-License-Identifier: GPL-3.0-or-later
-- 382: the patrons who asked to keep their searches on the account, and those searches
-- (docs/specs/opac/own-searches.md, section 1a). A patron with no row keeps none, and the
-- searches go with the row.
CREATE TABLE IF NOT EXISTS patron_search_keepers (
    patron_id INTEGER PRIMARY KEY REFERENCES patrons (id) ON DELETE CASCADE,
    -- Seconds since the epoch.
    since     INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS patron_searches (
    keeper_id INTEGER NOT NULL REFERENCES patron_search_keepers (patron_id) ON DELETE CASCADE,
    address   TEXT NOT NULL,
    said      TEXT NOT NULL,
    found     INTEGER NOT NULL CHECK (found >= 0),
    -- Milliseconds since the epoch: two searches may share a second.
    made_at   INTEGER NOT NULL,
    PRIMARY KEY (keeper_id, address)
) STRICT, WITHOUT ROWID;
