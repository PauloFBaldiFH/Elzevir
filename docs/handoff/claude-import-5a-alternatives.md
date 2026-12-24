# Handoff: import step 5a, choosing among alternatives

## Goal
ADR 0036, delivery 5a, first slice: the catalog recipe proposal lists the
`ambiguous` alternatives of each child key that has no candidate, and the
operator can choose one, which writes a foreign key marked
`"chosen": "person"`. Library and spec only; the CLI and Staff surface of
the catalog proposal comes in the next slice (today only the patron
proposal has one).

## Done
- Branch from `origin/main`.

## Next
1. Spec: `docs/specs/catalog/import-recipe.md`, "Proposing and editing" and a
   new "Choosing among alternatives" section.
2. Failing tests in `crates/elzevir-app/tests/import_recipe_propose.rs`.
3. `Proposal.alternatives`, `Proposal::choose`, `ForeignKey.chosen`.
4. Checks, draft PR. Delete this file in the last commit.

## Decisions
- Alternatives only for child keys with no `candidate` or
  `candidate_with_orphans` pair; options ordered by weight, highest first.
- `chosen` is optional and omitted at its default, like `orphans`, so
  existing recipes keep their bytes and digests.

## Dead ends
- None.

## How to check
`cargo nextest run -p elzevir-app --test import_recipe_propose`
