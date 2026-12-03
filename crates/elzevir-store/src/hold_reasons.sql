-- SPDX-License-Identifier: GPL-3.0-or-later
-- 85: the reasons a library gives for cancelling a hold, and the reason an ended hold
-- keeps, by name as it was (docs/specs/circulation/holds.md, items 20 to 22).
CREATE TABLE hold_cancellation_reasons (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
ALTER TABLE ended_holds ADD COLUMN cancellation_reason TEXT;
