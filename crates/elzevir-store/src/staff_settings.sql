-- SPDX-License-Identifier: GPL-3.0-or-later
-- 259: the choices about staff accounts that the library saves, one row for the institution
-- (ADR 0021, item 4; docs/specs/operations/policy-choices.md, item 42). One column per
-- choice of `data/elzevir/policy-choices.json` whose domain is `staff`; an empty column
-- means Koha's default still gives the value. The step can run again, for fixtures that
-- rebuild an older schema.
CREATE TABLE IF NOT EXISTS staff_settings (
    id                      INTEGER PRIMARY KEY CHECK (id = 1),
    protect_system_accounts INTEGER CHECK (protect_system_accounts IN (0, 1)),
    record_sign_ins         INTEGER CHECK (record_sign_ins IN (0, 1)),
    row_version             INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT OR IGNORE INTO staff_settings (id) VALUES (1);
