-- SPDX-License-Identifier: GPL-3.0-or-later
-- The choices about the technical services that the library saves, one row for the institution
-- (ADR 0021, item 4; docs/specs/operations/policy-choices.md, item 129). One column per choice
-- of `data/elzevir/policy-choices.json` whose domain is `technical`; an empty column means the
-- server's file or Koha's default still gives the value.
CREATE TABLE IF NOT EXISTS technical_settings (
    id                      INTEGER PRIMARY KEY CHECK (id = 1),
    create_items            TEXT CHECK (create_items IN ('ordering', 'receiving', 'cataloguing')),
    fund_values_include_tax INTEGER CHECK (fund_values_include_tax IN (0, 1)),
    price_rounding          TEXT CHECK (price_rounding IN ('exact', 'nearest_cent')),
    orders_from             TEXT CHECK (length(orders_from) <= 254),
    orders_reply_to         TEXT CHECK (length(orders_reply_to) <= 254),
    row_version             INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT OR IGNORE INTO technical_settings (id) VALUES (1);
