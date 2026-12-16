# Handoff: key discovery in one pass, first code PR (step 4j)

## Goal

First code PR under ADR 0014: a scratch port in `elzevir-app`, a memory
implementation, and a one-pass grouping engine for single-column keys that
gives the same inventory as `keys::analyze` (version 1) for every input that
`analyze` accepts. A property test compares both. Not wired into the binary
or Staff yet. Done when the property test and all checks pass.

## Done

- Branch created from `origin/main`.
- c45bc094: `import::scratch` (`Scratch`, `MemoryScratch`), `keys::pass::analyze`,
  `Error::Scratch`, property test `tests/import_keys_pass.rs` (512 cases
  identical to `keys::analyze`; mutations of the orphan and match rules fail it).

## Next

1. Wait for CI, then delete this file as the last commit.
2. Later PRs: binary scratch in staging, incomplete results and version 3,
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
