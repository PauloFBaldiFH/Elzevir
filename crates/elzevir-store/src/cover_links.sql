-- SPDX-License-Identifier: GPL-3.0-or-later
-- 116: the address of an Instance's cover at Google Books or Amazon, which the reader's
-- browser loads from the source; the server never keeps the image
-- (docs/specs/catalog/covers.md, items 25 to 27).
CREATE TABLE cover_links (
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    source      TEXT NOT NULL CHECK (source IN ('google', 'amazon')),
    address     TEXT NOT NULL CHECK (
        (source = 'google' AND address LIKE 'https://books.google.com/books/content?%')
        OR (source = 'amazon'
            AND address LIKE 'https://images-na.ssl-images-amazon.com/images/P/%')),
    found_at    INTEGER NOT NULL
) STRICT;
