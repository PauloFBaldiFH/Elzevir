-- SPDX-License-Identifier: GPL-3.0-or-later
-- 241: what the notice of a hold cancelled by the library says (docs/specs/circulation/
-- holds.md, item 24). The hold is gone when the notice goes out, and the ended hold may
-- not name its patron, so the notice keeps the title and the reason until it is sent;
-- the row goes then.
CREATE TABLE IF NOT EXISTS notice_cancelled_holds (
    notice_id INTEGER PRIMARY KEY REFERENCES notices (id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    reason    TEXT NOT NULL
);
