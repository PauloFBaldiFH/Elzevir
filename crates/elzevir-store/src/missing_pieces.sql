-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the last count of a kit missed of its pieces (docs/specs/circulation/kits.md, items 6
-- and 13). The pieces themselves are statements of the Item. The number of an Item is never
-- given again, so a kit deleted keeps its lines, and has them when it comes back.
CREATE TABLE IF NOT EXISTS missing_pieces (
    item_id INTEGER NOT NULL,
    -- The name of the piece, as the list has it.
    piece   TEXT NOT NULL,
    missing INTEGER NOT NULL CHECK (missing > 0),
    since   TEXT NOT NULL,
    PRIMARY KEY (item_id, piece)
) STRICT, WITHOUT ROWID;
