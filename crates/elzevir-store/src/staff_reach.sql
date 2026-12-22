-- SPDX-License-Identifier: GPL-3.0-or-later
-- The reach of a staff account (evolution roadmap item W2-06;
-- docs/specs/operations/staff-profiles.md, items 42 and 42a): the branches where its
-- permissions hold. An account with no row in `staff_reach` operates at every branch, as
-- every account did before. The row is a mark of its own: when the last branch of a reach
-- is deleted, the account stays limited, to no branch, instead of reaching every one.
CREATE TABLE IF NOT EXISTS staff_reach (
    staff_id INTEGER PRIMARY KEY REFERENCES staff_accounts(id) ON DELETE CASCADE
) STRICT;
CREATE TABLE IF NOT EXISTS staff_reach_branches (
    staff_id INTEGER NOT NULL REFERENCES staff_reach(staff_id) ON DELETE CASCADE,
    branch_id INTEGER NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    PRIMARY KEY (staff_id, branch_id)
) STRICT, WITHOUT ROWID;
