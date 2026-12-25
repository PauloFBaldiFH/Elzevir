-- SPDX-License-Identifier: GPL-3.0-or-later
-- The groups of the reports of the institution, and the subgroups inside them
-- (docs/specs/operations/reports.md, "Reports of the institution", item 3).
CREATE TABLE IF NOT EXISTS report_groups (
    id INTEGER PRIMARY KEY,
    parent INTEGER REFERENCES report_groups(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS report_groups_named ON report_groups(coalesce(parent,0),name);
