# Handoff: claude/import-detector-false-positives

## Goal

Roadmap step 4i, last PR: measure the false-positive rate of the identifier
detectors on synthetic numeric columns and record it in the evidence
README. Done when the seeded test runs in CI, the README and its table hold
its counts, and all checks pass.

## Decisions

- Branch from `claude/import-detector-issn-doi` (PR #1029). Base of the PR
  is `main`; merge #1027, #1028 and #1029 first.
- Seeded `SplitMix64` in the test, no new dependency; 1,000 columns per
  kind and size; the test asserts at most 2 likely per 1,000 without a
  misleading heading and 10 with one.

## Done

- Test, table and README section on this branch (see `git log`).

## Next

1. Draft PR and CI, then delete this file before it leaves draft.
2. Step 4j (key and relation discovery at scale).

## Dead ends

- None.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_detector_rates -- --nocapture
cargo xtask ci
```
