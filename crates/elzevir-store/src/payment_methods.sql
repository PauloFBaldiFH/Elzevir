-- SPDX-License-Identifier: GPL-3.0-or-later
-- 185: the library's list of payment methods (docs/specs/acquisitions/vendors.md, item 18),
-- kept as the suggestion reasons are: a name unique without regard to case. A vendor keeps
-- the names it chose in `vendor_payment_methods`, so renaming or removing one here changes
-- no vendor. Created only if missing, so the step can run again for fixtures that rebuild
-- an older schema.
CREATE TABLE IF NOT EXISTS payment_methods (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(name) BETWEEN 1 AND 100)
) STRICT;
