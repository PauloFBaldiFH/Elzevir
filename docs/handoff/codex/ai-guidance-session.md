# IA13b · Session changes during guided discovery

## Goal
Remove stale help, links and typed guidance when either guided mode
reports a lost staff session or grant. Keep ordinary corrections usable.

## Done
Verified #1201 merged at 857d27f61 with seven successful Main jobs.
Rechecked main 8b97555b3, queued, and open pull requests. No shared
paths with import, acquisition, search facet or panel work.

## Next
Specify the dialog lifecycle. Reproduce loss of access in Chromium,
then fix the client and run the workspace and browser checks.

## Decisions
Use existing authorization outcomes. No grant changes, server contract
changes, model calls, database, search index or catalog editor changes.

## Dead ends
None.

## How to check
Use disposable local staff sessions. Test both guided modes in English
and Brazilian Portuguese. Run cargo nextest run --workspace --locked.
