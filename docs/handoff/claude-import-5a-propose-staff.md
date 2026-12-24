# Handoff: import step 5a, catalog proposal in Staff

## Goal
ADR 0036, 5a, third slice: a Staff screen that proposes the catalog recipe for a source set, lists the alternatives with radio choices, re-proposes with the choices, and hands the draft to the recipe review. Stacked on PR 1867.

## Done
- Branch from `claude/import-5a-propose-cli`.

## Next
1. `impl FromStr for Choice` in the app; CLI uses it.
2. Handler `recipes::propose`, `ProposalView`, template, Fluent en and pt-BR, screen registry, spec point.
3. Test in `crates/elzevir/tests/staff_import/recipe_propose.rs`.
4. Checks, draft PR; delete this file last.

## Decisions
- Proposal numbering in the form, with the staged position and file name beside each member.
- Radio group per offered child key, named `choose-{member}-{columns joined by +}`, value `{parent}:{key}` or empty.

## Dead ends
- None.

## How to check
`cargo test -p elzevir --test staff_import recipe_propose`
