-- SPDX-License-Identifier: GPL-3.0-or-later
-- What leaves a branch for another together, in one bag
-- (docs/specs/circulation/transfers.md, items 18 to 24). Each Item goes by its own transfer,
-- which its reading at the desk ends; the shipment only says which went together.
CREATE TABLE IF NOT EXISTS shipments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    from_branch INTEGER NOT NULL REFERENCES branches (id),
    to_branch INTEGER NOT NULL REFERENCES branches (id),
    sent_at TEXT NOT NULL,
    sent_by INTEGER,
    -- When the destination said that it had read everything there was.
    closed_at TEXT,
    CHECK (from_branch <> to_branch)
) STRICT;
CREATE INDEX IF NOT EXISTS shipments_by_destination ON shipments (to_branch, closed_at);
CREATE INDEX IF NOT EXISTS shipments_by_origin ON shipments (from_branch, closed_at);
CREATE TABLE IF NOT EXISTS shipment_items (
    shipment_id INTEGER NOT NULL REFERENCES shipments (id) ON DELETE CASCADE,
    -- The list keeps the number of an Item deleted later, as the transfers do.
    item_id INTEGER NOT NULL,
    -- None when the transfer was cancelled, or another took its place on the way.
    transfer_id INTEGER UNIQUE REFERENCES transfers (id) ON DELETE SET NULL,
    PRIMARY KEY (shipment_id, item_id)
) STRICT;
CREATE INDEX IF NOT EXISTS shipment_items_by_item ON shipment_items (item_id);
