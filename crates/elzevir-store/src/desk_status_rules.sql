-- SPDX-License-Identifier: GPL-3.0-or-later
-- The "not for loan" status an Item gets when it is checked in or lent (evolution roadmap
-- item W2-28; docs/specs/circulation/lost-items.md, item 2a). No policy means every policy
-- without a rule of its own at that moment; no new status only tells the staff.
CREATE TABLE IF NOT EXISTS desk_status_rules (
    at_check_in INTEGER NOT NULL CHECK (at_check_in IN (0, 1)),
    policy_id   INTEGER REFERENCES circulation_policies (id) ON DELETE CASCADE,
    from_status INTEGER NOT NULL CHECK (from_status BETWEEN -99 AND 99),
    to_status   INTEGER CHECK (to_status BETWEEN -99 AND 99 AND to_status <> from_status),
    CHECK (at_check_in = 1 OR to_status IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS desk_status_rules_by_key
    ON desk_status_rules (at_check_in, coalesce(policy_id, 0), from_status);
