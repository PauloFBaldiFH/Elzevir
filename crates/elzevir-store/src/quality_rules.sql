-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the library expects of a record (docs/specs/catalog/quality-rules.md).

-- A rule: one property of a Work (2), an Instance (3) or an Item (4). `measured_through` is
-- the last Instance read for it, and is empty once the whole catalog was read.
CREATE TABLE IF NOT EXISTS quality_rules (
    id               INTEGER PRIMARY KEY,
    entity           INTEGER NOT NULL CHECK (entity BETWEEN 2 AND 4),
    property         TEXT NOT NULL CHECK (property <> ''),
    measured_through INTEGER,
    UNIQUE (entity, property)
) STRICT;

-- The version of the set, for an edit.
CREATE TABLE IF NOT EXISTS quality_settings (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT OR IGNORE INTO quality_settings (id) VALUES (1);

-- The rules each record misses, written with the record (item 7).
CREATE TABLE IF NOT EXISTS quality_misses (
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    rule_id     INTEGER NOT NULL REFERENCES quality_rules (id) ON DELETE CASCADE,
    PRIMARY KEY (instance_id, rule_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS quality_misses_by_rule ON quality_misses (rule_id);

-- The titles that wait for the cataloger (items 24 to 28), by where they came from: `order`
-- for the first copy received on one, `desk` for a record created at the desk (W3-18).
CREATE TABLE IF NOT EXISTS instances_to_catalog (
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    origin      TEXT NOT NULL CHECK (origin IN ('order', 'desk')),
    since       TEXT NOT NULL CHECK (since GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    -- Who created a record at the desk.
    created_by  INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL
) STRICT;
CREATE INDEX IF NOT EXISTS instances_to_catalog_by_day
    ON instances_to_catalog (origin, since, instance_id);

-- The values a new record starts with, one set for each content type of the official list
-- (docs/specs/catalog/record-creation.md, items 37 to 46). `record` is the set as the
-- form reads it, without a title.
CREATE TABLE IF NOT EXISTS record_defaults (
    content     TEXT PRIMARY KEY CHECK (content <> ''),
    record      TEXT NOT NULL CHECK (json_valid(record)),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
