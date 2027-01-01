# Handoff: code quality audit, batch 3

**Goal.** Four fixes of the code quality audit, one commit each: an Item withdrawn or made not for loan gives its hold back (B7); a late confirmation does not set aside an Item that can no longer serve (B13); the same book read twice at the desk's Renewal renews once (B1); the same hold sent twice is one hold (B22). Done when the checks pass and Paulo approved the batch. **No pull request opens before Paulo's approval**, which also covers the two new differences from Koha (B7 and B1).

**Done.** B7, B13, B1 and B22, each in its commit, with their specifications and deviations. B1: the command says `at_desk`, the writer looks at the last renewal of the loan (`renewals::not_again`).

**Next.** Merge main, the whole suite, the explanation for Paulo.

**Decisions.**

- B7: an Item that becomes damaged keeps its hold; the batch takes no negative status, and the rules of the desk are not touched. An open transfer goes on, as in Koha: the Item arrives and goes home.
- B1: only the desk. Self-service terminals and the automatic renewal stay as they are. After five minutes the book renews again.
- B22: two holds asked on purpose stay allowed where the rules allow them. Only the same form sent again is ignored.

**Dead ends.** None.

**How to check.** `cargo nextest run -p elzevir-store --test hold_rules`, then the list in `CLAUDE.md`.
