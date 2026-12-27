-- SPDX-License-Identifier: GPL-3.0-or-later
-- How many people registered themselves at each branch that the library is still to be told of
-- by e-mail (docs/specs/opac/patron-account.md, item 40e). A row goes when the message does,
-- and nothing here says who they are.
CREATE TABLE IF NOT EXISTS registration_mails (
    branch_id INTEGER PRIMARY KEY REFERENCES branches (id) ON DELETE CASCADE,
    people INTEGER NOT NULL CHECK (people > 0)
) STRICT;
