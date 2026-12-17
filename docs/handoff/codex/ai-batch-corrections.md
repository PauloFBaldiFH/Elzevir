# IA9c verified batch of identifier corrections

## Goal
Let a cataloguer select a bounded subset of verified transcriptions for a single atomic decision.
## Done
54900831 opened #1113. Checked main through e59458de, IA9b and open branches. Only #1112 touches shared locales, unrelated acquisitions messages.
b6fefc98 specified the selection and regression cases. The HTTP test reproduced 422 instead of 200. Implemented the writer, session and staff interface.
a2e34776 implemented the native batch. All 20 SQLite editing tests passed. The HTTP assertion now checks storage form and the exact selected IDs. #1115 adds unrelated invoice commands and translations.
bf807c93 fixed the storage assertion. 8 HTTP cases and both Chromium flows passed. Removed the redundant Edit path reported by CI in the test.
1490bbf7 and febb4354 brought in ef9e86cd and removed the warning. Clippy flagged the shared fake editor at 104 lines. Extracted its unchanged stale revision check.
## Next
Verify workspace gates and remote checks after merging main.
## Decisions
One correction per edition in a batch of up to five. Keep the singleton protocol. No provider.
## Dead ends
The first HTTP test expected the matching key for an ISBN-10. The catalog correctly stores the compact ISBN-10 and matches via ISBN-13.
## How to check
Run `cargo test -p elzevir-web --test staff_catalog identifiers` and `cargo test -p elzevir-store --test editing`, then workspace gates and browser checks.
