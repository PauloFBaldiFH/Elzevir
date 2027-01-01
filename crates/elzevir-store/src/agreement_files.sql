-- SPDX-License-Identifier: GPL-3.0-or-later
-- 503: an agreement about electronic resources has documents, as a basket and an invoice have
-- (docs/specs/acquisitions/electronic-resources.md, item 12). The register is written again,
-- since a table's CHECK does not change in place; the last number given goes along, so that no
-- number comes twice.
CREATE TABLE purchase_files_next (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    basket_id    INTEGER REFERENCES baskets (id) ON DELETE RESTRICT,
    invoice_id   INTEGER REFERENCES invoices (id) ON DELETE RESTRICT,
    agreement_id INTEGER REFERENCES online_agreements (id) ON DELETE RESTRICT,
    name         TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    description  TEXT NOT NULL CHECK (length(description) <= 255),
    media_type   TEXT NOT NULL,
    object_hash  BLOB NOT NULL REFERENCES repo_objects (sha256) ON DELETE RESTRICT,
    added_by     INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    added_at     INTEGER NOT NULL,
    CHECK ((basket_id IS NOT NULL) + (invoice_id IS NOT NULL) + (agreement_id IS NOT NULL) = 1)
) STRICT;
INSERT INTO purchase_files_next
    (id, basket_id, invoice_id, name, description, media_type, object_hash, added_by, added_at)
SELECT id, basket_id, invoice_id, name, description, media_type, object_hash, added_by, added_at
FROM purchase_files;
DELETE FROM sqlite_sequence WHERE name = 'purchase_files_next';
UPDATE sqlite_sequence SET name = 'purchase_files_next' WHERE name = 'purchase_files';
DROP TABLE purchase_files;
ALTER TABLE purchase_files_next RENAME TO purchase_files;
CREATE INDEX purchase_files_of_basket ON purchase_files (basket_id) WHERE basket_id IS NOT NULL;
CREATE INDEX purchase_files_of_invoice ON purchase_files (invoice_id)
    WHERE invoice_id IS NOT NULL;
CREATE INDEX purchase_files_of_agreement ON purchase_files (agreement_id)
    WHERE agreement_id IS NOT NULL;
CREATE INDEX purchase_files_by_hash ON purchase_files (object_hash);
CREATE INDEX purchase_files_by_staff ON purchase_files (added_by) WHERE added_by IS NOT NULL;
