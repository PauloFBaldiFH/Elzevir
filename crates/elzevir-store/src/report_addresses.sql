-- SPDX-License-Identifier: GPL-3.0-or-later
-- Reports that answer at an address of the API (docs/specs/operations/reports.md, "Reports by
-- address"): for how many minutes an answer is given again, and who made it public.
CREATE TABLE IF NOT EXISTS report_addresses (
    report_id INTEGER PRIMARY KEY REFERENCES report_definitions(id) ON DELETE CASCADE,
    minutes INTEGER NOT NULL CHECK(minutes > 0),
    public_by INTEGER REFERENCES staff_accounts(id) ON DELETE SET NULL
) STRICT;
-- The keys of an account, each only as its SHA-256.
CREATE TABLE IF NOT EXISTS report_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    staff_id INTEGER NOT NULL REFERENCES staff_accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE CHECK(length(key_hash) = 64),
    made_on TEXT NOT NULL,
    until TEXT NOT NULL,
    last_run_on TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS report_keys_by_account ON report_keys(staff_id);
-- The kept results that no person kept, with the SHA-256 of what was asked.
CREATE TABLE IF NOT EXISTS report_answers (
    result_id INTEGER PRIMARY KEY REFERENCES report_results(id) ON DELETE CASCADE,
    asked TEXT NOT NULL CHECK(length(asked) = 64)
) STRICT;
