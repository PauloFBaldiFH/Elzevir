-- SPDX-License-Identifier: GPL-3.0-or-later
-- 195: the Items an order line made when it was ordered (docs/specs/acquisitions/
-- orders.md, item 18), as Koha's `aqorders_items`. An Item belongs to at most one line;
-- deleting the Item or the line drops the link. Created only if missing, so the step
-- can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_line_items (
    item_id INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
    line_id INTEGER NOT NULL REFERENCES order_lines (id) ON DELETE CASCADE
) STRICT;
CREATE INDEX IF NOT EXISTS order_line_items_by_line ON order_line_items (line_id);
