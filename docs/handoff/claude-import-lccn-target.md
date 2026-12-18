# Handoff: LCCN as a recipe destination (roadmap step 4o)

## Goal

Make `Instance.catalog.lccn` an import recipe destination. Paulo decided on
2026-12-18 that an LCCN is stored as the source gives it, without a check
(the same rule as ISMN). Done means: definition `identifiers-6` in the
spec, `Scheme::Lccn` accepted by the field review and the recipe writer,
the LCCN hypothesis weighed from an LCCN heading, and tests from evidence
to a written record found by search.

Stacked on `claude/import-ismn-target` (PR 1211).

## Done

- Branch created from `claude/import-ismn-target`.

## Next

1. Spec: `structural-inventory.md` definition `identifiers-6`;
   `import-recipe.md` destination list and example definition.
2. Code: `evidence/lccn.rs` (shape and heading), `Scheme::Lccn`,
   accumulator counter and hypothesis, `DEFINITION = "identifiers-6"`,
   `description_targets`.
3. Tests: evidence, field review, CLI write and search.
4. Checks, draft PR, delete this file in the last commit.

## Decisions

- LCCN has no check digit, so values never propose it alone: only a label
  that names LCCN does. Without that label no LCCN hypothesis is built,
  so unlabelled columns keep their current output.
- One weighted value feature: the hyphenated two-digit-year form
  (`85-2`, `79-12345`), m 1/2, u 1/10, +232. Four-digit years written
  with a hyphen (`2001-12345`) count as valid but carry no weight, because
  year ranges such as `1998-2005` have that shape.
- A label naming LCCN over values none of which normalizes as an LCCN is
  `incompatible` (a warning, as for the other schemes).

## Dead ends

None yet.

## How to check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask ci
CARGO_INCREMENTAL=0 cargo test -p elzevir-app --test import_evidence --test import_fields
CARGO_INCREMENTAL=0 cargo test -p elzevir --test import_recipe_cli
```
