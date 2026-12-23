-- SPDX-License-Identifier: GPL-3.0-or-later
-- The methods the library receives payments in (evolution roadmap item W2-13;
-- docs/specs/circulation/account.md, item 50). Vendors have a list of their own, in
-- `payment_methods`. A payment keeps the name its method had in
-- `account_lines.payment_method`, a column added by `patron_payment_methods::add_column`,
-- so the register may drop a method.
CREATE TABLE IF NOT EXISTS patron_payment_methods (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(name) BETWEEN 1 AND 100)
) STRICT;
