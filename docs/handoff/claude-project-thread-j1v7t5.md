# Handoff: code audit, batch 2 (B4, B8, C1)

- **Goal:** a second click on Save writes once (B4), and two people on the same record: the second save says that it changed instead of taking the first one's change away (B8, C1). One commit per fix, checks green, then Paulo reads what changes and answers before the pull request opens.
- **Done:** B4, server and browser. B8: a mark of what was read in the 13 screens of the audit, and in two more that the new measure found (transfer limits, schedule of a report). C1: `e2e/lost-updates.mjs`, asked by question 8 of the conformance walk. Specifications.
- **Next:** all the checks (clippy, whole suite, the walk, `double-send.mjs`), then delete this file.
- **Decisions:**
  - The browser refuses a sending only while an identical one of the same form is on its way, so a different barcode read quickly is never lost.
  - The new mark of a staff profile goes in a field of its own in the command, since the sign-in work adds another field to it.
  - A refused form keeps its first mark: sending it again is refused again, until the person opens the record anew.
  - The days of each category on "Notices" have one mark for each category, and a category left as it was is not written, so two people on different categories do not collide.
- **Dead ends:** comparing field by field which form is the same on the page opened again: the forms of the notice texts are all alike, so what the hidden fields name decides.
- **How to check:** `cargo test -p elzevir-store --test budget_copy --test gifts --test checkout_restrictions --test form_marks --test transfers`, `cargo test -p elzevir-store --lib reports::library`, `node e2e/screen-conformance.mjs <elzevir>`, `node e2e/double-send.mjs <elzevir> chromium firefox`.
