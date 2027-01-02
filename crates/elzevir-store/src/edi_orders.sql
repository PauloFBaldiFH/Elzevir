-- SPDX-License-Identifier: GPL-3.0-or-later
-- EDIFACT with vendors: how orders go by a connection, and the orders that were made
-- and what the responses to them said (docs/specs/acquisitions/edifact.md, items 37 to 56).
-- The columns of the connections and of the messages are in edi/orders.rs.
CREATE TABLE IF NOT EXISTS edi_orders (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    connection_id INTEGER NOT NULL REFERENCES edi_connections (id),
    -- None once the basket was deleted.
    basket_id     INTEGER REFERENCES baskets (id) ON DELETE SET NULL,
    number        TEXT NOT NULL,
    is_test       INTEGER NOT NULL CHECK (is_test IN (0, 1)),
    made_at       TEXT NOT NULL,
    bytes         BLOB NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS edi_orders_by_connection ON edi_orders (connection_id);
CREATE INDEX IF NOT EXISTS edi_orders_by_basket ON edi_orders (basket_id);

-- What the vendor last said of an order line, the last response being the one that counts.
CREATE TABLE IF NOT EXISTS order_line_vendor_says (
    line_id      INTEGER PRIMARY KEY REFERENCES order_lines (id) ON DELETE CASCADE,
    -- The code of the standard for what was done; empty for what came from Koha.
    action       TEXT NOT NULL,
    said         TEXT NOT NULL CHECK (length(said) <= 2000),
    available_on TEXT,
    message_id   INTEGER REFERENCES edi_messages (id)
) STRICT;
CREATE INDEX IF NOT EXISTS order_line_vendor_says_by_message
    ON order_line_vendor_says (message_id);
