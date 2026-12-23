-- SPDX-License-Identifier: GPL-3.0-or-later
-- 294: what arrived of the order lines a staff member created, told on their home until they
-- say they saw it (docs/specs/interface/noticeboard.md, item 10). The day, the copies and
-- the title are the line's; undoing the receipt takes the row away. Created only if
-- missing, so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_arrivals (
    staff_id INTEGER NOT NULL REFERENCES staff_accounts (id) ON DELETE CASCADE,
    line_id  INTEGER NOT NULL REFERENCES order_lines (id) ON DELETE CASCADE,
    PRIMARY KEY (staff_id, line_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS order_arrivals_by_line ON order_arrivals (line_id);
