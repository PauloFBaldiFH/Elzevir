-- SPDX-License-Identifier: GPL-3.0-or-later
-- The history of the tasks the server runs by itself (docs/specs/operations/tasks.md, items
-- 5 to 12). `daily_runs` keeps claiming the day of a daily task in the transaction of its
-- work; this table says what each run did. Created only if missing, so the step can run
-- again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS task_runs (
    id         INTEGER PRIMARY KEY,
    task       TEXT NOT NULL,
    day        TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at   TEXT,
    outcome    TEXT CHECK (outcome IN ('done', 'failed', 'interrupted')),
    handled    INTEGER NOT NULL DEFAULT 0,
    left_out   INTEGER NOT NULL DEFAULT 0,
    staff_id   INTEGER REFERENCES staff_accounts (id),
    CHECK ((ended_at IS NULL) = (outcome IS NULL))
);
CREATE INDEX IF NOT EXISTS task_runs_by_task ON task_runs (task, id);
CREATE UNIQUE INDEX IF NOT EXISTS task_runs_open ON task_runs (task) WHERE ended_at IS NULL;
