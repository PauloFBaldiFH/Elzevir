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

## Evidence after fb8e90d97
A real 403 from the existing endpoint left one guided form in the open
dialog instead of zero. The staff smoke script already exercises the
guided modes, so extend it via an isolated second tab. Checked its path
for overlaps as well. Next invalidate all guidance on 401/403 and reject
unexpected link destinations before showing a reply.

## Implementation after 9b70adf36
The unchanged test server with the revised browser asset passed sign-in
and guidance checks in English and a narrow Brazilian Portuguese window.
Discard the current dialog on a denied submission. Limit navigation to
the expected staff and public search destinations. Recheck the compiled
assets, workspace and CI.

## Documentation after dbfcd71e9
Added operating instructions and documented the session check boundary.
The new #1217 changes separate report files. Verify the compiled asset,
both locales and independent report help before marking ready.
