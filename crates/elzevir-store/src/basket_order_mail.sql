-- SPDX-License-Identifier: GPL-3.0-or-later
-- 197: a basket's order sent to its vendor by e-mail (docs/specs/acquisitions/orders.md,
-- item 8). Texts take the kind `ORDER`, the library's own `ACQORDER`, so they are rebuilt;
-- short texts are for patrons' phones and an order has none. Each send is kept with the
-- basket, as Koha logs `ACQUISITION ORDER`: when, by whom and to which address.
CREATE TABLE notice_texts_new (
    kind    TEXT PRIMARY KEY
            CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE',
                            'RENEWAL', 'CHECKOUT', 'CHECKIN', 'SUGGESTION_ACCEPTED',
                            'SUGGESTION_REJECTED', 'SUGGESTION_ORDERED',
                            'SUGGESTION_AVAILABLE', 'CLAIM', 'SERIAL_ALERT', 'ORDER')),
    subject TEXT NOT NULL,
    body    TEXT NOT NULL
);
INSERT INTO notice_texts_new SELECT * FROM notice_texts;
DROP TABLE notice_texts;
ALTER TABLE notice_texts_new RENAME TO notice_texts;
CREATE TABLE IF NOT EXISTS basket_order_mails (
    id        INTEGER PRIMARY KEY,
    basket_id INTEGER NOT NULL REFERENCES baskets (id) ON DELETE CASCADE,
    sent_at   TEXT NOT NULL,
    staff_id  INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    recipient TEXT NOT NULL CHECK (length(recipient) BETWEEN 1 AND 254)
) STRICT;
CREATE INDEX IF NOT EXISTS basket_order_mails_by_basket ON basket_order_mails (basket_id, id);
