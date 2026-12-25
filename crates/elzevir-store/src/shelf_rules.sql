-- SPDX-License-Identifier: GPL-3.0-or-later
-- Where an Item is kept once it is checked in or lent (evolution roadmap item W2-28;
-- docs/specs/circulation/lost-items.md, item 2b). `reads` is 0 for every Item of the branch,
-- 1 for the ones without a location and 2 for the ones of `from_sublocation`; `gives` is 0
-- for no location, 1 for the Item's own, 2 for `to_sublocation` and 3 for it in passing.
CREATE TABLE IF NOT EXISTS shelf_rules (
    at_check_in      INTEGER NOT NULL CHECK (at_check_in IN (0, 1)),
    branch_id        INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
    reads            INTEGER NOT NULL CHECK (reads BETWEEN 0 AND 2),
    from_sublocation INTEGER REFERENCES sublocations (id) ON DELETE CASCADE,
    gives            INTEGER NOT NULL CHECK (gives BETWEEN 0 AND 3),
    to_sublocation   INTEGER REFERENCES sublocations (id) ON DELETE CASCADE,
    CHECK ((reads = 2) = (from_sublocation IS NOT NULL)),
    CHECK ((gives >= 2) = (to_sublocation IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS shelf_rules_by_key
    ON shelf_rules (at_check_in, branch_id, reads, coalesce(from_sublocation, 0));
-- The Items in a location they only pass through, with the one they go back to. A row
-- counts while the Item is still at `at_sublocation`: whoever writes another location on
-- the Item gives it a new one of its own.
CREATE TABLE IF NOT EXISTS items_in_passing (
    item_id         INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
    at_sublocation  INTEGER NOT NULL REFERENCES sublocations (id) ON DELETE CASCADE,
    own_sublocation INTEGER REFERENCES sublocations (id) ON DELETE SET NULL
) STRICT;
CREATE INDEX IF NOT EXISTS items_in_passing_by_own ON items_in_passing (own_sublocation);
