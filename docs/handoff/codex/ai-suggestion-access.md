# IA13d suggestion access

## Goal
Discard a photo review when the suggestion endpoint denies access. Keep manual choices on temporary failure and restore keyboard navigation.

## Done
Checked #1231 (6cfbaefe8, Main green) and branched from b5230c971. No overlap with open PRs.

## Next
Specify the distinction, reproduce in Chromium, fix the station and verify both locales and workspace gates.

## Decisions
Stay in the optional review station and reuse the existing stale message and cleanup. No server, editor or provider contract change.

## Dead ends
None yet.

## How to check
Run the optional e2e/ai-capture.mjs against a disposable vision-enabled server, cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo nextest run --workspace --all-targets --locked, cargo deny check and cargo xtask ci.
