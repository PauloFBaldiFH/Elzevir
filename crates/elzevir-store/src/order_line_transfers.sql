-- SPDX-License-Identifier: GPL-3.0-or-later
-- 205: order lines moved to another vendor's basket (docs/specs/acquisitions/orders.md,
-- item 20; Koha: `aqorders_transfers`). The line that moved is cancelled and a copy takes
-- its place in the other basket; this row joins the two, with the day of the move. A line
-- is moved away once and arrives once, so both ends are unique. Created only if missing,
-- so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_line_transfers (
    from_line_id   INTEGER PRIMARY KEY REFERENCES order_lines (id) ON DELETE CASCADE,
    to_line_id     INTEGER NOT NULL UNIQUE REFERENCES order_lines (id) ON DELETE CASCADE,
    transferred_on TEXT NOT NULL
        CHECK (transferred_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]')
) STRICT;
