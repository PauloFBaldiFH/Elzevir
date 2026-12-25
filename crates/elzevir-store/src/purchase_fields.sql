-- SPDX-License-Identifier: GPL-3.0-or-later
-- 375: the library's own fields on baskets and invoices, and what fills them
-- (docs/specs/acquisitions/purchase-fields.md; Koha: `additional_fields` and
-- `additional_field_values` of `aqbasket` and `aqinvoices`). A value is an option of a
-- list, or a text (a date in ISO form) otherwise, and goes with its basket or invoice; it
-- is never changed in place, only put in and taken out, which the triggers note for the
-- acquisitions' search index, as `order_line_index.sql` and `invoice_index.sql` do.
-- Created only if missing, so the step can run again.
CREATE TABLE IF NOT EXISTS purchase_fields (
    id          INTEGER PRIMARY KEY,
    place       TEXT NOT NULL CHECK (place IN ('basket', 'invoice')),
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 256),
    kind        TEXT NOT NULL CHECK (kind IN ('text', 'date', 'list')),
    repeatable  INTEGER NOT NULL CHECK (repeatable IN (0, 1)),
    searchable  INTEGER NOT NULL CHECK (searchable IN (0, 1)),
    row_version INTEGER NOT NULL DEFAULT 1,
    UNIQUE (place, name)
) STRICT;
CREATE TABLE IF NOT EXISTS purchase_field_options (
    id       INTEGER PRIMARY KEY,
    field_id INTEGER NOT NULL REFERENCES purchase_fields (id),
    label    TEXT NOT NULL CHECK (length(label) BETWEEN 1 AND 256),
    position INTEGER NOT NULL,
    UNIQUE (field_id, label)
) STRICT;
CREATE TABLE IF NOT EXISTS purchase_field_values (
    id         INTEGER PRIMARY KEY,
    field_id   INTEGER NOT NULL REFERENCES purchase_fields (id),
    basket_id  INTEGER REFERENCES baskets (id) ON DELETE CASCADE,
    invoice_id INTEGER REFERENCES invoices (id) ON DELETE CASCADE,
    option_id  INTEGER REFERENCES purchase_field_options (id),
    text       TEXT,
    CHECK ((basket_id IS NULL) <> (invoice_id IS NULL)),
    CHECK ((option_id IS NULL) <> (text IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS purchase_field_values_of_basket
    ON purchase_field_values (basket_id) WHERE basket_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS purchase_field_values_of_invoice
    ON purchase_field_values (invoice_id) WHERE invoice_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS purchase_field_values_of_field
    ON purchase_field_values (field_id, option_id);
CREATE INDEX IF NOT EXISTS purchase_field_values_of_option
    ON purchase_field_values (option_id) WHERE option_id IS NOT NULL;
CREATE TRIGGER IF NOT EXISTS purchase_field_index_filled
    AFTER INSERT ON purchase_field_values BEGIN
    INSERT INTO order_line_changes (line_id)
        SELECT id FROM order_lines WHERE basket_id = NEW.basket_id;
    INSERT INTO invoice_changes (invoice_id)
        SELECT NEW.invoice_id WHERE NEW.invoice_id IS NOT NULL;
END;
CREATE TRIGGER IF NOT EXISTS purchase_field_index_emptied
    AFTER DELETE ON purchase_field_values BEGIN
    INSERT INTO order_line_changes (line_id)
        SELECT id FROM order_lines WHERE basket_id = OLD.basket_id;
    INSERT INTO invoice_changes (invoice_id)
        SELECT OLD.invoice_id WHERE OLD.invoice_id IS NOT NULL;
END;
CREATE TRIGGER IF NOT EXISTS purchase_field_index_searchable
    AFTER UPDATE OF searchable ON purchase_fields WHEN OLD.searchable <> NEW.searchable BEGIN
    INSERT INTO order_line_changes (line_id)
        SELECT l.id FROM purchase_field_values v JOIN order_lines l ON l.basket_id = v.basket_id
        WHERE v.field_id = NEW.id;
    INSERT INTO invoice_changes (invoice_id)
        SELECT invoice_id FROM purchase_field_values
        WHERE field_id = NEW.id AND invoice_id IS NOT NULL;
END;
CREATE TRIGGER IF NOT EXISTS purchase_field_index_relabelled
    AFTER UPDATE OF label ON purchase_field_options BEGIN
    INSERT INTO order_line_changes (line_id)
        SELECT l.id FROM purchase_field_values v JOIN order_lines l ON l.basket_id = v.basket_id
        WHERE v.option_id = NEW.id;
    INSERT INTO invoice_changes (invoice_id)
        SELECT invoice_id FROM purchase_field_values
        WHERE option_id = NEW.id AND invoice_id IS NOT NULL;
END;
