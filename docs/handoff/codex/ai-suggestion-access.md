# IA13d suggestion access

## Goal
Discard a photo review when the suggestion endpoint denies access. Keep manual choices on temporary failure and restore keyboard navigation.

## Done
32f0abc15 specified the behavior and reproduced the original failure. The updated JS passed Chromium in English and pt-BR using a local asset override.
2e26296c5 opened draft #1244. Checked #1231 (6cfbaefe8, Main green) and branched from b5230c971. No overlap with open PRs.

## Next
Verify the embedded asset in both locales and run workspace gates.

## Decisions
Stay in the optional review station and reuse the existing stale message and cleanup. No server, editor or provider contract change.

## Dead ends
Chromium reproduced "Reading still visible after 403" against the original asset. Busy and unavailable preserved the typed replacement.

## How to check
Run the optional e2e/ai-capture.mjs against a disposable vision-enabled server, cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo nextest run --workspace --all-targets --locked, cargo deny check and cargo xtask ci.
