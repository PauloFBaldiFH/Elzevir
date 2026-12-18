# IA13e photo review discard

## Goal
Protect edited comparison choices before discarding a transcription. Keep the operator in control during a slow or unsuccessful discard.

## Done
38bd9d862 specified and reproduced the missing confirmation. The changed asset passed Chromium in English and pt-BR with intercepted discard replies.
0b06d51f7 opened draft #1247. Verified #1244 (209362f9b) passed all seven Main jobs. Checked main at 92472a475. Panel work in #241 uses separate paths.

## Next
Test the embedded asset and run the workspace gates.

## Decisions
Use the existing localized confirmation. Keep the family draft independent. No change to the server, editor or provider contracts.

## Dead ends
The original asset failed the Chromium assertion for a missing confirmation before discarding a manual replacement.

## How to check
Run npm run ai-capture in e2e against a disposable vision-enabled institution. Check cancellation and retry before success, Escape, English and pt-BR. Run cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo nextest run --workspace --all-targets --locked, cargo deny check and cargo xtask ci.
