# IA9c verified batch of identifier corrections

## Goal
Let a cataloguer select a bounded subset of verified transcriptions for a single atomic decision.
## Done
54900831 opened #1113. Checked main through e59458de, IA9b and open branches. Only #1112 touches shared locales, unrelated acquisitions messages.
b6fefc98 specified the selection and regression cases. The HTTP test reproduced 422 instead of 200. Implemented the writer, session and staff interface.
a2e34776 implemented the native batch. All 20 SQLite editing tests passed. The HTTP assertion now checks storage form and the exact selected IDs. #1115 adds unrelated invoice commands and translations.
## Next
Verify the HTTP and SQLite tests, workspace gates, Chromium flows and remote checks.
## Decisions
One correction per edition in a batch of up to five. Keep the singleton protocol. No provider.
## Dead ends
The first HTTP test expected the matching key for an ISBN-10. The catalog correctly stores the compact ISBN-10 and matches via ISBN-13.
## How to check
Run `cargo test -p elzevir-web --test staff_catalog identifiers` and `cargo test -p elzevir-store --test editing`, then workspace gates and browser checks.
