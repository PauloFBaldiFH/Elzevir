-- SPDX-License-Identifier: GPL-3.0-or-later
-- 282: each renewal of a loan as a row of its own (docs/specs/circulation/renewal.md, item 6c;
-- Koha: `checkout_renewals`). The loan keeps how many and the latest; reports also ask where
-- and when each was made. It names the loan by the number the loan keeps after the return, and
-- no patron: the loan has the patron for as long as it may. `loan_renewals::migrate` fills in
-- the renewals from before.
CREATE TABLE IF NOT EXISTS loan_renewals (
    id         INTEGER PRIMARY KEY,
    loan_id    INTEGER NOT NULL,
    item_id    INTEGER NOT NULL,
    branch_id  INTEGER NOT NULL REFERENCES branches (id),
    renewed_at TEXT NOT NULL,
    channel    INTEGER CHECK (channel BETWEEN 1 AND 5)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS loan_renewals_by_loan ON loan_renewals (loan_id, renewed_at);
CREATE INDEX IF NOT EXISTS loan_renewals_by_item ON loan_renewals (item_id);
CREATE INDEX IF NOT EXISTS loan_renewals_by_day ON loan_renewals (substr(renewed_at, 1, 10));
