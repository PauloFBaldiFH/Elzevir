# IA9c verified batch of identifier corrections

## Goal
Let a cataloguer select a bounded subset of verified transcriptions for a single atomic decision.
## Done
54900831 opened #1113. Checked main through e59458de, IA9b and open branches. Only #1112 touches shared locales, unrelated acquisitions messages.
b6fefc98 specified the selection and regression cases. The HTTP test reproduced 422 instead of 200. Implemented the writer, session and staff interface.
## Next
Verify the HTTP and SQLite tests, workspace gates, Chromium flows and remote checks.
## Decisions
One correction per edition in a batch of up to five. Keep the singleton protocol. No provider.
## Dead ends
None.
## How to check
Run `cargo test -p elzevir-web --test staff_catalog identifiers` and `cargo test -p elzevir-store --test editing`, then workspace gates and browser checks.
