# Reporting studio — inventory milestones and private library

> The PNG screen captures this page used to link were removed from the repository on 2026-12-21, because evidence is kept as text (see "Evidence without images" in `CLAUDE.md`). The labels below remain as a record of what was captured. The images are still in the git history before that change.

The first milestone entered the PR #317. The second part of `595429ab`. The block analysis unit is an example. In SQL, an aggregation can change this unit. The sample uses the first IDs of the institution and can favor old copies. For full operational statistics, the three fixed reports remain available. Their charts count all groups of the query.

## How to experiment

1. Compile binary with `cargo build --locked -p elzevir`. In a test institution, create an account with `elzevir staff add --data-dir DIRETORIO --login analista --report-studio --report-sql --report-export`. The command reads the password by default input. Grant inventory access only to those who can consult all units. The last two options are independent.
2. Go to **Equipment → Reports → Copy Reports Studio**. In the initial definition, `withdrawn = :value` with value 0 selects the copies still in the collection. Choose the columns, apply E in the fit and change one of the fields. The Run preset button shows the amount of copies considered and the number of lines displayed. The `instance_id` column identifies the bibliographic instance.
3. Give a name and save. The screen reopens the confirmed revision. Open the same report in two tabs to verify the refusal of an outdated recording. Search the report in the private library by the title. The page shows 20 at a time.
4. Use the explicit conversion action to view and edit the SQL of the blocks. The default SQL groups copies per unit. Choose **Replace block draft with this SQL** on the grouped query. The editor explains that aggregation requires SQL mode and preserves both drafts for further editing. Execution parameters are not registered in the definition.
5. Download buttons run the current draft again. The sample can change between preview and download. JSON conserves types and NULL and records the two limits. CSV uses comma and TSV uses tabulation, both with CRLF and double quotes for fields containing separator, quotes or line break. NULL turns empty field in these two formats. XLSX and ODS distinguish text, number and missing cell. Integers with more than 15 digits are exported as text to preserve accuracy.

## Functional comparison with Koha

The repository fixes the Koha 26.05.05, commit `4f25ee4`. The submodule was not initialized. The comparison uses the public code of this review and the six images provided. No record of the images was used in the software or evidence. There was no execution of the Koha server or pilot with librarians.
[Reporting controller for the reference revision](https://github.com/Koha-Community/Koha/blob/4f25ee4dced64026e546e047a0b7cbb371902e10/reports/guided_reports.pl)

| Observed or required capacity | Situation in this branch | Evidence or next dependency |
|---|---|---|
| Ready and total consultations | Three existing reports and ranking by measure | HTTP test `the_reports_are_shown_and_downloaded_as_csv` and `chart_ranks_all_real_groups_before_adding_the_total` |
| Reporting library | Private by account, title, search, order, pagination, recording with review control, revision history, editing from an earlier revision, copying a revision and transferring definitions by JSON file | `inventory_studio_checks_each_route_and_reopens_private_revisions` |
| Categories, bookmarks, sharing | Pending | Metadata and concessions are missing by definition |
| Saved SQL and parameters | A SELECT, projection of five whole fields, comparisons, CASE and aggregations, an entire parameter per execution | `reports::studio_tests` Tests and Screen Dictionary |
| Visual programming | Orderable projection, six integer comparisons, predicate sockets, AND/OR/NOT, operator search by translated label or comparison symbol, drag or use keyboard, undo/redo, subset conversion | `e2e/report-studio.mjs`; relational operators, sub-consultations, more types and parameters remain pending |
| Massive results | Previous 1,000 copies and up to 100 lines. Existing fixed reports have their own semantics | Full block downloads and the exact match count each use a single inventory snapshot. Interactive navigation is live. Explicit cancellation is missing on the interface |
| Export formats | CSV, TSV, JSON, ODS and XLSX from the preview with an explicit export permission. CSV, TSV and JSON also cover the complete collection in block mode | Reading spreadsheets by calamine in the tests. In Chromium, verification of all 30 thousand lines of the three integral formats |
| Charts | Fixed reports chart the top 12 groups per measure. Inventory block counts chart both withdrawal statuses, with labeled bars and numeric counts | Ranking test includes Total name group, synthetic total and exclusion of surplus groups. Axis designer, series and other types remain pending |
| Schedule, cache and saved results | Pending | Integrate native scheduler, fixed review, revalidation, idempotence, expiration and removal |
| Personal Data, Unit Filters, Publication and Results API | Pending | Do not grant access to institutional priors to people with smaller scope. New projections require own policy |
| SQL Koha conversion and complete catalog | Pending | Tables and functions MariaDB do not correspond to the projection. Design sources of circulation and cardinality by Item/Instance/Work before offering joins |

## Reproducible checks

- `cargo test --locked -p elzevir-store --lib reports` covers isolation, VM limit, truncation, aggregation and equivalence of queries with compound filter.
- `cargo test --locked -p elzevir --test patrons inventory_studio` covers login, CSRF, authorship, concurrent review, formats and revocation in active session.
- `cargo test --locked -p elzevir-store --test backup inventory_report_migration` reopens a synthetic database of version 76, records two revisions and checks the restored copy.
- `cargo test --locked -p elzevir-app --lib reports` opens the two spreadsheet formats with independent reader. `cargo test --locked -p elzevir-web --lib` covers text cells and the ranking of graphics.
- The records below of the form over the catalog come from the script `e2e/report-studio.mjs` as it was until `RS3-05`, when that form gave way to the blocks. Today `npm run report-studio` in `e2e/` starts its own library and checks what is left of the first Studio: the list of reports, the query in SQL, and the form of circulation. `npm run report-page` checks the blocks, and CI runs it in Chromium and Firefox.

Blocks · Library · Previa · SQL · Acquis chart

## Preview performance

`cargo bench --locked -p elzevir-store --bench inventory_preview` creates temporary databases with foreign keys, two units and one copy downloaded in every ten. The measured time starts at the port entry and ends with the aggregate table in memory. Each size receives a warm-up and 51 plays from a query. Linux x86-64, AMD EPYC 9V74, quota of four CPUs, optimized profile. Other checks run in the environment. The query always reads up to 1,001 lines of origin. These numbers measure prior, not an integral scan of the collection.

| Items in the database | Items on projection | p50 (μs) | p95 (μs) |
|---:|---:|---:|---:|
| 1,000 | 1,000 | 624 | 4,718 |
| 30,000 | 1,000 | 717 | 5,143 |
| 100.000 | 1,000 | 625 | 695 |
| 1,000,000 | 1,000 | 652 | 761 |

Editor JavaScript has 9,245 bytes without compression and uses only browser APIs. There is still a lack of baseline before/after boot and RSS, latency under concurrent circulation, export flow and full disk testing.

## Continuation

1. Set institutional filter by operator and unit before expanding sources. Create loan fixtures with return in another unit, historical category, anonymization, contributions and repeated subjects. Face counts with independent reference queries.
2. Extend consistent execution to the saved results and include cancellation in the interface. Use the same revision and parameters for export and graphics of the complete set. Check the charts with the same synthetic sample of 30 thousand matches used for downloads.
3. Zoom in the IR, dictionary and palette together. Cover NULL, ranges, dates, joins with cardinality, measurements, aliases and conversion by result equivalence. SQL-to-block conversion errors link to the relevant line and column. SQL execution errors still need location diagnostics.
4. Implement bookmarks, share and run/download audit. Schedule only after proving revalidation in delivery, restart, time zone and expiration.
5. Qualify in Windows and Firefox, screen reader, 200% zoom, operational restoration and pilot. No sensitive data should be part of the samples used to repeat the measurements.

## Full collection export

ID navigation entered PR #321. Exporting the blocks in CSV, TSV and JSON uses the same definition, filter and navigation order. The generation starts again in the first ID, even if the open page is in the middle of the collection. The anonymous temporary file is delivered only after the end of the reading and a new session, identity and export permission check. Each file uses a read transaction on a dedicated connection. Transaction ends before the file is delivered. While it is open, SQLite may need to store pages in the WAL to complete the reading. The `full_export_keeps_one_snapshot_across_writes_and_releases_it_on_exit` test verifies that a drop, an exclusion and an insertion between pages appear at the next export and that stopping the generation releases the transaction. The ODS and XLSX spreadsheets and SQL written by the operator use the sample.

In Chromium, the initial zero parameter definition was executed against 31,000 synthetic copies of consecutive IDs. The first 1,000 were downloaded. CSV and TSV coincided, byte byte byte, with the header and 30,000 expected lines. In JSON, the verification compared version, scope, columns and numerical values of each line after reading the file. The three downloads ended without inserting output lines into the DOM. The HTTP `inventory_studio_checks_each_route_and_reopens_private_revisions` test also covers header without data, order, ignored cursor when exporting, first page without matching and revocation of active session permission.

On the same 31,000-item fixture, a Chromium run with only staff interface and Report Studio permissions returned 30,000 for **Count all matching items**. A direct SQLite count of items with `withdrawn=0` returned the same total.

For the withdrawal status chart, the same account filtered on `item_id <= 30000`. The chart displayed 29,000 items still in the collection and 1,000 withdrawn items, matching a direct SQLite count grouped by withdrawal status. The selected report columns omitted the withdrawal flag.

With the Brazilian Portuguese interface in Chromium, the full CSV download with a semicolon separator and UTF-8 BOM contained exactly one BOM. Python’s CSV reader decoded all 30,000 data rows and their three columns, matching the SQLite reference query in item ID order.

## Transfer of definitions

In Chromium, an account with export permission downloaded an old block revision. An account with access to the studio in a second synthetic institution opened the file, checked the filter tree and saved the definition as revision
1. The HTTP `inventory_studio_checks_each_route_and_reopens_private_revisions` test covers the contents of the exported JSON, SQL permission in the destination, authoring, session token, file version, and size limit.
