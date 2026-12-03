-- SPDX-License-Identifier: GPL-3.0-or-later
-- 82: automatic renewal (docs/specs/circulation/automatic-renewal.md). A loan is marked
-- at checkout and keeps the result of the last daily run (Koha: `issues.auto_renew` and
-- `auto_renew_error`); a patron may turn it off (Koha: `borrowers.autorenew_checkouts`).
ALTER TABLE loans ADD COLUMN auto_renew INTEGER NOT NULL DEFAULT 0 CHECK (auto_renew IN (0, 1));
ALTER TABLE loans ADD COLUMN auto_renew_result TEXT;
ALTER TABLE patrons ADD COLUMN auto_renew INTEGER NOT NULL DEFAULT 1 CHECK (auto_renew IN (0, 1));
