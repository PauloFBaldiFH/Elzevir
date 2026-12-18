# Handoff: EAN as a recipe destination (roadmap step 4o)

## Goal

Make `Instance.catalog.ean` an import recipe destination, stored as the
source gives it (Paulo, 2026-12-18: "OCLC e EAN como vier"). Done means:
definition `identifiers-7` in the spec, `Scheme::Ean` accepted by the field
review and the recipe writer, an EAN-13 hypothesis, and tests from evidence
to a written record found by search. OCLC follows in its own PR.

Stacked on `claude/import-lccn-target` (PR 1213).

## Done

- Branch created from `claude/import-lccn-target`.

## Next

1. Spec: `structural-inventory.md` definition `identifiers-7`;
   `import-recipe.md` destination list.
2. Code: `evidence/ean.rs`, `Scheme::Ean`, counters, hypothesis,
   `DEFINITION = "identifiers-7"`, description targets.
3. Tests: evidence, field review, CLI write and search.
4. Checks, draft PR, delete this file in the last commit.

## Decisions

- Only EAN-13 is read. A 978 or 979 value is an ISBN or an ISMN, never an
  EAN, so the EAN reader skips it.
- `ean13_check_digit`: m 99/100, u 1/20 (+431). u is higher than for
  ISBN-13 because nothing but the check digit constrains an EAN, and
  numeric local codes of 13 digits pass one time in ten.
- The heading names EAN when the label is `ean` or `ean13`.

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
