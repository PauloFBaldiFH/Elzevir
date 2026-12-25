-- SPDX-License-Identifier: GPL-3.0-or-later
-- 348: the terms marked as noise, which are not counted, and the day of the mark, which
-- expires like a count because a term may be somebody's name
-- (docs/specs/opac/searches-without-result.md, item 17).
CREATE TABLE IF NOT EXISTS missed_search_noise (
    term TEXT NOT NULL PRIMARY KEY CHECK (length(term) BETWEEN 3 AND 80),
    day  TEXT NOT NULL CHECK (length(day) = 10)
) STRICT, WITHOUT ROWID;
