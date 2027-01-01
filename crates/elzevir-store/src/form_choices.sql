-- SPDX-License-Identifier: GPL-3.0-or-later
-- What somebody chose for the form of a record, in place of what its kind says
-- (docs/specs/catalog/record-templates.md, item 1c). A reminder of the screen: no part of
-- the record, and in no export.

CREATE TABLE IF NOT EXISTS instance_form_templates (
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    -- None for every field, the form "Complete".
    template_id INTEGER REFERENCES form_templates (id) ON DELETE CASCADE
) STRICT;

CREATE INDEX IF NOT EXISTS instance_form_templates_by_template
    ON instance_form_templates (template_id);
