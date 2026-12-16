# Handoff: key discovery in one pass, first code PR (step 4j)

## Goal

First code PR under ADR 0014: a scratch port in `elzevir-app`, a memory
implementation, and a one-pass grouping engine for single-column keys that
gives the same inventory as `keys::analyze` (version 1) for every input that
`analyze` accepts. A property test compares both. Not wired into the binary
or Staff yet. Done when the property test and all checks pass.

## Done

- Branch created from `origin/main`.

## Next

1. `crates/elzevir-app/src/import/scratch.rs`: `Scratch` trait (append,
   take) and `MemoryScratch`.
2. `crates/elzevir-app/src/import/evidence/keys/pass.rs`: read each member
   once, route nonblank cells by SHA-256 into 256 buckets, group one bucket
   at a time, accumulate pairs, reuse `assess`.
3. Property test in `crates/elzevir-app/tests/import_keys_pass.rs`.
4. Later PRs: binary scratch in staging, incomplete results and version 3,
   composite keys, frequency weighting, rerun `key_scale`.

## Decisions

- Buckets hold the value bytes, so grouping is exact; the hash only routes.
- Budgets in this PR still refuse (`Error::Budget`); incomplete results
  come in a later PR, with version 3.

## Dead ends

- None yet.

## How to check

```sh
cargo test -p elzevir-app --test import_keys_pass --test import_keys
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
```
