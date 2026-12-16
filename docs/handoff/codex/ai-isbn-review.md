# IA8a ISBN review

## Goal
Explain a check digit mismatch in the existing staff alert, while preserving the
typed value and keeping the operator in charge of correction.

## Done
Verified IA5b integration and reviewed the field and all consumers at 9a5c61ec.
Only #1015 overlaps (different import keys in the language packs).
Started with a8ba1f07. Added the field contract and acceptance tests. Chromium
failed on the unchanged server because the alert lacked the candidate.
Acceptance contract cb21085c. The HTTP test also reproduced the generic alert.
Added the domain calculation, guarded review, localized alert and per-row requests.
Implementation 8f64af3a. Clippy flagged a test clone. Use Arc::clone and rerun.
Python tooling (62), formatting, syntax, vocabulary extraction and deny passed.

## Next
Finish workspace and browser checks, recheck main and remove this file.

## Decisions
Use the catalog checksum rules. No provider, write, new wire field or change
to source capture, import or matching. Reject stale feedback per identifier row.

## Dead ends
None.

## How to check
Run cargo nextest run --workspace --all-targets --locked, cargo fmt --all --check,
cargo clippy --workspace --all-targets --locked -- -D warnings, cargo xtask ci,
cargo deny check and verify a changed field during an outstanding response.
