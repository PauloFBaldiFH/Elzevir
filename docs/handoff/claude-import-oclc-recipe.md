# Handoff: OCLC number as a recipe destination

## Goal

Make `Instance.catalog.oclc` an import recipe destination that writes the
cell as the source gives it under `IdentifierKind::OclcNumber` (Paulo,
2026-12-18: "OCLC e EAN como vier", then "Tipo próprio OCLC"). Done means a
draft PR stacked on #1222 with detector definition `identifiers-8`, specs and
tests.

## Done

- Branch created from `claude/import-oclc-target` (PR 1222).
- Steps 1 to 4 implemented in the WIP commit after 6fbe0281b; app lib,
  `import_evidence`, `import_fields` and `import_detector_rates` pass.

## Next

1. `Scheme::Oclc` (target, kind, admits any value, never recognized).
2. `evidence/oclc.rs`: reader and label names; `identifiers-8` feature.
3. Hypothesis, proposal and assessment; sheet description targets.
4. Specs `structural-inventory.md` and `import-recipe.md`; tests mirroring
   EAN (`import_evidence.rs`, `import_fields.rs`, `import_recipe_cli.rs`).
5. Checks, PR, delete this file in the last commit.

## Decisions

- A cell reads as an OCLC number when it is one to twelve digits, optionally
  after `(OCoLC)` and then `ocm`, `ocn` or `on`.
- Bare digits carry no weight (inventory numbers look the same). Only the
  literal `(OCoLC)` prefix weighs, and it is the one value evidence that may
  propose the destination without a heading, since no other scheme writes it.
- The heading names: `oclc`, `oclcnumber`, `oclcno`, `ocolc`, `numerooclc`.

## Dead ends

None yet.

## How to check

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo xtask ci`, `cargo test -p elzevir-app` (with `import_detector_rates`),
and `cargo test -p elzevir --test import_recipe_cli`.
