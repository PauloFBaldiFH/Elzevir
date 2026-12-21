# Handoff: evolution wave 2, lane C (W2-09, W2-26, W2-25, W2-31)

## Goal

Lane C of evolution wave 2, one PR at a time on this branch, in the order W2-09 (three PRs),
W2-26 (three PRs), W2-25 (three PRs), W2-31 (one PR). Cards: doc 03, "Evolution wave 2".
Current PR: **W2-09 PR 1**, the declaration of personal data and its coverage test.
Done when: `data/elzevir/personal-data.json` declares every table that keeps patron data,
`cargo xtask codegen` turns it into `elzevir_data::personal_data`, anonymization runs the
generated statements, and a store test fails when a table or column is undeclared or a
declared table is left out of the export or the anonymization.

## Done

- (nothing committed yet)

## Next

1. Declaration, codegen, anonymization reading it, export lists added, coverage test.
2. Spec `docs/specs/circulation/lgpd.md` items 22 onward.
3. Checks, delete this file, open the PR as ready.

## Decisions

- The declaration covers data about patrons; staff accounts are staff data and are out of it.
- Tables that follow a patron through another table (`notice_items`, `account_offsets`)
  are declared with `through`.

## Dead ends

## How to check

`cargo xtask codegen --check`, `cargo nextest run -p elzevir-store --test personal_data`.
