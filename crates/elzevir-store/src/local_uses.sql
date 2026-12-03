-- SPDX-License-Identifier: GPL-3.0-or-later
-- 88: in-house use, a check-in of an Item not on loan, kept without a patron
-- (docs/specs/circulation/check-in.md, items 10 to 13; Koha: `statistics` `localuse`).
CREATE TABLE local_uses (
    id        INTEGER PRIMARY KEY,
    item_id   INTEGER NOT NULL REFERENCES items (id),
    branch_id INTEGER NOT NULL REFERENCES branches (id),
    used_at   TEXT NOT NULL
) STRICT;
CREATE INDEX local_uses_by_local_day ON local_uses (substr(used_at, 1, 10));
