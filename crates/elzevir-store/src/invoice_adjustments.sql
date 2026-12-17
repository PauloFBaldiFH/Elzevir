-- SPDX-License-Identifier: GPL-3.0-or-later
-- 201: invoices' adjustments and the library's reasons for them
-- (docs/specs/acquisitions/receiving.md, items 6 and 7). An adjustment has an amount in
-- millionths that may be negative (a credit), the name of its reason as the list named
-- it then, a note of up to 2,000 characters, the fund it is charged to and whether it
-- counts as ordered while the invoice is open (Koha: `aqinvoice_adjustments`); it goes
-- with its invoice, as Koha's foreign key does, and a fund it names is not deleted
-- (Koha's foreign key sets the fund to NULL). A reason's name is unique by its key,
-- trimmed and lowercased by the writer, since SQLite's NOCASE folds ASCII only (Koha:
-- authorised values `ADJ_REASON`). Created only if missing, so the step can run again for
-- fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS invoice_adjustments (
    id                  INTEGER PRIMARY KEY,
    row_version         INTEGER NOT NULL DEFAULT 1,
    invoice_id          INTEGER NOT NULL REFERENCES invoices (id) ON DELETE CASCADE,
    amount              INTEGER NOT NULL
        CHECK (amount BETWEEN -999999999999999999 AND 999999999999999999),
    reason              TEXT CHECK (length(reason) BETWEEN 1 AND 100),
    note                TEXT NOT NULL DEFAULT '' CHECK (length(note) <= 2000),
    fund_id             INTEGER REFERENCES funds (id),
    encumber_while_open INTEGER NOT NULL CHECK (encumber_while_open IN (0, 1)),
    CHECK (amount <> 0 OR reason IS NOT NULL)
) STRICT;
CREATE INDEX IF NOT EXISTS invoice_adjustments_by_invoice ON invoice_adjustments (invoice_id);
CREATE INDEX IF NOT EXISTS invoice_adjustments_by_fund ON invoice_adjustments (fund_id);
CREATE TABLE IF NOT EXISTS adjustment_reasons (
    id       INTEGER PRIMARY KEY,
    name     TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    name_key TEXT NOT NULL UNIQUE CHECK (length(name_key) BETWEEN 1 AND 400)
) STRICT;
