# IA13c · Protect the native AI proposal boundary

## Goal
Keep provider text out of diagnostic formatting and refuse misleading
formatting or oversized ISBNs before staff review.

## Done
Rechecked #1218 (2f7d932fc) with seven successful Main jobs. Main
cada29fb8 was running. No overlaps with active acquisitions, Studio,
identifier import or panel work. Reviewed both provider callers and
the existing capture ISBN consumers, proposal tests and fuzz target.

## Next
Specify and reproduce unsafe output, then check both protocol paths
and verify ordinary multilingual headings and catalog conversion.

## Decisions
Reuse the existing domain ISBN rule. Keep public signatures, error
categories, audit accounting, manual cataloging and imports unchanged.

## Dead ends
None.

## How to check
cargo test -p elzevir-ai --locked
cargo nextest run --workspace --all-targets --locked --no-fail-fast

## Evidence after 4af5a3022
Three new tests failed before implementation. Debug exposed fictional
headings, the validator accepted explicit reordering controls and a
257-byte padded ISBN reached canonicalization. The multilingual control
case passed. Next reuse capture_isbn and check both simulated protocols.

## Implementation after fef5f48be
All 45 elzevir-ai tests and all-targets Clippy passed with the updated
validator and diagnostic formatting. Both protocol simulations preserve
usage on refusal. Next verify the workspace, fuzz harness and operator
guidance before submitting the final branch.

## Documentation after e6af39fef
Updated operator recovery and the consumer review. The existing fuzz
target is running with synthetic inputs. Complete nextest and all gates.
