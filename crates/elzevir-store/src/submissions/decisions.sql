-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the library decided about each work that was sent
-- (docs/specs/repository/academic-output.md, section 6). A work sent back and sent again has
-- one line for each time.
CREATE TABLE IF NOT EXISTS submission_decisions (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    submission_id INTEGER NOT NULL REFERENCES submissions (id) ON DELETE CASCADE,
    verdict       TEXT NOT NULL CHECK (verdict IN ('to_correct', 'approved', 'refused')),
    words         TEXT NOT NULL CHECK (length(words) <= 2000),
    staff_id      INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    decided_at    INTEGER NOT NULL,
    -- The work as it was approved, when the library changed it.
    changed       TEXT CHECK (changed IS NULL OR json_valid(changed)),
    deposit_id    BLOB REFERENCES repo_deposits (id) ON DELETE SET NULL
) STRICT;
CREATE INDEX IF NOT EXISTS submission_decisions_of ON submission_decisions (submission_id);
CREATE INDEX IF NOT EXISTS submission_decisions_by_staff ON submission_decisions (staff_id);
CREATE INDEX IF NOT EXISTS submission_decisions_by_deposit ON submission_decisions (deposit_id);
