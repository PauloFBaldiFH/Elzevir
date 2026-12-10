-- SPDX-License-Identifier: GPL-3.0-or-later
-- 97: the library's short texts of the notices for the phone
-- (docs/specs/circulation/message-preferences.md, item 23).
CREATE TABLE notice_short_texts (
    kind TEXT PRIMARY KEY
         CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD', 'ADVANCE', 'DUE',
                         'RENEWAL', 'CHECKOUT', 'CHECKIN')),
    body TEXT NOT NULL
);
