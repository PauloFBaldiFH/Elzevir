-- SPDX-License-Identifier: GPL-3.0-or-later
-- 89: branch transfer limits, the pairs of branches between which the Items of a policy
-- may not travel (docs/specs/circulation/transfers.md, items 10 to 13; Koha:
-- `branch_transfer_limits` with `BranchTransferLimitsType` `itemtype`).
CREATE TABLE transfer_limits (
    policy_id   INTEGER NOT NULL REFERENCES circulation_policies (id),
    from_branch INTEGER NOT NULL REFERENCES branches (id),
    to_branch   INTEGER NOT NULL REFERENCES branches (id),
    PRIMARY KEY (policy_id, from_branch, to_branch),
    CHECK (from_branch <> to_branch)
) STRICT, WITHOUT ROWID;
