# Handoff: lane D of evolution wave 2 (the patron record)

## Goal

Lane 17 prompt (project files `elzevir-raias/raia-17-card-do-leitor.md`): W2-03, W2-04,
W2-05, W2-16, W2-17, W2-32, W2-34, then W2-29 after W2-28. One PR at a time, opened ready
only when complete. Current: **W2-03 PR 1**, the situation reading and its property test.

## Done

- Domain `situation.rs` (+ `situation_tests.rs`, proptest), `checkout::patron_limit`,
  `renewal::patron_blocks`, `hold::check_patron` public.
- App port `LoanDesk::situation`; store `situation.rs`; store tests
  `tests/checkout_policy_choices/situation.rs`.
- Spec `docs/specs/circulation/patrons.md`, items 37 to 44.

## Next

1. Run every check, delete this file, open the PR ready.
2. W2-03 PR 2 (three zones in `staff_patron.html`) after lane 13's W2-02 PR 2 merges.

## Decisions

- The situation has no logic of its own: it calls `check_checkout` with a neutral Item,
  `patron_blocks` with any overdue loan as "other", and `check_patron` with staff settings.
- Loan limit listed: only `patron_maxissueqty` at the desk's branch (policy-specific
  limits depend on the Item).

## Dead ends

None.

## How to check

`cargo test -p elzevir-domain situation`;
`cargo nextest run -p elzevir-store --test checkout situation`.
