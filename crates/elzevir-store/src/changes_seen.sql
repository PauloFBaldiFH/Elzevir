-- SPDX-License-Identifier: GPL-3.0-or-later
-- 333: the version up to which each staff account saw what changed
-- (docs/specs/operations/what-changed.md, items 12 and 13). An account created later starts
-- at the version of its first day, so nothing older is new to it. Runs twice.
CREATE TABLE IF NOT EXISTS staff_changes_seen (
    staff_id   INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    photograph INTEGER NOT NULL REFERENCES release_photographs (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS staff_changes_seen_by_photograph ON staff_changes_seen (photograph);
CREATE TRIGGER IF NOT EXISTS staff_account_starts_at_version AFTER INSERT ON staff_accounts
BEGIN
    INSERT INTO staff_changes_seen (staff_id, photograph)
    SELECT new.id, id FROM release_photographs ORDER BY id DESC LIMIT 1;
END;
