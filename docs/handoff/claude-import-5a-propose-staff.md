# Handoff: import step 5a, catalog proposal in Staff

## Goal
ADR 0036, 5a, third slice: a Staff screen that proposes the catalog recipe for a source set, lists the alternatives with radio choices, re-proposes with the choices, and hands the draft to the recipe review.

## Done
- Branch from `claude/import-5a-propose-cli` (PR 1867).
- `impl FromStr for Choice`; the CLI uses it. Handler `importing/recipe_propose.rs`, `ProposalView`, template block, Fluent en and pt-BR, spec point 6 (Staff), test `staff_import/recipe_propose.rs`. All checks pass locally.

## Next
1. New PR rule (Paulo, 2026-12-24): open PRs ready for review, one at a time, from a fresh `main`, the next only after the previous merged. Wait until 1865 and 1867 are in `main`, merge `origin/main` into this branch, rerun the checks, delete this file, open the PR ready (not draft).

## Decisions
- Proposal numbering in the form, with the staged position and file name beside each member.
- Radio group per offered child key, named `choose-{member}-{columns joined by +}`, value `{parent}:{key}` or empty.
- No registry entry for `/receita/propor`: `check-entries` only takes GET routes; the POST result belongs to the set page.

## Dead ends
- None.

## How to check
`cargo test -p elzevir --test staff_import recipe_propose`; `cargo xtask ci`.
