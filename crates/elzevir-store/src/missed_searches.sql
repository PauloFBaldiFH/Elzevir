-- SPDX-License-Identifier: GPL-3.0-or-later
-- 343: what the public searched for and did not find: the words as they compare, the day
-- and how many times (docs/specs/opac/searches-without-result.md, item 8). There is no
-- column for who searched, from where or at what hour, and none may be added. Without a
-- rowid, whose order would tell the order of the searches.
CREATE TABLE IF NOT EXISTS missed_searches (
    day      TEXT NOT NULL CHECK (length(day) = 10),
    term     TEXT NOT NULL CHECK (length(term) BETWEEN 3 AND 80),
    searches INTEGER NOT NULL CHECK (searches > 0),
    PRIMARY KEY (day, term)
) STRICT, WITHOUT ROWID;
