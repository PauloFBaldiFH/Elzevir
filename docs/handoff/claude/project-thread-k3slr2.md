# Handoff: W2-20 PR 3c (shorter loan applied at checkout)

**Goal:** the checkout applies `decreaseLoanHighHolds` (docs/specs/circulation/high-holds.md, part c, items 12 to 17): desk confirmation `Confirm::HighHolds`, "Keep the loan period" (`CheckoutRequest::keep_loan_period`), SIP2 resubmits confirmed with Koha's message, on-site never lengthened (DEV-0008), registry and `decreaseloanholds` flipped to decides, N3 against the oracle.

**Done (this branch, from main 6d5e23c0):** domain `Confirm::HighHolds`, `Alert::LoanShortened/LoanNotShortened`, `hold::holdable_ignoring_counts`; store `holds::high_holds_record`, `loans::shortened_loan` wired into `checkout`; web confirm line, alert lines, checkbox; SIP2 arm; Fluent en/pt-BR; registry effects decides; rule_effect flipped (41/4/12); oracle recording `tools/koha-parity/high_holds_checkout.pl` -> `crates/elzevir-store/tests/hold_rules/koha-high-holds-checkout.tsv`; tests store `hold_rules/high_holds.rs`, sip2 unit, web `loan_refusal_lines.rs`; specs high-holds.md, rules.md; DEV-0008.

**Next:** fmt, clippy, `cargo xtask ci`, full nextest (rm -rf target between clippy and nextest); merge origin/main; delete this file; open PR ready.

**Decisions:** keep box only at the confirmation (Koha's sticky form box not reproduced, stated in spec item 13); `PendingRule::HoldRules` kept for stored switch reports.

**How to check:** `cargo nextest run -p elzevir-store --test hold_rules`, `cargo nextest run -p elzevir --test loan_refusal_lines`, `cargo nextest run -p elzevir-sip2 terminal`.
