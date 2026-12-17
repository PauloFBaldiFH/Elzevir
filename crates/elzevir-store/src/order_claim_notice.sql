-- SPDX-License-Identifier: GPL-3.0-or-later
-- 203: the claim of late order lines sent to a vendor (docs/specs/acquisitions/late-orders.md,
-- item 12). Texts take the kind `ORDER_CLAIM`, the library's own `ACQCLAIM`, so they are
-- rebuilt; a claim goes to a vendor's e-mail only and has no short text.
CREATE TABLE notice_texts_new (
    kind    TEXT PRIMARY KEY
            CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE',
                            'RENEWAL', 'CHECKOUT', 'CHECKIN', 'SUGGESTION_ACCEPTED',
                            'SUGGESTION_REJECTED', 'SUGGESTION_ORDERED',
                            'SUGGESTION_AVAILABLE', 'CLAIM', 'SERIAL_ALERT', 'ORDER',
                            'ORDER_CLAIM')),
    subject TEXT NOT NULL,
    body    TEXT NOT NULL
);
INSERT INTO notice_texts_new SELECT * FROM notice_texts;
DROP TABLE notice_texts;
ALTER TABLE notice_texts_new RENAME TO notice_texts;
