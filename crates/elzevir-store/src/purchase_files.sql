-- SPDX-License-Identifier: GPL-3.0-or-later
-- 368: the documents of a purchase, on a basket or on an invoice
-- (docs/specs/acquisitions/purchase-documents.md; Koha: `misc_files` with the table tag
-- `aqinvoices`). The bytes stay in the digital repository's storage, named by
-- `object_hash`; the portal reads `repo_versions` and never this table. Neither a basket
-- nor an invoice is deleted while it has documents. A number is never given again, so an
-- old address never opens another document. Created only if missing, so the step can run
-- again.
CREATE TABLE IF NOT EXISTS purchase_files (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    basket_id   INTEGER REFERENCES baskets (id) ON DELETE RESTRICT,
    invoice_id  INTEGER REFERENCES invoices (id) ON DELETE RESTRICT,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    description TEXT NOT NULL CHECK (length(description) <= 255),
    media_type  TEXT NOT NULL,
    object_hash BLOB NOT NULL REFERENCES repo_objects (sha256) ON DELETE RESTRICT,
    added_by    INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    added_at    INTEGER NOT NULL,
    CHECK ((basket_id IS NULL) <> (invoice_id IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS purchase_files_of_basket ON purchase_files (basket_id)
    WHERE basket_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS purchase_files_of_invoice ON purchase_files (invoice_id)
    WHERE invoice_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS purchase_files_by_hash ON purchase_files (object_hash);
CREATE INDEX IF NOT EXISTS purchase_files_by_staff ON purchase_files (added_by)
    WHERE added_by IS NOT NULL;
