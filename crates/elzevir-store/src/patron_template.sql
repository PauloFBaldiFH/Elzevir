-- SPDX-License-Identifier: GPL-3.0-or-later
-- The categories of an additional patron field, none for every patron, and the template of
-- the desk form (docs/specs/circulation/patron-attributes.md, item 1, and patron-form.md,
-- items 15 to 24). What the form requires, folds or leaves out stays in the choices.

CREATE TABLE IF NOT EXISTS patron_field_categories (
    field_id    INTEGER NOT NULL REFERENCES patron_fields (id) ON DELETE CASCADE,
    category_id INTEGER NOT NULL REFERENCES patron_categories (id),
    PRIMARY KEY (field_id, category_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS patron_field_categories_by_category
    ON patron_field_categories (category_id);

-- The Standard template has no category. Without a row, or without a section, the form is
-- the original one.
CREATE TABLE IF NOT EXISTS patron_templates (
    id          INTEGER PRIMARY KEY,
    category_id INTEGER UNIQUE REFERENCES patron_categories (id) ON DELETE CASCADE,
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS patron_templates_standard
    ON patron_templates ((category_id IS NULL)) WHERE category_id IS NULL;

CREATE TABLE IF NOT EXISTS patron_template_sections (
    template_id INTEGER NOT NULL REFERENCES patron_templates (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    -- Empty for a section without a heading.
    name        TEXT NOT NULL,
    PRIMARY KEY (template_id, position)
) STRICT, WITHOUT ROWID;

-- A field of the program, by its name in the form, or an additional one.
CREATE TABLE IF NOT EXISTS patron_template_fields (
    template_id INTEGER NOT NULL,
    section     INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    field       TEXT CHECK (field <> ''),
    extra_id    INTEGER REFERENCES patron_fields (id) ON DELETE CASCADE,
    -- None in the Standard template, where the choices of the library say it.
    demand      TEXT CHECK (demand IN ('required', 'optional', 'folded', 'hidden')),
    label       TEXT CHECK (label <> ''),
    help        TEXT CHECK (help <> ''),
    -- `today`, or a text after `=`; the text of a list is the number of its option.
    starting    TEXT CHECK (starting = 'today' OR starting LIKE '=_%'),
    PRIMARY KEY (template_id, section, position),
    UNIQUE (template_id, field),
    UNIQUE (template_id, extra_id),
    CHECK ((field IS NULL) <> (extra_id IS NULL)),
    FOREIGN KEY (template_id, section)
        REFERENCES patron_template_sections (template_id, position) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
