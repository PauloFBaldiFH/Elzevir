-- SPDX-License-Identifier: GPL-3.0-or-later
-- 248: what a payment's receipt by e-mail says, as it was when the payment was recorded
-- (docs/specs/circulation/account-messages.md, item 5). The choices of the library go to
-- `circulation_settings` in code (`circulation_settings::add_account_message_columns`).
CREATE TABLE IF NOT EXISTS notice_payments (
    notice_id INTEGER PRIMARY KEY REFERENCES notices (id) ON DELETE CASCADE,
    amount    INTEGER NOT NULL CHECK (amount > 0)
) STRICT;
CREATE TABLE IF NOT EXISTS notice_payment_lines (
    notice_id INTEGER NOT NULL REFERENCES notice_payments (notice_id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    debit     TEXT NOT NULL,
    title     TEXT,
    paid      INTEGER NOT NULL CHECK (paid > 0),
    remaining INTEGER NOT NULL CHECK (remaining >= 0),
    PRIMARY KEY (notice_id, position)
) STRICT, WITHOUT ROWID;
