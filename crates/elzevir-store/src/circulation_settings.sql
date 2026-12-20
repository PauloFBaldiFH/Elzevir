-- SPDX-License-Identifier: GPL-3.0-or-later
-- 220: the circulation choices the library saves, one row for the institution
-- (ADR 0021, item 4; docs/specs/operations/policy-choices.md, item 12). One column per
-- choice of `data/elzevir/policy-choices.json` whose domain is `circulation`; an empty
-- column means `elzevir.toml` or Koha's default still gives the value. The step can run
-- again, for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS circulation_settings (
    id                   INTEGER PRIMARY KEY CHECK (id = 1),
    return_before_expiry INTEGER CHECK (return_before_expiry IS NULL
                                        OR return_before_expiry IN (0, 1)),
    row_version          INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT OR IGNORE INTO circulation_settings (id) VALUES (1);
