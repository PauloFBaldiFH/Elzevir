-- SPDX-License-Identifier: GPL-3.0-or-later
-- The new suggestions the library is still to be told of by e-mail (evolution roadmap item
-- W4-18; docs/specs/acquisitions/suggestions.md, item 24b). A row goes when the message does.
CREATE TABLE IF NOT EXISTS suggestion_mails (
    suggestion_id INTEGER PRIMARY KEY REFERENCES suggestions (id) ON DELETE CASCADE
) STRICT;
