# Handoff: split large key buckets again (step 4j, PR D)

## Goal

ADR 0014, decision 4, bucket memory: a bucket over `BUCKET_BYTES` is read
back in chunks with one entry per value, member and column, and split by
the hash's second byte, up to 256 classes, instead of refusing.

## Done

- Branch `claude/import-keys-resplit`, built on
  `claude/import-keys-incomplete` (PR #1036) → #1035 → #1034.
- Scratch port: `read(bucket, offset, length)` and `remove(bucket)`, in
  `MemoryScratch` and the binary's `KeyScratch`, with unit tests.
- `keys::pass::analyze_with(.., bucket_bytes)`; `Large` groups a large
  bucket class by class.
- Tests: property test with 60-row sets and budgets of 800 to 3,000 bytes
  compares pairs with the pairwise engine; a crafted bucket that needs 16
  classes; a repeated value needing one entry; a value too large refusing.
  Mutations (fewer classes, a skipped group) fail them.
- Spec bullet.

## Next

1. Wait for CI; fix failures.
2. Delete this file in the last commit before the PR is marked ready.
3. Next 4j PRs: composite keys up to 4 columns, then frequency weighting;
   rerun `key_scale` and update `docs/evidence/import-v4/key-scale.md`.

## Decisions

- One entry costs the value's bytes plus 64, an estimate of the map node.
- Small buckets keep the borrowed, take-and-group path, which is faster.
- A class still over budget at 256 classes refuses (bounded splits, as the
  ADR says); this needs values crafted to share two hash bytes.

## Dead ends

- Splitting into new scratch files would double the spill on disk; reading
  the same bucket once per class needs no extra disk.

## How to check

```sh
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p elzevir-app --test import_keys_pass --test import_keys
cargo test -p elzevir --bin elzevir import_batches
cargo xtask ci
```
