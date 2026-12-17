-- SPDX-License-Identifier: GPL-3.0-or-later
-- 196: the import that wrote a record and the source row it came from
-- (docs/specs/catalog/import-recipe.md, "Keeping preserved cells and lineage";
-- ADR 0017). An activity is one import of one member, open while its cursor
-- writes pages. A source row keeps, for one Instance, the row identity, the
-- SHA-256 of the row as read and the preserved cells as a JSON array of
-- [header, value] pairs. Both outlive the batch: deleting the Instance deletes
-- its source rows, and the last source row of an ended activity takes the
-- activity with it. Created only if missing, so the step can run again for
-- fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS import_activities (
    id            INTEGER PRIMARY KEY,
    batch         TEXT NOT NULL CHECK(length(batch) BETWEEN 1 AND 128),
    selection     TEXT NOT NULL CHECK(length(selection) BETWEEN 1 AND 128),
    kind          TEXT NOT NULL CHECK(length(kind) BETWEEN 1 AND 32),
    origin        TEXT NOT NULL CHECK(length(trim(origin)) > 0),
    member_sha256 TEXT NOT NULL CHECK(length(member_sha256) = 64),
    recipe_sha256 TEXT NOT NULL CHECK(length(recipe_sha256) = 64),
    engine        TEXT NOT NULL CHECK(json_valid(engine) AND json_type(engine) = 'object'),
    staff_id      INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    started_at    TEXT NOT NULL,
    ended_at      TEXT,
    CHECK(ended_at IS NULL OR ended_at >= started_at)
) STRICT;
-- One open activity per cursor: later pages of the same selection reuse it.
CREATE UNIQUE INDEX IF NOT EXISTS import_activities_open
    ON import_activities (batch, selection) WHERE ended_at IS NULL;
CREATE TABLE IF NOT EXISTS import_source_rows (
    origin      TEXT NOT NULL CHECK(length(trim(origin)) > 0),
    system      TEXT NOT NULL CHECK(length(system) > 0),
    external_id TEXT NOT NULL CHECK(length(external_id) > 0),
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    activity_id INTEGER NOT NULL REFERENCES import_activities (id),
    row_sha256  TEXT NOT NULL CHECK(length(row_sha256) = 64),
    preserved   TEXT NOT NULL DEFAULT '[]'
                CHECK(json_valid(preserved) AND json_type(preserved) = 'array'),
    PRIMARY KEY (origin, system, external_id, instance_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS import_source_rows_by_instance ON import_source_rows (instance_id);
CREATE INDEX IF NOT EXISTS import_source_rows_by_activity ON import_source_rows (activity_id);
CREATE TRIGGER IF NOT EXISTS import_source_rows_last_of_activity
AFTER DELETE ON import_source_rows
WHEN NOT EXISTS (SELECT 1 FROM import_source_rows WHERE activity_id = OLD.activity_id)
BEGIN
    DELETE FROM import_activities WHERE id = OLD.activity_id AND ended_at IS NOT NULL;
END;
