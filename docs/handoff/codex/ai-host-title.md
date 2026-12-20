# IA7j · Guided search by host title

Goal: find parts by the title of a journal, book or other host through an existing public filter.
Done: #1286 merged with seven Main checks passing. Rechecked 58855cbfe and open #1307, #1306, #1296, #1292 and #241. No overlapping paths. Leave the staff bar and shared translations with the other fronts.
294243b8e opened #1308. Specified the two languages, the public host-item row and the separation from staff identifiers.
31e6309b9 recorded the grammar. Chromium returned 422 for a title and host request against the fictional parts catalog. Added application, SQLite and Tantivy tests and a browser check.
cb7b73b11 added regression coverage. The parser now uses the existing public HostItem row. Updated the operator guide and roadmap.
e298ed81e implemented the host aliases. Merged #1306 in 68af8b193 and reviewed #1307. Exercise database visibility before reindexing as well as after it.
6b5aac46a covered visibility before reindexing. Reproduced a Clippy warning on needless raw string hashes. Simplified the literal. The focused Clippy check and both real host search tests passed. Reviewed #1307, which leaves the help shortcut unchanged.
Next: revalidate after merging the staff entry changes and remove this file.
Decisions: explicit host title only. Use RowField::HostItem and the public scope. No host record number, inferred material type, new index or provider.
Dead ends: none.
How to check: guided discovery unit tests, host_search against SQLite and Tantivy, staff browser journey and workspace checks.
