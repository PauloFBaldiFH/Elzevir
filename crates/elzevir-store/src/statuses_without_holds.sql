-- SPDX-License-Identifier: GPL-3.0-or-later
-- The "not for loan" statuses below zero, such as being processed, whose Items fill no hold
-- (evolution roadmap item W2-28; docs/specs/circulation/holds.md, item 13). A status above
-- zero never fills one, and the others below zero do.
CREATE TABLE IF NOT EXISTS statuses_without_holds (
    status INTEGER PRIMARY KEY CHECK (status BETWEEN -99 AND -1)
) STRICT;
