-- SPDX-License-Identifier: GPL-3.0-or-later
-- 184: what acquisitions need from a vendor (docs/specs/acquisitions/vendors.md, items 14
-- to 20): its addresses and phone, the currencies and taxes of its prices, its discount
-- and delivery time, the payment methods and other names it keeps in its order, and the
-- contacts' acquisitions fields. Rates are fixed integers (ADR 0012): the tax rate in
-- ten-thousandths of one, the discount in ten-thousandths of a percentage point. Tables
-- beside `vendors` and `vendor_contacts`, not columns, so the step can run again for
-- fixtures that rebuild an older schema. A vendor without a row here is one of task 10.4,
-- read with list and invoice prices that include tax, as a new one starts (item 15).
CREATE TABLE IF NOT EXISTS vendor_purchasing (
    vendor_id            INTEGER PRIMARY KEY REFERENCES vendors (id) ON DELETE CASCADE,
    postal_address       TEXT NOT NULL CHECK (length(postal_address) <= 1000),
    physical_address     TEXT NOT NULL CHECK (length(physical_address) <= 1000),
    phone                TEXT NOT NULL CHECK (length(phone) <= 100),
    fax                  TEXT NOT NULL CHECK (length(fax) <= 100),
    website              TEXT NOT NULL CHECK (length(website) <= 255),
    account_number       TEXT NOT NULL CHECK (length(account_number) <= 100),
    kind                 TEXT NOT NULL CHECK (length(kind) <= 100),
    list_currency        TEXT REFERENCES currencies (code),
    invoice_currency     TEXT REFERENCES currencies (code),
    list_includes_tax    INTEGER NOT NULL CHECK (list_includes_tax IN (0, 1)),
    invoice_includes_tax INTEGER NOT NULL CHECK (invoice_includes_tax IN (0, 1)),
    tax_rate             INTEGER CHECK (tax_rate BETWEEN 0 AND 9999),
    discount             INTEGER CHECK (discount BETWEEN 0 AND 999999),
    delivery_days        INTEGER CHECK (delivery_days BETWEEN 0 AND 999)
) STRICT;
CREATE TABLE IF NOT EXISTS vendor_payment_methods (
    vendor_id INTEGER NOT NULL REFERENCES vendors (id) ON DELETE CASCADE,
    place     INTEGER NOT NULL CHECK (place >= 0),
    name      TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    PRIMARY KEY (vendor_id, place)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS vendor_other_names (
    vendor_id INTEGER NOT NULL REFERENCES vendors (id) ON DELETE CASCADE,
    place     INTEGER NOT NULL CHECK (place >= 0),
    name      TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    PRIMARY KEY (vendor_id, place)
) STRICT, WITHOUT ROWID;
-- The rule that orders and acquisitions claims need an e-mail address is the domain's
-- (item 20): the address is in `vendor_contacts`, out of reach of a check here.
CREATE TABLE IF NOT EXISTS vendor_contact_acquisitions (
    vendor_id            INTEGER NOT NULL,
    place                INTEGER NOT NULL,
    fax                  TEXT NOT NULL CHECK (length(fax) <= 100),
    orders               INTEGER NOT NULL CHECK (orders IN (0, 1)),
    acquisitions_claims  INTEGER NOT NULL CHECK (acquisitions_claims IN (0, 1)),
    acquisitions_primary INTEGER NOT NULL CHECK (acquisitions_primary IN (0, 1)),
    PRIMARY KEY (vendor_id, place),
    FOREIGN KEY (vendor_id, place) REFERENCES vendor_contacts (vendor_id, place)
        ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX IF NOT EXISTS vendor_contacts_one_acquisitions_primary
    ON vendor_contact_acquisitions (vendor_id) WHERE acquisitions_primary = 1;
