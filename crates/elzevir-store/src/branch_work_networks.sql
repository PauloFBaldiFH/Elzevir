-- SPDX-License-Identifier: GPL-3.0-or-later
-- 380: the network the computers of a branch are on (docs/specs/operations/staff-profiles.md,
-- item 57), as `WorkNetwork` writes it. A table beside `branches`, not a column, so the step
-- can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS branch_work_networks (
    branch_id INTEGER PRIMARY KEY REFERENCES branches (id) ON DELETE CASCADE,
    network   TEXT NOT NULL CHECK (length(network) BETWEEN 1 AND 1000)
) STRICT;
