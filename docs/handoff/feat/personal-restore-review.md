# Personal library restore

## Goal

Allow an initialized personal library to be restored safely in the panel while stopped. Require explicit selection and confirmation. Keep the operator in control of restarting and checking search.

## Done

- 42e50676 binds the review to the offline installation and launches the existing transaction in a detached host job.
- 147c6dec adds mouse coverage and help. 6a6947dc incorporates the main branch through #1146.

- ccab84ae opened draft PR #1150. Both snapshots now reflect only the new hint. The test selects the button after the help text. All seven targeted UI tests passed.

## Next

Run the PTY exercise and complete the checks on the merged branch. Remove this handoff before marking the PR ready.

## Decisions

The service stays stopped after replacement. A running server can only validate. A receipt confirms replacement and prompts the operator to review settings, start and check search.

## Dead ends

The old PTY selector matched the help text after selecting Restore. A previous workspace test run was interrupted during environment rotation. Use a clean run on this revision.

## How to check

Run cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo deny check, cargo xtask ci and cargo nextest run --workspace --all-targets --locked --no-fail-fast. Build with cargo build --locked -p elzevir. Use python3 tools/panel/capture_restore.py --output /tmp/personal-review-images with pyte and Pillow, and python3 e2e/webdav-upload-restart.py target/debug/elzevir. Check the stopped receipt and the restored institution name.
