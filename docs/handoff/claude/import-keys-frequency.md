# Handoff: overlap weighted by value frequency (step 4j)

**Goal:** replace the `numeric_only` veto in version 3 key assessments with
a frequency weight (definition `keys-1`), per ADR 0014 decision 6 and the
spec bullet in "Key discovery in one pass (version 3)". Done when spec,
engine, web, tests and the list of changed expectations merge.

Built on `claude/import-keys-composite-four` (PR #1038).

**Done:**
- Spec bullet (this commit).

**Next:**
1. `Pair.weight: Option<u64>` (centibits), `Coverage.weights`, integer
   `centibits(num, den)`.
2. pass.rs: per value, total occurrences over kept columns; per pair add
   min(2000, centibits(O + 2, o + 1)) for each distinct child value held by
   the parent column.
3. tuples.rs: tuple weight = sum of component link weights.
4. `Pair::assess`: weight below 1000 → ambiguous when weight is Some;
   numeric_only only when None (versions 1 and 2).
5. Tests and the list of changed expectations in the PR body.

**Decisions:** integer log2 so results are the same everywhere; the
child and parent columns are left out of `o` and `O` so a many-to-one
reference does not dilute its own evidence.

**Dead ends:** none yet.

**How to check:**
```sh
cargo test --locked -p elzevir-app --test import_keys_pass --test import_keys --test import_keys_tuples
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
