-- SPDX-License-Identifier: GPL-3.0-or-later
-- 98: the patrons' Telegram chats, and the bot's last message read
-- (docs/specs/circulation/message-preferences.md, items 25 to 27). A link keeps the number
-- it was made for: a notice to another number does not use it.
CREATE TABLE telegram_links (
    patron_id INTEGER PRIMARY KEY REFERENCES patrons (id),
    number    TEXT NOT NULL,
    chat_id   INTEGER NOT NULL,
    linked_at TEXT NOT NULL
);
CREATE INDEX telegram_links_by_chat ON telegram_links (chat_id);
CREATE TABLE telegram_offset (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    next_update INTEGER NOT NULL
);
