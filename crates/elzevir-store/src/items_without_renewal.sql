-- SPDX-License-Identifier: GPL-3.0-or-later
-- What an Item has when its loan is not renewed (evolution roadmap item W2-28;
-- docs/specs/circulation/renewal.md, item 9b). `reads` is 0 for the location, 1 for the
-- collection, 2 for the policy, and 3 to 6 for the lost, damaged, withdrawn and "not for
-- loan" status. A location or a collection left empty is the Items without one.
CREATE TABLE IF NOT EXISTS items_without_renewal (
    reads         INTEGER NOT NULL CHECK (reads BETWEEN 0 AND 6),
    sublocation_id INTEGER REFERENCES sublocations (id),
    collection_id INTEGER REFERENCES collections (id),
    policy_id     INTEGER REFERENCES circulation_policies (id),
    status        INTEGER,
    CHECK (sublocation_id IS NULL OR reads = 0),
    CHECK (collection_id IS NULL OR reads = 1),
    CHECK ((policy_id IS NOT NULL) = (reads = 2)),
    CHECK ((status IS NOT NULL) = (reads >= 3))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS items_without_renewal_by_key
    ON items_without_renewal (reads, coalesce(sublocation_id, collection_id, policy_id, status, 0));
