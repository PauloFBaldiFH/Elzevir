-- SPDX-License-Identifier: GPL-3.0-or-later
-- 167: label batches and the printing defaults (docs/specs/catalog/labels.md, items 54 to
-- 58 and 65). A batch's number is never given again once deleted (`AUTOINCREMENT`); the
-- switch may still give a lower free one (item 67). An entry goes with its Item, as Koha's
-- `ON DELETE CASCADE` does, and the batch's other entries keep their order.
CREATE TABLE label_batches (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    description TEXT CHECK (description IS NULL OR length(description) BETWEEN 1 AND 500),
    created_at  TEXT NOT NULL,
    -- No reference: the staff account may go, the batch stays.
    created_by  INTEGER,
    changed_at  TEXT NOT NULL,
    changed_by  INTEGER
) STRICT;
CREATE TABLE label_batch_entries (
    id       INTEGER PRIMARY KEY,
    batch_id INTEGER NOT NULL REFERENCES label_batches (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    item_id  INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE
) STRICT;
CREATE INDEX label_batch_entries_by_batch ON label_batch_entries (batch_id, position);
CREATE INDEX label_batch_entries_by_item ON label_batch_entries (item_id);
-- The design and sheet the quick prints use (item 65): one row, set to the factory ones.
CREATE TABLE label_print_defaults (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    design_id INTEGER REFERENCES label_designs (id),
    sheet_id  INTEGER REFERENCES print_sheets (id)
) STRICT;
INSERT INTO label_print_defaults (id, design_id, sheet_id)
VALUES (1, (SELECT id FROM label_designs WHERE factory = 'spine'),
        (SELECT id FROM print_sheets WHERE factory = 'a4_labels_65'));
