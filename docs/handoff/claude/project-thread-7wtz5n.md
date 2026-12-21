# Handoff: W1-8b, W1-8c, W1-8d (policy choices: debt, blocks, closed days)

**Goal:** evolution roadmap items W1-8b (debt ceilings), W1-8c (block matrix with the
exception permission) and W1-8d (closed days), one small pull request at a time against
`main`, each opened ready once complete.

**Done:** W1-8b PR 1 in progress on this branch: registry type `money_limit`, choices
`circulation.debt.hold_debt_limit` (maxoutstanding) and `circulation.debt.overdue_fine_cap`
(MaxFine), migration 224 (four ceiling columns), mandatory reason for money and
patron-block choices, screen with preview, switch from Koha reading amounts.

**Next:** W1-8b PR 2 (noissuescharge, FineNoRenewals) on top of lane D's W1-14 PR 2;
W1-8b PR 3 oracle scenario of the four ceilings; then W1-8c and W1-8d.

**Decisions:** column `0` = explicit "No limit", empty = Koha default; a limit of zero is
refused because Koha reads zero as no limit. Lane D owns the `Resolved` source on
`DebtSettings.limit` and `RenewalSettings.fine_limit`.

**Dead ends:** none yet.

**How to check:** `cargo nextest run -p elzevir-store --test checkout policy_choices`,
`cargo nextest run -p elzevir --test policy_choices_page`, then the checks of CLAUDE.md.
