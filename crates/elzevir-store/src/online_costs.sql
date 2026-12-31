-- SPDX-License-Identifier: GPL-3.0-or-later
-- 505: what the library paid for each package of electronic resources: invoices, or parts
-- of them, and the months they pay for (docs/specs/acquisitions/electronic-resources.md,
-- section 10; Koha has nothing like it). An amount is in millionths of the active currency,
-- as the invoices'. The writer keeps an invoice that pays for a package. Created only if
-- missing, so the step can run again.
CREATE TABLE IF NOT EXISTS online_package_payments (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    package_id  INTEGER NOT NULL REFERENCES online_packages (id) ON DELETE CASCADE,
    invoice_id  INTEGER NOT NULL REFERENCES invoices (id) ON DELETE RESTRICT,
    amount      INTEGER NOT NULL CHECK (amount > 0),
    first_month TEXT NOT NULL CHECK (first_month GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]'),
    last_month  TEXT NOT NULL CHECK (last_month GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]'),
    CHECK (first_month <= last_month)
) STRICT;
CREATE INDEX IF NOT EXISTS online_package_payments_by_package
    ON online_package_payments (package_id);
CREATE INDEX IF NOT EXISTS online_package_payments_by_invoice
    ON online_package_payments (invoice_id);
