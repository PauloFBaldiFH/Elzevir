-- SPDX-License-Identifier: GPL-3.0-or-later
-- Rotations of Items among branches, and the limit of Items of a policy by branch
-- (docs/specs/circulation/rotation.md).
CREATE TABLE IF NOT EXISTS rotations (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(name) BETWEEN 1 AND 100),
    note         TEXT NOT NULL DEFAULT '',
    starts_again INTEGER NOT NULL CHECK (starts_again IN (0, 1)),
    changes_home INTEGER NOT NULL CHECK (changes_home IN (0, 1)),
    is_on        INTEGER NOT NULL DEFAULT 0 CHECK (is_on IN (0, 1)),
    row_version  INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE IF NOT EXISTS rotation_stages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    rotation_id INTEGER NOT NULL REFERENCES rotations (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    branch_id   INTEGER NOT NULL REFERENCES branches (id),
    days        INTEGER NOT NULL CHECK (days BETWEEN 1 AND 3650)
) STRICT;
CREATE INDEX IF NOT EXISTS rotation_stages_by_rotation
    ON rotation_stages (rotation_id, position);
CREATE INDEX IF NOT EXISTS rotation_stages_by_branch ON rotation_stages (branch_id);

-- An Item is on one rotation at most. One that is deleted leaves it.
CREATE TABLE IF NOT EXISTS rotation_items (
    item_id  INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
    stage_id INTEGER NOT NULL REFERENCES rotation_stages (id) ON DELETE CASCADE,
    -- The day it arrived at the stage; none while it did not.
    since    TEXT,
    longer   INTEGER NOT NULL DEFAULT 0 CHECK (longer IN (0, 1))
) STRICT;
CREATE INDEX IF NOT EXISTS rotation_items_by_stage ON rotation_items (stage_id);

CREATE TABLE IF NOT EXISTS item_limits (
    policy_id INTEGER NOT NULL REFERENCES circulation_policies (id),
    branch_id INTEGER NOT NULL REFERENCES branches (id),
    most      INTEGER NOT NULL CHECK (most BETWEEN 0 AND 1000000),
    PRIMARY KEY (policy_id, branch_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS item_limits_by_branch ON item_limits (branch_id);
