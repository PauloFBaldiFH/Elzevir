-- SPDX-License-Identifier: GPL-3.0-or-later
-- Reports of the institution (docs/specs/operations/reports.md, "Reports of the
-- institution"). A report without an owner is of the institution, and it alone stands in a
-- group. Numbers are never given again, because the History of a removed report stays. The
-- marks of a favorite are now of each account. It runs with foreign keys off (schema.rs,
-- `REBUILDS`), as the revisions, the categories, and the copies point at the reports.
CREATE TABLE report_definitions_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner INTEGER REFERENCES staff_accounts(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 100),
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 100),
    group_id INTEGER REFERENCES report_groups(id) ON DELETE SET NULL,
    UNIQUE(owner,name),
    CHECK(owner IS NULL OR group_id IS NULL)
) STRICT;
INSERT INTO report_definitions_new(id,owner,revision,name)
    SELECT id,owner,revision,name FROM report_definitions;
CREATE TABLE report_favorites_new (
    report_id INTEGER NOT NULL REFERENCES report_definitions(id) ON DELETE CASCADE,
    staff_id INTEGER NOT NULL REFERENCES staff_accounts(id) ON DELETE CASCADE,
    PRIMARY KEY(report_id,staff_id)
) STRICT, WITHOUT ROWID;
INSERT INTO report_favorites_new(report_id,staff_id)
    SELECT f.report_id,d.owner FROM report_favorites f JOIN report_definitions d ON d.id=f.report_id;
DROP TABLE report_favorites;
ALTER TABLE report_favorites_new RENAME TO report_favorites;
DROP TABLE report_definitions;
ALTER TABLE report_definitions_new RENAME TO report_definitions;
CREATE UNIQUE INDEX report_definitions_of_institution ON report_definitions(name) WHERE owner IS NULL;
CREATE INDEX report_definitions_by_group ON report_definitions(group_id) WHERE group_id IS NOT NULL;
-- Until here only the owner saved a report.
ALTER TABLE report_revisions ADD COLUMN saved_by INTEGER REFERENCES staff_accounts(id) ON DELETE SET NULL;
UPDATE report_revisions SET saved_by=(SELECT owner FROM report_definitions d WHERE d.id=report_id);
