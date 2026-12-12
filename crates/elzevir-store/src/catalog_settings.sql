-- SPDX-License-Identifier: GPL-3.0-or-later
-- 178: the catalog settings the library changes on a staff screen, one row for the
-- institution (docs/specs/catalog/automatic-barcodes.md, item 16). An empty format means
-- `elzevir.toml` still gives it. The step can run again, for fixtures that rebuild an
-- older schema.
CREATE TABLE IF NOT EXISTS catalog_settings (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    auto_barcode TEXT CHECK (auto_barcode IS NULL OR auto_barcode IN
                     ('off', 'incremental', 'annual', 'branch_year_month', 'ean13')),
    row_version  INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT OR IGNORE INTO catalog_settings (id) VALUES (1);
