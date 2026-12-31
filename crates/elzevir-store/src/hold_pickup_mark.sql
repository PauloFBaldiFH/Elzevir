-- SPDX-License-Identifier: GPL-3.0-or-later
-- 487: the branches where no hold is picked up.
CREATE TABLE IF NOT EXISTS branches_without_pickup (
    branch_id INTEGER PRIMARY KEY REFERENCES branches (id) ON DELETE CASCADE
) STRICT;
