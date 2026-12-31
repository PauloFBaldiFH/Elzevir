-- SPDX-License-Identifier: GPL-3.0-or-later
-- The repositories the library harvests by OAI-PMH, each harvest, and the records that
-- came (docs/specs/catalog/oai-harvesting.md, section 3).
CREATE TABLE IF NOT EXISTS harvest_sources (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT NOT NULL UNIQUE,
    address       TEXT NOT NULL,
    format        TEXT NOT NULL,
    set_spec      TEXT,
    own_network   INTEGER NOT NULL CHECK (own_network IN (0, 1)),
    paused        INTEGER NOT NULL CHECK (paused IN (0, 1)),
    -- The last harvest made before what is asked changed: the ones up to it say nothing of
    -- what the next one lacks.
    counted_after INTEGER NOT NULL DEFAULT 0,
    row_version   INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE TABLE IF NOT EXISTS harvest_runs (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id INTEGER NOT NULL REFERENCES harvest_sources (id) ON DELETE CASCADE,
    -- The account the batch is of. It may be deleted later, so there is no reference.
    operator  INTEGER NOT NULL,
    asked_at  TEXT NOT NULL,
    from_day  TEXT,
    again     INTEGER NOT NULL CHECK (again IN (0, 1)),
    state     TEXT NOT NULL CHECK (state IN ('waiting', 'running', 'done', 'failed', 'stopped')),
    ended_at  TEXT,
    -- `HarvestCounts` and the first records that could not enter, in JSON.
    counts    TEXT NOT NULL,
    refused   TEXT NOT NULL,
    batch     TEXT,
    problem   TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS harvest_runs_by_source ON harvest_runs (source_id, id);
-- One at a time for each repository.
CREATE UNIQUE INDEX IF NOT EXISTS harvest_runs_open ON harvest_runs (source_id)
    WHERE state IN ('waiting', 'running');
-- The number each record came with, to know which one a later deletion speaks of.
CREATE TABLE IF NOT EXISTS harvest_records (
    source_id  INTEGER NOT NULL REFERENCES harvest_sources (id) ON DELETE CASCADE,
    identifier TEXT NOT NULL,
    number     TEXT NOT NULL,
    agency     TEXT NOT NULL,
    -- When a harvest brought the word that the repository deleted it.
    deleted_at TEXT,
    -- 1 once a person chose to keep it here.
    kept       INTEGER NOT NULL DEFAULT 0 CHECK (kept IN (0, 1)),
    PRIMARY KEY (source_id, identifier)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS harvest_records_deleted ON harvest_records (source_id) WHERE deleted_at IS NOT NULL;
