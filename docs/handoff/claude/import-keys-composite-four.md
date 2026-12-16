# Handoff: composite keys of up to four columns (step 4j)

**Goal:** the one-pass key engine (`keys::pass`, version 3) also compares
composite keys of two to four columns, per ADR 0014 decision 6 and the
spec section "Key discovery in one pass (version 3)". Done when the spec,
engine, web display and tests merge, with two-column tuples identical to
version 2's first step.

Built on `claude/import-keys-resplit` (PR #1037), which builds on #1036.

**Done:**
- Spec bullets for tuples and the `tuples` budget (14cd9c05).
- Engine, web display and tests (next commit): `Column.third/fourth`,
  `Column::components()`, `Budget::Tuples`, `pass::Limits`,
  `keys/tuples.rs`, `tests/import_keys_tuples.rs`, property test against
  version 2 for two-column tuples.

**Next:**
1. Watch CI; when green, delete this file in the last commit.
2. Then the frequency weighting PR and the key_scale rerun (see the task's
   working notes).

**Decisions:**
- Value numbers are exact (map on value bytes), never a hash.
- The numeric flag is the top bit of the value number.
- A peer whose tuples do not fit is dropped whole for tuples only.

**Dead ends:**
- A prefix-only growth check passed the tests; the test now has a parent
  whose last two columns are unique so only the every-projection check
  blocks the three-column tuple.

**How to check:**
```sh
cargo test --locked -p elzevir-app --test import_keys_pass --test import_keys --test import_keys_tuples
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
