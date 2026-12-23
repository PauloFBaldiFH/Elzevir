-- SPDX-License-Identifier: GPL-3.0-or-later
-- Delivery of a report (docs/specs/operations/reports.md, "Delivery of a report"): the
-- addresses outside the accounts and who marked them for personal data.
CREATE TABLE IF NOT EXISTS report_destinations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
    email TEXT NOT NULL CHECK(length(email) BETWEEN 3 AND 254),
    personal INTEGER NOT NULL DEFAULT 0 CHECK(personal IN (0, 1)),
    marked_by INTEGER REFERENCES staff_accounts(id) ON DELETE SET NULL,
    CHECK(personal OR marked_by IS NULL)
) STRICT;
-- The address each account gave for what is sent to it.
CREATE TABLE IF NOT EXISTS report_account_mail (
    staff_id INTEGER PRIMARY KEY REFERENCES staff_accounts(id) ON DELETE CASCADE,
    email TEXT NOT NULL CHECK(length(email) BETWEEN 3 AND 254)
) STRICT;
-- Who gets the results of a schedule.
CREATE TABLE IF NOT EXISTS report_recipients (
    schedule_id INTEGER NOT NULL REFERENCES report_schedules(id) ON DELETE CASCADE,
    staff_id INTEGER REFERENCES staff_accounts(id) ON DELETE CASCADE,
    destination_id INTEGER REFERENCES report_destinations(id) ON DELETE CASCADE,
    CHECK((staff_id IS NULL) <> (destination_id IS NULL)),
    UNIQUE(schedule_id, staff_id),
    UNIQUE(schedule_id, destination_id)
) STRICT;
CREATE INDEX IF NOT EXISTS report_recipients_by_account ON report_recipients(staff_id);
CREATE INDEX IF NOT EXISTS report_recipients_by_destination
    ON report_recipients(destination_id);
-- The schedules that also send a result without lines.
CREATE TABLE IF NOT EXISTS report_sent_empty (
    schedule_id INTEGER PRIMARY KEY REFERENCES report_schedules(id) ON DELETE CASCADE
) STRICT;
-- What became of each result for each of them. It goes with the result.
CREATE TABLE IF NOT EXISTS report_deliveries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    result_id INTEGER NOT NULL REFERENCES report_results(id) ON DELETE CASCADE,
    staff_id INTEGER REFERENCES staff_accounts(id) ON DELETE CASCADE,
    destination_id INTEGER REFERENCES report_destinations(id) ON DELETE CASCADE,
    state TEXT NOT NULL DEFAULT 'waiting',
    since TEXT NOT NULL,
    at TEXT,
    CHECK((staff_id IS NULL) <> (destination_id IS NULL)),
    UNIQUE(result_id, staff_id),
    UNIQUE(result_id, destination_id)
) STRICT;
CREATE INDEX IF NOT EXISTS report_deliveries_by_account ON report_deliveries(staff_id);
CREATE INDEX IF NOT EXISTS report_deliveries_by_destination ON report_deliveries(destination_id);
CREATE INDEX IF NOT EXISTS report_deliveries_waiting ON report_deliveries(id)
    WHERE state = 'waiting';
