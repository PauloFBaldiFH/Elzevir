-- SPDX-License-Identifier: GPL-3.0-or-later
-- 120: the sketch of each cover, its colours on a 6 x 9 grid as 162 lowercase hexadecimal
-- digits, which a page draws at once while the picture loads or when it cannot
-- (docs/specs/catalog/covers.md, item 29). Covers kept before have none.
ALTER TABLE covers ADD COLUMN sketch TEXT
    CHECK (sketch IS NULL OR (length(sketch) = 162 AND sketch NOT GLOB '*[^0-9a-f]*'));
ALTER TABLE cover_links ADD COLUMN sketch TEXT
    CHECK (sketch IS NULL OR (length(sketch) = 162 AND sketch NOT GLOB '*[^0-9a-f]*'));
