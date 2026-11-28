-- SPDX-License-Identifier: GPL-3.0-or-later
CREATE TABLE IF NOT EXISTS patron_origins (
    origin TEXT NOT NULL, agency TEXT NOT NULL, external_id TEXT NOT NULL,
    patron_id INTEGER NOT NULL REFERENCES patrons(id) ON DELETE CASCADE,
    projection TEXT NOT NULL, imported_version INTEGER NOT NULL,
    PRIMARY KEY(origin, agency, external_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS patron_origins_by_patron ON patron_origins(patron_id);
CREATE TRIGGER IF NOT EXISTS forget_patron_origins AFTER UPDATE OF anonymized_at ON patrons
WHEN NEW.anonymized_at IS NOT NULL BEGIN
    DELETE FROM patron_origins WHERE patron_id = NEW.id;
END;
