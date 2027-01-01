# Handoff: code quality audit, batch 4

**Goal.** Rare cases of the patron's account and of the desk, one commit each: the return closes the fine of its own loan (B12); a return from before the loss is not late (B23), and the term of a paid loss is the one Koha counts (B24); an anonymized patron receives no loan, hold or manual entry (B21); a lost Item kept on loan is not sent, and a hold whose trip ends with the lost status goes back to the queue (B14); undoing a checkout brings the charges of the loss and the on-site loan back (B15); uniting two requests leaves the Item set aside where it waits (B16); a return judges the overdue restriction as the notices put it (B27). Done when the checks pass and Paulo approved the batch. **No pull request opens before Paulo's approval**, which also covers the new differences from Koha.

**Done.** Nothing yet.

**Next.** B12, B23 and B24, B21, B14, B15, B16, B27, then the whole suite and the explanation for Paulo.

**Decisions.**

- The cases Koha recorded are in `crates/elzevir-store/tests/data/koha-audit-code-cases.tsv` (`line`, `refund`, `restriction`).
- B24: Koha counts the term from the last movement of the charge, a partial refund included, so the code stays and the specification says it.

**Dead ends.** None.

**How to check.** `cargo nextest run -p elzevir-store --test checkout --test hold_rules`, then the list in `CLAUDE.md`.
