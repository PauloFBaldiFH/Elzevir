-- SPDX-License-Identifier: GPL-3.0-or-later
-- 139: the library's currencies (docs/specs/acquisitions/budgets.md, items 1 to 6). The
-- ISO 4217 code is the key and the name; the rate is in hundred-thousandths. At most one
-- currency is active, and its rate is 1; the writer keeps exactly one once any exists.
-- The currencies permission leaves administration, so every account and profile with
-- administration keeps the work (item 6).
CREATE TABLE currencies (
    code         TEXT PRIMARY KEY CHECK (length(code) = 3 AND code GLOB '[A-Z][A-Z][A-Z]'),
    symbol       TEXT NOT NULL CHECK (length(symbol) BETWEEN 1 AND 5),
    symbol_first INTEGER NOT NULL CHECK (symbol_first IN (0, 1)),
    symbol_space INTEGER NOT NULL CHECK (symbol_space IN (0, 1)),
    rate         INTEGER NOT NULL CHECK (rate BETWEEN 1 AND 9999999999),
    state        TEXT NOT NULL CHECK (state IN ('active', 'offered', 'archived')),
    CHECK (state <> 'active' OR rate = 100000)
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX currencies_one_active ON currencies (state) WHERE state = 'active';
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'currencies' FROM staff_permissions
    WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'currencies' FROM staff_profile_permissions
    WHERE permission = 'administration';
