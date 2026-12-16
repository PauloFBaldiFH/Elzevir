# IA5b contextual help in circulation Studio

Goal: use the existing local staff help and Alt+I on the guided request,
editable circulation blocks and their preview. Keep user input private,
links explicit, and recheck grants and assigned branches on each opening.

Done: #1012 passed Main at 53256ba1. Rechecked main at d7cd6d7b
(#1009 import and #1013 public website, Main running). No overlapping
paths with #241. Inspected staff topics, Studio checks and script callers.

Next: specify topics and add red installed-server tests, implement topic
selection and scoped procedures, verify both locales, browser privacy and
workspace gates. Remove handoff before requesting review.

Decisions: reuse the current session, directory, Studio scope and
fixed server links. No report contents or form values in help requests.
Dead ends: none.

Check: cargo fmt --all --check, cargo clippy --workspace --all-targets
--locked -- -D warnings, cargo xtask ci, cargo deny check, cargo nextest run
--workspace --all-targets --locked --no-fail-fast and Chromium keyboard flow.
