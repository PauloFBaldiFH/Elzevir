-- The groups of branches of a network (docs/specs/operations/branch-groups.md): what each
-- group shares and the branches in it. A branch may be in several.
CREATE TABLE IF NOT EXISTS branch_groups (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    shares_holds INTEGER NOT NULL DEFAULT 0 CHECK (shares_holds IN (0, 1)),
    shares_returns INTEGER NOT NULL DEFAULT 0 CHECK (shares_returns IN (0, 1))
) STRICT;
CREATE TABLE IF NOT EXISTS branch_group_members (
    group_id INTEGER NOT NULL REFERENCES branch_groups (id) ON DELETE CASCADE,
    branch_id INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, branch_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS branch_group_members_by_branch
    ON branch_group_members (branch_id);
