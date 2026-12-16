# Handoff: key discovery at scale, rerun (step 4j)

**Goal:** rerun `key_scale` with buckets on disk under the 1 GiB budget,
record the results in `docs/evidence/import-v4/key-scale.md`, and link them
from the import-v4 README. Done when the PR merges.

**Done:** example spills to a temporary directory and prints disk peak and
coverage; evidence and README updated (this commit).

**Next:** wait for CI; remove this file in the last commit.

**Decisions:** 999,999 data rows for the largest runs because
`MAX_TABLE_ROWS` counts the header. 100 tables left out: the binary stages
at most 64 members.

**Dead ends:** none.

**How to check:**
```sh
cargo run --release -p elzevir-app --example key_scale -- keys 100000 5 64
```
