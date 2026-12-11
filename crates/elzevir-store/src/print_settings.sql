-- SPDX-License-Identifier: GPL-3.0-or-later
-- 155: sheets and printer adjustments for labels and patron cards
-- (docs/specs/catalog/labels.md, items 8 to 21). Lengths are whole micrometres; the unit
-- only says how forms show them. A factory sheet keeps its name in Fluent while `name` is
-- empty. The geometry rules that need arithmetic (a column or row that starts off the page,
-- padding inside the label) are checked by the domain before a row is written; the checks
-- here keep each value in range. The labels and cards permission leaves cataloguing, so
-- every account and profile with cataloguing keeps the work (item 21).
CREATE TABLE printer_adjustments (
    id            INTEGER PRIMARY KEY,
    name          TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(name) BETWEEN 1 AND 100),
    tray          TEXT CHECK (tray IS NULL OR length(tray) BETWEEN 1 AND 40),
    unit          TEXT NOT NULL CHECK (unit IN ('mm', 'cm', 'in', 'pt')),
    offset_across INTEGER NOT NULL CHECK (offset_across BETWEEN -50000 AND 50000),
    offset_down   INTEGER NOT NULL CHECK (offset_down BETWEEN -50000 AND 50000),
    creep_across  INTEGER NOT NULL CHECK (creep_across BETWEEN -50000 AND 50000),
    creep_down    INTEGER NOT NULL CHECK (creep_down BETWEEN -50000 AND 50000),
    state         TEXT NOT NULL DEFAULT 'in_use' CHECK (state IN ('in_use', 'retired')),
    row_version   INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE TABLE print_sheets (
    id            INTEGER PRIMARY KEY,
    kind          TEXT NOT NULL CHECK (kind IN ('labels', 'cards')),
    factory       TEXT UNIQUE CHECK (factory IS NULL OR length(factory) BETWEEN 1 AND 40),
    name          TEXT COLLATE NOCASE CHECK (name IS NULL OR length(name) BETWEEN 1 AND 100),
    description   TEXT CHECK (description IS NULL OR length(description) BETWEEN 1 AND 500),
    unit          TEXT NOT NULL CHECK (unit IN ('mm', 'cm', 'in', 'pt')),
    page_width    INTEGER NOT NULL CHECK (page_width BETWEEN 1 AND 1000000),
    page_height   INTEGER NOT NULL CHECK (page_height BETWEEN 1 AND 1000000),
    label_width   INTEGER NOT NULL CHECK (label_width BETWEEN 1 AND 1000000),
    label_height  INTEGER NOT NULL CHECK (label_height BETWEEN 1 AND 1000000),
    top_margin    INTEGER NOT NULL CHECK (top_margin BETWEEN 0 AND 1000000),
    left_margin   INTEGER NOT NULL CHECK (left_margin BETWEEN 0 AND 1000000),
    top_padding   INTEGER NOT NULL CHECK (top_padding BETWEEN 0 AND 1000000),
    left_padding  INTEGER NOT NULL CHECK (left_padding BETWEEN 0 AND 1000000),
    columns       INTEGER NOT NULL CHECK (columns BETWEEN 1 AND 99),
    rows          INTEGER NOT NULL CHECK (rows BETWEEN 1 AND 99),
    column_gap    INTEGER NOT NULL CHECK (column_gap BETWEEN 0 AND 1000000),
    row_gap       INTEGER NOT NULL CHECK (row_gap BETWEEN 0 AND 1000000),
    adjustment_id INTEGER REFERENCES printer_adjustments (id),
    state         TEXT NOT NULL DEFAULT 'in_use' CHECK (state IN ('in_use', 'retired')),
    row_version   INTEGER NOT NULL DEFAULT 1,
    CHECK (name IS NOT NULL OR factory IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX print_sheets_by_name ON print_sheets (kind, name) WHERE name IS NOT NULL;
CREATE INDEX print_sheets_by_adjustment ON print_sheets (adjustment_id)
    WHERE adjustment_id IS NOT NULL;
-- The two documents Elzevir printed before sheets existed (item 13).
INSERT INTO print_sheets (kind, factory, unit, page_width, page_height, label_width,
        label_height, top_margin, left_margin, top_padding, left_padding, columns, rows,
        column_gap, row_gap)
VALUES ('labels', 'a4_labels_65', 'mm', 210000, 297000, 38100, 21200, 10700, 4700, 0, 0,
        5, 13, 2500, 0),
       ('cards', 'a4_cards_10', 'mm', 210000, 297000, 85600, 54000, 7500, 14400, 4000, 4000,
        2, 5, 10000, 3000);
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'labels_and_cards' FROM staff_permissions
    WHERE permission = 'cataloguing';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'labels_and_cards' FROM staff_profile_permissions
    WHERE permission = 'cataloguing';
