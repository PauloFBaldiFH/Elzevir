-- SPDX-License-Identifier: GPL-3.0-or-later
-- 180: the barcode prefix of a branch, for the branch, year and month format of
-- automatic barcodes (docs/specs/catalog/automatic-barcodes.md, item 6): 1 to 10 ASCII
-- letters or digits, no two branches with the same one, case ignored. A branch that came
-- from Koha takes its Koha code when the code fits, the first branch winning where two
-- codes differ only in case. A table beside `branches`, not a column, so the step can
-- run again for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS branch_barcode_prefixes (
    branch_id INTEGER PRIMARY KEY REFERENCES branches (id) ON DELETE CASCADE,
    prefix    TEXT NOT NULL COLLATE NOCASE UNIQUE
              CHECK (length(prefix) BETWEEN 1 AND 10 AND prefix NOT GLOB '*[^A-Za-z0-9]*')
) STRICT;
INSERT OR IGNORE INTO branch_barcode_prefixes (branch_id, prefix)
SELECT k.local_id, k.code
FROM koha_codes k
JOIN branches b ON b.id = k.local_id
WHERE k.kind = 1
  AND length(k.code) BETWEEN 1 AND 10
  AND k.code NOT GLOB '*[^A-Za-z0-9]*'
ORDER BY k.local_id;
