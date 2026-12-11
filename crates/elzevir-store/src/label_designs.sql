-- SPDX-License-Identifier: GPL-3.0-or-later
-- 162: label designs (docs/specs/catalog/labels.md, items 32 to 38). The design itself is
-- one JSON document the domain checks before it is written (`Design::refusals`), as page
-- blocks are; the columns keep what the store compares: the name, the preferred sheet
-- and the state. A factory design keeps its name in Fluent while `name` is empty.
CREATE TABLE label_designs (
    id          INTEGER PRIMARY KEY,
    factory     TEXT UNIQUE CHECK (factory IS NULL OR length(factory) BETWEEN 1 AND 40),
    name        TEXT COLLATE NOCASE UNIQUE CHECK (name IS NULL OR length(name) BETWEEN 1 AND 100),
    description TEXT CHECK (description IS NULL OR length(description) BETWEEN 1 AND 500),
    sheet_id    INTEGER REFERENCES print_sheets (id),
    design      TEXT NOT NULL CHECK (json_valid(design)),
    state       TEXT NOT NULL DEFAULT 'in_use' CHECK (state IN ('in_use', 'retired')),
    row_version INTEGER NOT NULL DEFAULT 1,
    CHECK (name IS NOT NULL OR factory IS NOT NULL)
) STRICT;
CREATE INDEX label_designs_by_sheet ON label_designs (sheet_id) WHERE sheet_id IS NOT NULL;
-- Today's spine PDF as a design, on the factory sheet it prints on (item 36).
INSERT INTO label_designs (factory, sheet_id, design)
SELECT 'spine', id, '{"arrangement":"TextOnly","symbology":"Code39","barcode_width":800,'
    || '"bar_height":200,"font":"DejaVuSansMono","size":9,"line_spacing":108,'
    || '"across":"Centre","down":"Middle","outlines":false,"elements":[{"parts":'
    || '["CallNumber"],"style":"Bold","most_lines":1,"ellipsis":false,"split":true}]}'
FROM print_sheets WHERE factory = 'a4_labels_65';
-- Kind 18 of `koha_keys`: a label design by `creator_layouts.layout_id`, so that switching
-- again finds the designs it brought (item 51).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
