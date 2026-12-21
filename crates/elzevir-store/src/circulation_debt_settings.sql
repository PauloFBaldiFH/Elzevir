-- SPDX-License-Identifier: GPL-3.0-or-later
-- 224: the group "Debt and fines" of the circulation choices (evolution roadmap item
-- W1-8b; docs/specs/operations/policy-choices.md, item 23). One column per ceiling, in
-- cents: empty means `elzevir.toml` or Koha's default still gives the value, `-1` is the
-- library's explicit "No limit", and any other value the amount, zero included (a limit
-- of zero stops at any debt, as Koha's `0.00` does).
ALTER TABLE circulation_settings ADD COLUMN checkout_debt_limit INTEGER
    CHECK (checkout_debt_limit IS NULL OR checkout_debt_limit >= -1);
ALTER TABLE circulation_settings ADD COLUMN renewal_debt_limit INTEGER
    CHECK (renewal_debt_limit IS NULL OR renewal_debt_limit >= -1);
ALTER TABLE circulation_settings ADD COLUMN hold_debt_limit INTEGER
    CHECK (hold_debt_limit IS NULL OR hold_debt_limit >= -1);
ALTER TABLE circulation_settings ADD COLUMN overdue_fine_cap INTEGER
    CHECK (overdue_fine_cap IS NULL OR overdue_fine_cap >= -1);
