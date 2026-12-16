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

12a0f6b6 opened draft #1014. Added the procedure and access specification
and installed-server tests. Chromium against #1012 sent the fallback
topic when pressing Alt+I in the request field. Next implement fixed
topics, bilingual text and current scope verification.

3c799e02 recorded the failing test (HTTP 404). Added typed procedures,
shared account checks for help and guided Studio, the existing assignment
check, fixed destinations, translations and topic selection by focus.
Next confirm both browser locales and workspace verification, then remove
the temporary handoff and request review.

ebfcab62 passed contextual server and grant tests, both Chromium locales,
Clippy, formatting, dependency and documentation checks. Checked #1015
(import-only Fluent keys). Merged #1016 (f0b0fa74, only the public site
asset versions). Revalidate workspace on the merged base before review.
