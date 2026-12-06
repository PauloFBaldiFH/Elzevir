-- SPDX-License-Identifier: GPL-3.0-or-later
-- 110: kind 7 of `koha_keys`: a news item or page, by `additional_contents.id`, so that
-- switching again replaces what came before (docs/specs/interface/news-and-pages.md,
-- item 24).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL CHECK (kind IN (1, 2, 3, 4, 5, 6, 7)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
