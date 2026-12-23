-- SPDX-License-Identifier: GPL-3.0-or-later
-- 291: what patrons say they already returned (docs/specs/circulation/return-claims.md;
-- evolution roadmap item W3-19).
--
-- `loan_id` and `item_id` are history: they keep the number of an ended loan and of a
-- deleted Item. `status_given` is the lost status the claim gave the Item, NULL when it was
-- lost before. A claim is open while it has no `outcome`; `found_at` is when the Item turned
-- up, also after it was given up.
CREATE TABLE IF NOT EXISTS return_claims (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    patron_id    INTEGER NOT NULL REFERENCES patrons (id),
    loan_id      INTEGER NOT NULL,
    item_id      INTEGER NOT NULL,
    made_at      TEXT NOT NULL,
    made_by      INTEGER,
    note         TEXT,
    status_given INTEGER,
    charged      INTEGER NOT NULL CHECK (charged IN (0, 1)),
    outcome      TEXT CHECK (outcome IN ('found', 'brought', 'lost', 'withdrawn')),
    settled_at   TEXT,
    found_at     TEXT,
    CHECK ((outcome IS NULL) = (settled_at IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS return_claims_by_patron ON return_claims (patron_id);
CREATE INDEX IF NOT EXISTS return_claims_by_item ON return_claims (item_id);
CREATE UNIQUE INDEX IF NOT EXISTS return_claims_one_per_loan
    ON return_claims (loan_id) WHERE outcome IS NOT 'withdrawn';
