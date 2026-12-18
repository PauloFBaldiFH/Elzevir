# Handoff: ISMN as a recipe destination (roadmap step 4o, part 2)

## Goal

Make `Instance.catalog.ismn` a description destination that a recipe can
map a column to, and let inference propose it. Paulo's rule (2026-12-18,
main chat, answer "Como vier"): an ISMN is stored as the source gives it,
without checking or refusing it. Done when the spec, the evidence
definition `identifiers-5`, the recipe write and a CLI test that writes and
then finds an ISMN by search are in a draft pull request stacked on #1208.

## Done

- Branch `claude/import-ismn-target` from `claude/import-ismn-detector`
  (PR #1208).

## Next

1. Spec: `structural-inventory.md` (definition `identifiers-5`) and
   `import-recipe.md` (ISMN stored as given).
2. `Scheme::Ismn` with no value check; `description_targets` and
   `from_identifier`; header target from `ismn::names`.
3. Evidence: `valid_ismns` counter, candidate and assessment.
4. Tests: evidence, field review, CLI write and search.
5. Checks, draft PR, remove this file.

## Decisions

- `Scheme::recognize` never returns ISMN, so ISBN columns keep their
  behavior; the domain ISBN rule (B-02, domain side) is unchanged.
- The heading is read by `ismn::names`, not the header thesaurus, so the
  thesaurus version stays 1.
- Values follow the column's `trim` and `null` settings like every other
  description field; nothing else is normalized.

## Dead ends

None yet.

## How to check

`cargo test -p elzevir-app --test import_evidence`,
`cargo test -p elzevir --test import_recipe_cli`, then every check in
CLAUDE.md "Before opening a PR".
