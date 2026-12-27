-- SPDX-License-Identifier: GPL-3.0-or-later
-- The "not for loan" statuses whose Items are read at the library (evolution roadmap item
-- W4-18; docs/specs/opac/search-and-record.md, item 4a). None at first.
CREATE TABLE IF NOT EXISTS statuses_read_here (
    status INTEGER PRIMARY KEY CHECK (status BETWEEN -99 AND 99 AND status NOT IN (0, -1))
) STRICT;
