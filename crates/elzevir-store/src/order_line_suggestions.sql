-- SPDX-License-Identifier: GPL-3.0-or-later
-- 193: the accepted purchase suggestion an order line was made for
-- (docs/specs/acquisitions/orders.md, item 14; suggestions.md, item 21), as Koha's
-- `suggestions.ordernumber`. Removing or cancelling the line sets the suggestion back to
-- accepted through it. A line names at most one suggestion and a suggestion is ordered by
-- at most one line. Created only if missing, so the step can run again for fixtures that
-- rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_line_suggestions (
    line_id       INTEGER PRIMARY KEY REFERENCES order_lines (id) ON DELETE CASCADE,
    suggestion_id INTEGER NOT NULL UNIQUE REFERENCES suggestions (id) ON DELETE CASCADE
) STRICT;
