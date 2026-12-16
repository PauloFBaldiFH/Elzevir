# Handoff: composite keys of up to four columns (step 4j)

**Goal:** the one-pass key engine (`keys::pass`, version 3) also compares
composite keys of two to four columns, per ADR 0014 decision 6 and the
spec section "Key discovery in one pass (version 3)". Done when the spec,
engine, web display and tests merge, with two-column tuples identical to
version 2's first step.

Built on `claude/import-keys-resplit` (PR #1037), which builds on #1036.

**Done:**
- Spec bullets for tuples and the `tuples` budget.

**Next:**
1. `Column` gains `third` and `fourth`; a public `components()` iterator;
   web `positions()` joins all components.
2. `Budget::Tuples`; buckets read (not taken) during counting and removed
   after tuples.
3. `keys/tuples.rs`: id pass over buckets (class split on overflow), id
   vectors with a numeric flag bit, level 2 like v2, levels 3 and 4 by
   covered projections, budgets (memory, visits, pairs).
4. Tests: v2 equivalence on generated sets for two-column tuples; unary
   equivalence with v1; three- and four-column cases; each budget.

**Decisions:**
- Value numbers are exact (map on value bytes), never a hash.
- The numeric flag is the top bit of the value number.
- A peer whose tuples do not fit is dropped whole for tuples only.

**Dead ends:** none yet.

**How to check:**
```sh
cargo test --locked -p elzevir-app --test import_keys_pass --test import_keys
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
