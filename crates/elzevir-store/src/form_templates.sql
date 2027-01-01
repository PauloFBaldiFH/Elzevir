-- SPDX-License-Identifier: GPL-3.0-or-later
-- The record templates (docs/specs/catalog/record-templates.md): what the cataloging form
-- shows. Nothing here is part of a record.

CREATE TABLE IF NOT EXISTS form_templates (
    id          INTEGER PRIMARY KEY,
    -- The library's order, from 1; no two are equal, except inside a command.
    position    INTEGER NOT NULL,
    name        TEXT NOT NULL CHECK (name <> ''),
    description TEXT NOT NULL DEFAULT '',
    is_on       INTEGER NOT NULL DEFAULT 0 CHECK (is_on IN (0, 1)),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;

-- The records it opens for: 1 a class of Work, 2 a content type, 3 a mode of issuance.
CREATE TABLE IF NOT EXISTS form_template_uses (
    template_id INTEGER NOT NULL REFERENCES form_templates (id) ON DELETE CASCADE,
    kind        INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 3),
    code        TEXT NOT NULL CHECK (code <> ''),
    PRIMARY KEY (template_id, kind, code)
) STRICT, WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS form_template_sections (
    template_id INTEGER NOT NULL REFERENCES form_templates (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    name        TEXT NOT NULL CHECK (name <> ''),
    is_folded   INTEGER NOT NULL DEFAULT 0 CHECK (is_folded IN (0, 1)),
    PRIMARY KEY (template_id, position)
) STRICT, WITHOUT ROWID;

-- A field: a property of the ontology of a Work (2), an Instance (3) or an Item (4), or a
-- part of one that the form shows apart, such as `provisionActivity.place`.
CREATE TABLE IF NOT EXISTS form_template_fields (
    template_id INTEGER NOT NULL,
    section     INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    entity      INTEGER NOT NULL CHECK (entity BETWEEN 2 AND 4),
    property    TEXT NOT NULL CHECK (property <> ''),
    demand      TEXT NOT NULL CHECK (demand IN ('required', 'recommended', 'optional', 'folded')),
    is_single   INTEGER NOT NULL DEFAULT 0 CHECK (is_single IN (0, 1)),
    -- The library's own name and help; none for the official ones.
    label       TEXT CHECK (label <> ''),
    help        TEXT CHECK (help <> ''),
    PRIMARY KEY (template_id, section, position),
    UNIQUE (template_id, entity, property),
    FOREIGN KEY (template_id, section)
        REFERENCES form_template_sections (template_id, position) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
