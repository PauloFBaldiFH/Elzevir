-- SPDX-License-Identifier: GPL-3.0-or-later
-- Reports on a schedule (docs/specs/operations/reports.md, "Reports on a schedule"): the days
-- of the week, where Monday is 1 and Sunday 64, or one of the month; the time of the library;
-- the answers; and the last run, whose day is written before it begins.
CREATE TABLE IF NOT EXISTS report_schedules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id INTEGER NOT NULL REFERENCES report_definitions(id) ON DELETE CASCADE,
    staff_id INTEGER NOT NULL REFERENCES staff_accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    weekdays INTEGER CHECK(weekdays BETWEEN 1 AND 127),
    month_day INTEGER CHECK(month_day BETWEEN 1 AND 31),
    at TEXT NOT NULL,
    answers TEXT NOT NULL CHECK(json_valid(answers)),
    since TEXT NOT NULL,
    paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0, 1)),
    ran_day TEXT,
    ran_at TEXT,
    lines INTEGER,
    stopped TEXT,
    strikes INTEGER NOT NULL DEFAULT 0,
    CHECK((weekdays IS NULL) <> (month_day IS NULL)),
    CHECK((ran_day IS NULL) = (ran_at IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS report_schedules_by_report ON report_schedules(report_id);
CREATE INDEX IF NOT EXISTS report_schedules_by_account ON report_schedules(staff_id);
-- The kept results that a schedule asked for. Without the schedule they are of its account.
CREATE TABLE IF NOT EXISTS report_scheduled_results (
    result_id INTEGER PRIMARY KEY REFERENCES report_results(id) ON DELETE CASCADE,
    schedule_id INTEGER NOT NULL REFERENCES report_schedules(id) ON DELETE CASCADE
) STRICT;
CREATE INDEX IF NOT EXISTS report_scheduled_results_by_schedule
    ON report_scheduled_results(schedule_id);
