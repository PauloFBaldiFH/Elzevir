-- SPDX-License-Identifier: GPL-3.0-or-later
-- 493: the desks inside each branch (docs/specs/circulation/branch-desks.md, item 1), and the
-- desk where a hold waits (item 9), a column of `holds` added in code when missing. A desk
-- that is deleted leaves the holds waiting at the branch, without a desk.
CREATE TABLE IF NOT EXISTS branch_desks (
    id        INTEGER PRIMARY KEY,
    branch_id INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
    name      TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS branch_desks_by_branch ON branch_desks (branch_id, name);
