-- SPDX-License-Identifier: GPL-3.0-or-later
-- The stations where patrons serve themselves (docs/specs/circulation/self-service.md). A
-- number is never given again, and a station taken away keeps its line, so that what was done
-- at it still says where. Run again, it adds only what is missing.
CREATE TABLE IF NOT EXISTS self_service_stations (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    row_version   INTEGER NOT NULL DEFAULT 1 CHECK (row_version >= 1),
    name          TEXT NOT NULL COLLATE NOCASE CHECK (length(name) BETWEEN 1 AND 80),
    branch_id     INTEGER NOT NULL REFERENCES branches (id),
    lends         INTEGER NOT NULL CHECK (lends IN (0, 1)),
    takes_back    INTEGER NOT NULL CHECK (takes_back IN (0, 1)),
    card_alone    INTEGER NOT NULL CHECK (card_alone IN (0, 1)),
    shows_loans   INTEGER NOT NULL CHECK (shows_loans IN (0, 1)),
    shows_holds   INTEGER NOT NULL CHECK (shows_holds IN (0, 1)),
    renews_owing  INTEGER NOT NULL CHECK (renews_owing IN (0, 1)),
    idle_seconds  INTEGER NOT NULL CHECK (idle_seconds BETWEEN 15 AND 600),
    active        INTEGER NOT NULL CHECK (active IN (0, 1)),
    removed       INTEGER NOT NULL DEFAULT 0 CHECK (removed IN (0, 1)),
    -- SHA-256 of the code that waits to be typed, and until when, in UTC.
    code_hash     BLOB CHECK (length(code_hash) = 32),
    code_until    TEXT,
    -- SHA-256 of what the authorized browser keeps, and since when, in UTC.
    key_hash      BLOB UNIQUE CHECK (length(key_hash) = 32),
    authorized_at TEXT,
    CHECK (lends = 1 OR takes_back = 1),
    CHECK ((code_hash IS NULL) = (code_until IS NULL)),
    CHECK ((key_hash IS NULL) = (authorized_at IS NULL))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS self_service_stations_by_name
    ON self_service_stations (name) WHERE removed = 0;
CREATE INDEX IF NOT EXISTS self_service_stations_by_branch ON self_service_stations (branch_id);
-- The categories whose patrons read several books in one go at a station.
CREATE TABLE IF NOT EXISTS self_service_several (
    station_id  INTEGER NOT NULL REFERENCES self_service_stations (id) ON DELETE CASCADE,
    category_id INTEGER NOT NULL REFERENCES patron_categories (id) ON DELETE CASCADE,
    PRIMARY KEY (station_id, category_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS self_service_several_by_category ON self_service_several (category_id);
-- The station each loan, renewal and return was made at, beside its line of the log; none when a
-- patron borrowed on a phone or computer of their own.
CREATE TABLE IF NOT EXISTS self_service_acts (
    audit_seq  INTEGER PRIMARY KEY REFERENCES audit_log (seq),
    station_id INTEGER REFERENCES self_service_stations (id)
) STRICT;
CREATE INDEX IF NOT EXISTS self_service_acts_by_station
    ON self_service_acts (station_id, audit_seq);
