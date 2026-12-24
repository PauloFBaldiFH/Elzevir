# Handoff: ADR 0037 rules

## Goal
ADR 0037 (accepted by Paulo, 2026-12-24): rule 1, the coverage tie-break `keys-2` in key discovery version 3; rule 2, `sole` alternatives listed first in the catalog proposal.

## Done
- `keys/mod.rs`: `WEIGHTS = "keys-2"`, `TIE_BREAK_PERCENT`, `Share`, `Pair::share`, `Pair::tie_break`, `assess_by_coverage` (used by `pass.rs` only).
- `propose.rs`: `Alternatives::sole`, sole keys first.
- Specs: structural-inventory "Competing small codes by coverage", import-recipe point 1.
- Tests: `import_keys_coverage.rs`, `import_recipe_propose.rs` (sole), `import_keys_pass.rs` normalization.

## Next
1. New PR rule (Paulo, 2026-12-24): open ready for review, one at a time, from a fresh `main`. Wait until 1867, 1869, 1870 and the Staff screen PR are in `main`; merge `origin/main`, rerun checks, delete this file, open ready.
2. ADR 0037's status line is on PR 1870's branch; this branch links to the ADR, so `check-links` needs 1870 in `main`.

## Decisions
- The tie-break runs only in version 3 (`keys::pass`); the pairwise engine and composite children keep their rules.
- A recipe's `engine.keys` stays 3: a recipe records reviewed foreign keys checked against the data; the tie-break only adds proposals.

## How to check
`CARGO_TARGET_DIR=/home/user/elzevir/target cargo test -p elzevir-app --test import_keys_coverage --test import_keys_pass --test import_recipe_propose`
