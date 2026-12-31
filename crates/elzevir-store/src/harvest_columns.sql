-- SPDX-License-Identifier: GPL-3.0-or-later
-- Columns of the repositories, added when missing (`harvest_sources::add_columns`).
-- The daily harvest of a repository and the message about it
-- (docs/specs/catalog/oai-harvesting.md, items 19 and 20).
-- The account whose batches the daily harvests make; NULL while nobody turned them on. It may
-- be deleted later, so there is no reference.
ALTER TABLE harvest_sources ADD COLUMN daily_by INTEGER;
ALTER TABLE harvest_sources ADD COLUMN report_to TEXT;
ALTER TABLE harvest_runs ADD COLUMN automatic INTEGER NOT NULL DEFAULT 0 CHECK (automatic IN (0, 1));
ALTER TABLE harvest_runs ADD COLUMN mail TEXT CHECK (mail IN ('waiting', 'sent', 'not_sent'));
-- The repositories that hold authorities (docs/specs/catalog/oai-harvesting.md, section 5).
ALTER TABLE harvest_sources ADD COLUMN holds TEXT NOT NULL DEFAULT 'records'
    CHECK (holds IN ('records', 'authorities'));
ALTER TABLE harvest_runs ADD COLUMN holds TEXT NOT NULL DEFAULT 'records'
    CHECK (holds IN ('records', 'authorities'));
-- The digests of the files of authorities in the batch, in JSON: each is in
-- `authority_documents` once it is confirmed.
ALTER TABLE harvest_runs ADD COLUMN files TEXT NOT NULL DEFAULT '[]';
-- When a harvest brought the word that an authority that is here changed there, its heading
-- there, and the fingerprint of what it says there.
ALTER TABLE harvest_records ADD COLUMN changed_at TEXT;
ALTER TABLE harvest_records ADD COLUMN changed_to TEXT;
ALTER TABLE harvest_records ADD COLUMN changed_said TEXT;
