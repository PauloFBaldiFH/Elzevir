-- SPDX-License-Identifier: GPL-3.0-or-later
-- 84: the note of an account line, which a void carries
-- (docs/specs/circulation/account.md, item 28).
ALTER TABLE account_lines ADD COLUMN note TEXT;
