# RS2-06, the fixed catalog reports rebuilt

- **Goal:** the fixed report by class and content rebuilt from blocks with the same totals; corpus `C-16` and `C-24`; counts of Works, Instances, and Items that match Koha on the oracle copy.
- **Done:** `reports/ready.rs` with the three definitions; the page of templates offers them (`POST /equipe/relatorios/estudio/modelos` saves a copy); tests in `cross_tests.rs`, `corpus_tests.rs`, and `report_questions/summaries.rs`.
- **Done too:** the reconciliation on the oracle machine, in `docs/evidence/reports-studio/rs2-06-koha-counts.md`; the scratch copy there was deleted.
- **Next:** full checks; open after `RS2-05` is on `main`, without this file.
- **Decisions:** the fixed report stays, for accounts without the Studio. The ready reports have their own form, before the list of old templates, so the search of that list is unchanged.
