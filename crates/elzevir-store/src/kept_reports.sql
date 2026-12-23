-- SPDX-License-Identifier: GPL-3.0-or-later
-- Results of reports that are kept (docs/specs/operations/reports.md, "Kept results"). What a
-- result says is in `content`, as JSON, and in its lines; both go when a patron in it is
-- anonymized, and the row stays until its validity to say so.
CREATE TABLE IF NOT EXISTS report_results (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id INTEGER NOT NULL REFERENCES report_definitions(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    -- The day of the library, from which the validity counts, and the instant in UTC.
    ran_on TEXT NOT NULL,
    ran_at TEXT NOT NULL,
    ran_by INTEGER REFERENCES staff_accounts(id) ON DELETE SET NULL,
    lines INTEGER NOT NULL CHECK(lines >= 0),
    -- The names of the personal fields it read, as a JSON list.
    personal TEXT NOT NULL,
    -- Whether it read something personal of patrons that no line names.
    anyone INTEGER NOT NULL CHECK(anyone IN (0,1)),
    -- The numbers of the branches and of the funds that decided what was read, as JSON lists.
    branches TEXT,
    funds TEXT,
    content TEXT,
    emptied_at TEXT,
    CHECK((content IS NULL) = (emptied_at IS NOT NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS report_results_by_report ON report_results(report_id);
CREATE TABLE IF NOT EXISTS report_result_lines (
    result_id INTEGER NOT NULL REFERENCES report_results(id) ON DELETE CASCADE,
    place INTEGER NOT NULL,
    cells TEXT NOT NULL,
    PRIMARY KEY(result_id,place)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS report_result_patrons (
    patron_id INTEGER NOT NULL REFERENCES patrons(id),
    result_id INTEGER NOT NULL REFERENCES report_results(id) ON DELETE CASCADE,
    PRIMARY KEY(patron_id,result_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS report_result_patrons_by_result ON report_result_patrons(result_id);
