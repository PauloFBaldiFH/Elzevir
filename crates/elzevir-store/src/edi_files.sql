-- SPDX-License-Identifier: GPL-3.0-or-later
-- EDIFACT with vendors: files that come and go by themselves, and messages applied with
-- nobody at the page (docs/specs/acquisitions/edifact.md, items 78 to 90). The columns of
-- the connections and of the orders are in edi/exchange.rs.

-- What could not be done at the last round.
CREATE TABLE IF NOT EXISTS edi_faults (
    connection_id INTEGER NOT NULL REFERENCES edi_connections (id) ON DELETE CASCADE,
    -- Empty when it is of no file.
    file          TEXT NOT NULL,
    kind          TEXT NOT NULL,
    PRIMARY KEY (connection_id, file, kind)
) STRICT, WITHOUT ROWID;
