# Staff catalog conversation

Goal: a local, bounded conversation in staff search help with grounded OPAC links,
follow-up clues and fresh verification of ordinal selections.

Done: reviewed #1484 and the current grants, search and help lifetimes.
Next: failing app test, typed interpretation, endpoint, dialog and end-to-end checks.
Decisions: keep only normalized clues and ordered references in this dialog.
No provider, storage, page capture or writes. #1490 is editing the separate
author table controller in the staff bundle. Keep clear of it and reassess
before wiring the dialog. Other locale edits concern unrelated keys.
Dead ends: none.
How to check: run the discovery tests, staff login browser scenario and CI.
After d97127a1a both turn tests failed against the existing literal grammar, including an ordinal without context.
After 6713d956c the interpreter and resolver pass all 13 clue tests. Added reordering, visibility and HTTP refusal tests for the next step.
After e9b4be71d added a 4096-byte no-store endpoint with live authorization before and after the query and separate guided-chat Fluent keys. The other locale changes concern check-in, staff grants, author tables and preference triage only. Browser proof staged before dialog wiring.
After 79f26a124 all three targeted web tests passed. Wired only the search help controller. #1490 edits a separate author table closure roughly 1000 lines away. Running Chromium with the fictional two-credit catalog, and the staff smoke test.
After d392bf69b Chromium passed on English and pt-BR (390 px), including two same-title Works, current OPAC links, second record, additional clue, tab isolation and expiry. Staff login passed. Clippy requires clues/mod.rs for a module with children. Move the file without changing its Rust path.
After 85e4fd001 and the merge of #1477, simplified continuation parsing for Clippy and made the first-twelve and three-result budget explicit in both languages.
