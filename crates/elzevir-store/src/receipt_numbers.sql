-- SPDX-License-Identifier: GPL-3.0-or-later
-- How far each series of receipt numbers went (docs/specs/circulation/receipts.md, item 9).
-- `series` is what its numbers start with, empty for the one of the whole library. The
-- number itself is `account_lines.receipt_number`, a column added by
-- `receipt_numbers::add_column`, and the library's choices are columns of
-- `circulation_settings`. Running the step again changes nothing.
CREATE TABLE IF NOT EXISTS receipt_series (
    series TEXT PRIMARY KEY,
    last   INTEGER NOT NULL CHECK (last >= 0)
) STRICT, WITHOUT ROWID;
