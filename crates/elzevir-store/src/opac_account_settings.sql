-- SPDX-License-Identifier: GPL-3.0-or-later
-- 253: the choices about the patron's account in the OPAC that the library saves, one row
-- for the institution (ADR 0021, item 4; docs/specs/operations/policy-choices.md, item 36).
-- One column per choice of `data/elzevir/policy-choices.json` whose domain is `opac`; an
-- empty column means `elzevir.toml` or Koha's default still gives the value. The step can
-- run again, for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS opac_account_settings (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    patron_details  INTEGER CHECK (patron_details IN (0, 1)),
    approve_details INTEGER CHECK (approve_details IN (0, 1)),
    password_change INTEGER CHECK (password_change IN (0, 1)),
    row_version     INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT OR IGNORE INTO opac_account_settings (id) VALUES (1);
