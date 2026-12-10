-- SPDX-License-Identifier: GPL-3.0-or-later
-- 142: budgets, their funds and the staff named on each fund
-- (docs/specs/acquisitions/budgets.md, items 8 to 15). Amounts are in millionths of the
-- library's currency, as Koha's decimal(28,6); a warning percentage is in hundredths.
-- A fund's code is used once in its budget without regard to case (`code_key`). The
-- rules between rows (amounts within the parent, no loops, nothing deleted that others
-- hang on) are the writer's, in the command's transaction. The three permissions leave
-- administration, so every account and profile with administration keeps the work.
CREATE TABLE budgets (
    id          INTEGER PRIMARY KEY,
    description TEXT NOT NULL CHECK (length(description) BETWEEN 1 AND 200),
    first_day   TEXT NOT NULL CHECK (first_day GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    last_day    TEXT NOT NULL CHECK (last_day GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    total       INTEGER CHECK (total IS NULL OR total BETWEEN 1 AND 999999999999999999),
    active      INTEGER NOT NULL CHECK (active IN (0, 1)),
    locked      INTEGER NOT NULL CHECK (locked IN (0, 1)),
    CHECK (last_day >= first_day)
) STRICT;
CREATE TABLE funds (
    id           INTEGER PRIMARY KEY,
    budget_id    INTEGER NOT NULL REFERENCES budgets (id),
    parent_id    INTEGER REFERENCES funds (id),
    code         TEXT NOT NULL CHECK (length(code) BETWEEN 1 AND 30),
    code_key     TEXT NOT NULL,
    name         TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    branch_id    INTEGER REFERENCES branches (id),
    allocated    INTEGER NOT NULL CHECK (allocated BETWEEN 0 AND 999999999999999999),
    warn_percent INTEGER CHECK (warn_percent IS NULL OR warn_percent BETWEEN 1 AND 100000),
    warn_amount  INTEGER CHECK (warn_amount IS NULL OR warn_amount BETWEEN 1 AND 999999999999999999),
    notes        TEXT NOT NULL DEFAULT '' CHECK (length(notes) <= 10000),
    owner_id     INTEGER REFERENCES staff_accounts (id),
    access       TEXT NOT NULL CHECK (access IN ('anyone', 'owner', 'owner_users_branch', 'owner_users')),
    CHECK (parent_id IS NULL OR parent_id <> id),
    UNIQUE (budget_id, code_key)
) STRICT;
CREATE INDEX funds_by_parent ON funds (parent_id);
CREATE TABLE fund_users (
    fund_id  INTEGER NOT NULL REFERENCES funds (id) ON DELETE CASCADE,
    staff_id INTEGER NOT NULL REFERENCES staff_accounts (id),
    PRIMARY KEY (fund_id, staff_id)
) STRICT, WITHOUT ROWID;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, granted.permission FROM staff_permissions,
        (SELECT 'budgets' AS permission UNION ALL SELECT 'funds' UNION ALL SELECT 'all_funds') AS granted
    WHERE staff_permissions.permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, granted.permission FROM staff_profile_permissions,
        (SELECT 'budgets' AS permission UNION ALL SELECT 'funds' UNION ALL SELECT 'all_funds') AS granted
    WHERE staff_profile_permissions.permission = 'administration';
