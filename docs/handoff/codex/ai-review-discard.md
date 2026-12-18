# IA13e photo review discard

## Goal
Protect edited comparison choices before discarding a transcription. Keep the operator in control during a slow or unsuccessful discard.

## Done
Verified #1244 (209362f9b) passed all seven Main jobs. Checked main at 92472a475. Panel work in #241 uses separate paths.

## Next
Specify the behavior, reproduce the lost edits in Chromium, update the photo station, test the embedded asset and run the workspace gates.

## Decisions
Use the existing localized confirmation. Keep the family draft independent. No change to the server, editor or provider contracts.

## Dead ends
None yet.

## How to check
Run npm run ai-capture in e2e against a disposable vision-enabled institution. Check cancellation and retry before success, Escape, English and pt-BR. Run cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo nextest run --workspace --all-targets --locked, cargo deny check and cargo xtask ci.
