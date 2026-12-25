-- SPDX-License-Identifier: GPL-3.0-or-later
-- 314: the mistakes the public reports in the records (docs/specs/opac/record-reports.md).
-- Moments are in milliseconds. A report goes with its record; one that names a patron loses
-- the name when the patron is anonymized. Who may report is a column of `catalog_settings`,
-- added by `record_reports::add_choice` when missing.
CREATE TABLE IF NOT EXISTS record_reports (
    id          INTEGER PRIMARY KEY,
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    note        TEXT NOT NULL CHECK (length(note) BETWEEN 5 AND 1000),
    patron_id   INTEGER REFERENCES patrons (id) ON DELETE SET NULL,
    reported_at INTEGER NOT NULL,
    solved_at   INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS record_reports_by_record ON record_reports (instance_id);
CREATE INDEX IF NOT EXISTS record_reports_by_patron
    ON record_reports (patron_id) WHERE patron_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS record_reports_waiting
    ON record_reports (reported_at, id) WHERE solved_at IS NULL;
