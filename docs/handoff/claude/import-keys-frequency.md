# Handoff: overlap weighted by value frequency (step 4j)

**Goal:** replace the `numeric_only` veto in version 3 key assessments with
a frequency weight (definition `keys-1`), per ADR 0014 decision 6 and the
spec bullet in "Key discovery in one pass (version 3)". Done when spec,
engine, web, tests and the list of changed expectations merge.

Built on `claude/import-keys-composite-four` (PR #1038).

**Done:**
- Spec bullet (e5f30769).
- Engine, web test fixture, tests (`import_keys_weights.rs`, unit tests for
  `centibits`) in the next commit.

**Next:**
1. Open the draft PR with the list of changed expectations; wait for CI.
2. Remove this file in the last commit before Paulo marks it ready.

**Decisions:** integer log2 so results are the same everywhere; the
child and parent columns are left out of `o` and `O` so a many-to-one
reference does not dilute its own evidence.

The threshold is 600 centibits (about one chance in 64), not 1,000: the
existing fixture with codes X7, X9, X2 reaches 696 and is a real reference.
Candidates are for review, so a lower bar is acceptable.

**Dead ends:** a threshold of 1,000 turned that fixture's candidate into
ambiguous.

**How to check:**
```sh
cargo test --locked -p elzevir-app --test import_keys_pass --test import_keys --test import_keys_tuples --test import_keys_weights
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
