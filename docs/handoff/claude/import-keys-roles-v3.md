# Handoff: junction evidence in one pass (step 4j)

## Goal

Move the `roles-*` readers (junction tables, phase 4e) from the in-memory
engine (`composite::direct`) to the one-pass engine of ADR 0014, so they
answer at scale. Done when `roles::inspect_with` runs `pass::analyze`,
profiles members by streaming, counts associations through the scratch
port, reports version 2 of the junction rules with version 3 coverage,
the junction plan version moves to 2, and tests prove the same junctions as
version 1 where both engines name the same candidates.

Stacked on `claude/import-keys-paths-v3` (PR #1042), which edits the same
spec section. Merge order: #1042 first.

## Done

- Branch created from `claude/import-keys-paths-v3`.

## Next

1. Spec: `docs/specs/catalog/structural-inventory.md` (phase 4e and the
   version 3 section) and the plan version (phase 4f).
2. Failing tests: `crates/elzevir-app/tests/import_roles_pass.rs`.
3. Code in `keys/roles.rs`; wire `Reader::Roles` in `import/inspection/mod.rs`.
4. Update `tests/import_roles.rs` and `staff_import` expectations.

## Decisions

- Members are profiled one at a time with `evidence::analyze_rows`, reading
  each member once more; the header comes from the same read.
- Pairs are one `pass::analyze` of the junction. An incomplete analysis
  leaves no candidate, so no junction.
- Associations: each row's two complete keys, length-prefixed, go to a
  scratch bucket chosen by SHA-256, then each bucket is grouped exactly.
  Distinct counts and the first repeated row are exact. A complete analysis
  already spilled every cell of the junction, so the associations fit the
  same spill budget; a bucket whose distinct associations pass 64 MiB
  refuses.
- Junction plans move to version 2 (ADR 0014, decision 5: plans reviewed
  under earlier key versions need a fresh review).

## Dead ends

None yet.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_roles_pass --test import_roles --test import_keys
cargo test --locked -p elzevir --test staff_import key
cargo xtask ci
```
