-- SPDX-License-Identifier: GPL-3.0-or-later
-- How each staff account sees each list (docs/specs/interface/account-preferences.md, item
-- 20). The list is the route of its screen in the registry of staff screens, and the order
-- and the columns are names of the interface, so they point at no table. A list without a
-- row is seen as everyone sees it.
CREATE TABLE IF NOT EXISTS staff_list_views (
    staff_id INTEGER NOT NULL REFERENCES staff_accounts (id) ON DELETE CASCADE,
    list     TEXT NOT NULL,
    opens_in TEXT,
    PRIMARY KEY (staff_id, list)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS staff_list_hidden_columns (
    staff_id   INTEGER NOT NULL,
    list       TEXT NOT NULL,
    column_key TEXT NOT NULL,
    PRIMARY KEY (staff_id, list, column_key),
    FOREIGN KEY (staff_id, list) REFERENCES staff_list_views (staff_id, list) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
