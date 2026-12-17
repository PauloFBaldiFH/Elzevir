# IA9c verified batch of identifier corrections

## Goal
Let a cataloguer select a bounded subset of verified transcriptions for a single atomic decision.
## Done
Checked main ae713cb7, IA9b and open branches. Only #1112 touches shared locales, unrelated acquisitions messages.
## Next
Specify the interaction, exercise the HTTP boundary, implement the native command and review UI, verify rollback and run gates.
## Decisions
One correction per edition in a batch of up to five. Keep the singleton protocol. No provider.
## Dead ends
None.
## How to check
Run staff_catalog identifiers and store editing tests, then workspace gates and browser checks.
