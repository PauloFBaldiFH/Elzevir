# Handoff: the audit log keeps no reading history without consent

- **Goal:** Paulo, 2026-12-21: fix two privacy points before the Microsoft Store release. This branch does the second, loans in the staff's log. The first (Google and Amazon covers off by default) follows in its own pull request, after the carousel's.
- **Done:** specs (lgpd.md items 35 to 39), `patron_loan_log.rs`, the daily run without a setting, the switch logging counts, tests, both policies.
- **Next:** full checks, delete this file, open the pull request.
- **Decisions:** ended lines go on the first run of the next day (the desk can still undo a mistake on the same day), at once when the patron forgets. Payments stay.
- **How to check:** `cargo nextest run -p elzevir-store --test patron_loan_log` and `cargo nextest run -p elzevir --test patrons`.
