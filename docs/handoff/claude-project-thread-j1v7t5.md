# Handoff: code audit, batch 2 (B4, B8, C1)

- **Goal:** a second click on Save writes once (B4), and two people on the same record: the second save says that it changed instead of taking the first one's change away (B8, C1). One commit per fix, checks green, then Paulo reads what changes and answers before the pull request opens.
- **Done:** B4, server and browser.
- **Next:**
  1. B8/C1: `ReadMark` in the 13 screens; question 8 of the conformance report.
  2. All the checks, then delete this file.
- **Decisions:**
  - The browser refuses a sending only while an identical one of the same form is on its way, so a different barcode read quickly is never lost.
  - The new mark of a staff profile goes in a field of its own in the command, since the sign-in work adds another field to it.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-store --test budget_copy --test gifts --test checkout_restrictions`, `node e2e/double-send.mjs <elzevir> chromium firefox`.
