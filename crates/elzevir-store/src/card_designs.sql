-- SPDX-License-Identifier: GPL-3.0-or-later
-- 175: card designs (docs/specs/circulation/patron-cards.md, items 11 to 22). The design
-- itself is one JSON document the domain checks before it is written
-- (`CardDesign::refusals`), as label designs are; the columns keep what the store
-- compares: the name, the preferred cards sheet and the state. A factory design keeps its
-- name in Fluent while `name` is empty. The images and additional fields a design places
-- are read from its document when an image is deleted or a field stops being printed.
-- The additional patron fields printed on cards (item 15) are the rows of
-- `card_printed_fields`, so a field the library never marked is off. Every step can run
-- again, for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS card_designs (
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
CREATE INDEX IF NOT EXISTS card_designs_by_sheet ON card_designs (sheet_id)
    WHERE sheet_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS card_printed_fields (
    field_id INTEGER PRIMARY KEY REFERENCES patron_fields (id) ON DELETE CASCADE
) STRICT;
-- Today's patron card as a design, on the factory sheet it prints on (item 20).
INSERT OR IGNORE INTO card_designs (factory, sheet_id, design)
SELECT 'patron_card', id,
    '{"side":"Front","outlines":true,"grid":false,"unit":"Millimetre","date_langu'
    || 'age":"Printer","elements":[{"Text":{"position":{"across":4000,"down":7000},"'
    || 'parts":["HomeBranch"],"font":"Serif","style":"Bold","size":8,"line_spacing":'
    || '120,"width":77600,"align":"Left","most_lines":1,"ellipsis":true}},{"Text":{"'
    || 'position":{"across":4000,"down":13500},"parts":["FullName"],"font":"Serif","'
    || 'style":"Bold","size":13,"line_spacing":120,"width":77600,"align":"Left","mos'
    || 't_lines":2,"ellipsis":true}},{"Text":{"position":{"across":4000,"down":25500'
    || '},"parts":["Category"],"font":"Serif","style":"Regular","size":9,"line_spaci'
    || 'ng":120,"width":77600,"align":"Left","most_lines":1,"ellipsis":true}},{"Text'
    || '":{"position":{"across":4000,"down":25500},"parts":["ExpiresOn"],"font":"Ser'
    || 'if","style":"Regular","size":9,"line_spacing":120,"width":77600,"align":"Rig'
    || 'ht","most_lines":1,"ellipsis":true}},{"Barcode":{"position":{"across":12840,'
    || '"down":36000},"symbology":"Code39","width":700,"bar_height":160,"number":tru'
    || 'e}}]}'
FROM print_sheets WHERE factory = 'a4_cards_10';
