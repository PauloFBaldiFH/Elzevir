-- SPDX-License-Identifier: GPL-3.0-or-later
-- 198: cancelling order lines (docs/specs/acquisitions/orders.md, item 19). The library's
-- reasons are kept as the payment methods are, a name unique without regard to case
-- (Koha's authorised values `ORDER_CANCELLATION_REASON`); a cancelled line keeps the day
-- and the reason's name it was cancelled with (Koha: `datecancellationprinted`,
-- `cancellationreason`), so renaming or removing a reason changes no line. Created only
-- if missing, so the step can run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_cancel_reasons (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(name) BETWEEN 1 AND 100)
) STRICT;
CREATE TABLE IF NOT EXISTS order_line_cancellations (
    line_id      INTEGER PRIMARY KEY REFERENCES order_lines (id) ON DELETE CASCADE,
    cancelled_on TEXT NOT NULL
        CHECK (cancelled_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    reason       TEXT CHECK (length(reason) BETWEEN 1 AND 100)
) STRICT;
