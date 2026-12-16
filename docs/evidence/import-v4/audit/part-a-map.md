# Universal import audit, part A: map and traceability

Base: `main` at `d7cd6d7b` (2026-12-16), which contains PR #1009 (phase
4h), plus the phase 4h close-out in PR #1015 (Staff ISSN and DOI evidence).
Findings with reproductions are in part B.

## Scope and method

- Read `CLAUDE.md`, the master prompt
  `samples-import-tool/PROMPT-MESTRE-IMPORTACAO-UNIVERSAL-ELZEVIR-v4.md`
  (sections 3, 4, 5, 6.1 to 6.7, 7 to 11.1, 13, 14), doc 03 "Universal import
  v4 track", `docs/specs/catalog/universal-import-v4.md`,
  `structural-inventory.md`, `cross-source-relationships.md` and
  `docs/evidence/import-v4/README.md`.
- Traced each entry route by reading code, from the CLI (`crates/elzevir/src`)
  and Staff routes (`crates/elzevir-web/src/importing/`) through
  `elzevir-app/src/import/` to the writer (`elzevir-store`).
- Ran the focused import test suites listed in "Commands run". All passed. A
  matrix row is "implemented and verified" only when one of those passing
  tests targets the requirement directly. A passing test proves the behavior
  it asserts, not the whole requirement.
- PR numbers: the clone is shallow (history starts on 2026-12-14). The merge
  commits visible are #996, #998, #999, #1003, #1006 and #1009. PRs #228,
  #229, #304, #305, #307 and #308 are cited from the evidence README and
  spec, not from `git log`. Rows for work merged before 2026-12-14 say
  "before shallow history".
- Privacy: I did not open any sample data file. Only directory listings,
  file sizes and the master prompt were read under `samples-import-tool/`.

## Entry routes and data flow

Common spine. The CLI (`crates/elzevir/src/import_batch_cli.rs::Step`) and
Staff (`crates/elzevir-web/src/importing/mod.rs::routes`) build the same
`elzevir_app::import::batches::BatchCommand`. Staff goes through the
`BatchPort` implemented by `crates/elzevir/src/import_service/mod.rs::WebImports`,
which calls the same `import_service::execute` as the CLI (CLI passes
`live = None`, `mixed_access = true`, then checks
`elzevir_store::can_review_mixed_import` for mixed commands). Staging lives in
the private batch directory (`crates/elzevir/src/import_batches/mod.rs::Batches`),
which holds no store handle. Every writer command gets one `audit_log` row in
`crates/elzevir-store/src/writer.rs::apply_one`. Catalog writes queue a
`REINDEX_INSTANCE` effect (`crates/elzevir-store/src/catalog.rs::reindex`,
drained by `crates/elzevir-store/src/effects.rs`). Agents and subjects are
reindexed through SQL triggers in `crates/elzevir-store/src/authority_index.sql`.

| Route | Entry point | Parse and decode | Intermediate form | Preview | Confirmation binding | Write (writer command, store function) | Index | `audit_log` actor | Write path |
|---|---|---|---|---|---|---|---|---|---|
| Direct MARC import | `elzevir import FILE` → `catalog_cli.rs::import` | `import::import_marc21` (ISO 2709); MARCXML/MRK only with `--preview` | `catalog::NewRecord` | `--preview` → `elzevir_store::preview_import` | None: writes on run; replacement refused | `RecordSink for ElzevirStore` → `WriteCommand::Catalog(AddRecord/ImportRecord)` (`elzevir-store/src/import.rs::submit`) | Instance reindex effect | none | yes |
| Catalog batch, MARC (ISO, MARCXML, MRK, UNIMARC by record) | CLI `stage`/`edit`/`preview`/`confirm`; Staff `POST /equipe/acervo/importar`, `/{id}/{action}` (`editar`, `prever`, `confirmar`), `/{id}/regra` | `import_detection`, `Batches::render`, `import::import_marc21`, `import/unimarc.rs` | `edits::Recipe` (MARC tag edits, exclusions, matching) | `import_service::preview` | `preview_sha256` stamp re-derived in `import_service::confirm` | `PreparedInput::submit` → `RecordSink` (Staff: `ElzevirStore::import_as`) → `WriteCommand::Catalog` | Instance reindex | Staff: operator; CLI: none | yes |
| Catalog batch, Koha SQL partial | CLI `stage --koha-sql`; Staff upload | `import/koha_sql/{parser,assemble}.rs`, `koha_sql::with_originals`; full backup refused (`DumpProblem::FullBackup`) | MARC records with 952 items | same as above | same | same | same | same | yes |
| Catalog batch, Biblivre 949 profile | `Recipe.biblivre` (`import/biblivre.rs::Profile`), Staff registry form | MARC path above | MARC + explicit 949 interpretation | same | same | same | same | same | yes |
| Catalog batch, spreadsheet | CLI `stage --table` + `edit` (TOML/JSON); Staff `/{id}/planilha` (`import_sheets.rs::apply`) | `import/table.rs::TableReader` (CSV/TSV, UTF-8/Latin-1); `containers/book.rs` (XLSX/ODS) | `sheet::TableSettings` with positional `sheet::Profile` (or generated BIBFRAME model header) | `import_service::prepare_table` | same stamp | `PreparedTable::submit` → `RecordSink` → `WriteCommand::Catalog` | Instance reindex | Staff: operator; CLI: none | yes, operator-authored profile only |
| Container members (ZIP/gzip/workbook) | `Recipe.archive` (`containers::Selection`) | `import/containers/{mod,zip,book}.rs` | selected member → MARC or table path | same | same | same | same | same | yes |
| PostgreSQL COPY inventory (1a) | CLI `inventory FILE`; Staff `POST /equipe/acervo/importar/inventario/postgresql` | `import/postgres.rs` | aggregate counts only | report | none | none | none | none | no |
| Source set (1b) | CLI `stage-set`, `archive-set`; Staff `/conjuntos`, `/{id}/conjunto` | member bytes + SHA-256 manifest | `SourceSet` | list | `Batches::verify_set` | none (`confirm` refuses: "source sets are inventory only") | none | none | no |
| Relations preview (1c) | CLI `relations --profile folio-v1 \| --plan`; Staff `/{id}/relacoes` | `import/relations/{rows,join,lineage,folio}.rs` | `relations::Plan` (v2 recipe) | `Batches::relations` | none | none | none | none | no |
| Structural inspection 1d, 4a to 4h | CLI `inspect --reader ... [--plan]`; Staff `/{id}/inspecionar` | `import/inspection/{mod,fields,hybrid,values}`, `import/evidence/{mod,records,identifiers,keys/*}`, `import/identifiers.rs` | `inspection::Report`; plans `inspection::fields::Plan` (4g/4h) and `evidence::keys::mapping::Plan` (4f) | `Batches::inspect` | plan binding digests only | none | none | none | no |
| Mixed dependency review | CLI `mixed-review`; Staff `/{id}/dependencias` | `import/mixed.rs`, `sql_rows.rs`, `inspection::mariadb_rows` | `mixed::Plan` (operator names tables and keys) | counts by class | none | none ("read-only review has no commit step") | none | none | no |
| Patrons (standalone) | CLI `register --plan [--confirm]`; Staff `/{id}/leitores`, `/equipe/importar/{classe}` | `import/patron/{mod,marc}.rs` (delimited, MARC envelope, COPY, MariaDB VALUES) | `patron::Plan` (explicit positional, branch, category) → `patron::Row` | `import_service/registration.rs::review_patrons` | stamp over batch, revision, manifest, plan, observations | `WriteCommand::ImportPatrons` → `elzevir-store/src/patron_import.rs::apply` | none observed (no effect emitted) | operator (`submit_as`) | yes, explicit plan |
| Authorities (standalone) | CLI `authorities --plan [--confirm]`; Staff `/{id}/autoridades` | `import/authority/{mod,document,table,unimarc}.rs` (MARC21 ISO/XML/MRK, UNIMARC/A, table, MariaDB XML cell) | `authority::Plan` → `authority::Document` | `registration.rs::review_authorities` | stamp as above | `WriteCommand::ImportAuthorities` → `authority_import.rs::apply` | agent/subject SQL triggers | operator | yes, explicit plan |
| Combined registrations and joint catalog | CLI `register-both`, `register-selected`; Staff `/{id}/cadastros` | as above + `joint_catalog.rs`, `joint_catalog_relational.rs` (`RelationalMapping::{MariaDb,Copy}` needs an embedded MARCXML column), `postgres_records.rs` | `independent::RegistrationPlans`, `joint_catalog::Command` with optional `Checkpoint` | combined review | `RegistrationPlans::stamp`; writer revalidates in `joint_catalog::revalidate` | `WriteCommand::ImportRegistrations` → patrons, then authorities, then `joint_catalog::apply` → `catalog::apply` | Instance reindex for catalog units | operator | yes, explicit plans |
| Movements (loans, returns) | CLI `movements --plan [--confirm]`; Staff `/{id}/circulacao` | `import/movements.rs` | `movements::Plan` | `import_service/movements.rs` | stamp | `WriteCommand::ImportMovements` → `movement_import.rs::apply` | none | operator | yes, explicit plan |
| Koha patron sheet | `elzevir import-patron-sheet [--confirm]` | `patron_sheet_cli.rs` | Koha column names | default run is preview | flag | `WriteCommand::Patrons(PatronCommand::ImportSheet)` | n/a | none | yes (dedicated) |
| Koha switch and migration | `switch-from-koha`, `migrate-koha`, `verify-koha` | `koha_sql::read_database_catalog`, `koha_migration/*` | dedicated | `verify-koha` compares after the fact | dedicated contract | `WriteCommand::Catalog`, `WriteCommand::Patrons`, `MigrateKohaAuthorities` | catalog reindex + index build | none | yes (dedicated, outside universal tool) |

Notes.

1. **Inferred plans never reach a writer.** The 4a to 4h readers run in
   `Batches::inspect` and `Batches::relations`, which own no store. The two
   plan types they emit (`inspection::fields::Plan`,
   `evidence::keys::mapping::Plan`) and `relations::Plan` are not consumed by
   any `prepare`, `confirm` or `WriteCommand` path. Searching for
   `fields::Plan`, `mapping::Plan` and `evidence::` outside the read-only
   modules finds only the Staff inspection view
   (`crates/elzevir-web/src/importing/inspection.rs`) and one transport probe
   in `sheet.rs`. The specs say the same (4a "never selects a mapping, creates
   a recipe or authorizes any writes"; 4g "No ... catalog write, or approval
   of a future write follows").
2. **Write paths for a source without a Rust profile do exist, but are
   hand-authored.** An operator can write `sheet::Profile` (one flat
   CSV/TSV/XLSX/ODS table, one row per description or item, no joins),
   `patron::Plan`, `authority::Plan`, `movements::Plan`, or
   `RelationalMapping` (SQL tables, but only with a MARCXML description
   column). None consumes inference output, and no converter exists from
   `fields::Plan` to `sheet::Profile`. The 4g/4h target vocabulary is also
   wider than the executable one: `import_fields.rs::native_serial_and_doi_choices_rehearse_every_row_without_widening_sheet_profiles`
   asserts that `Instance.catalog.issn` and `Instance.catalog.doi` are not in
   `sheet::mapping_targets()`. A normalized non-MARC catalog (SLiMS,
   OpenBiblio, PMB, the master prompt's `cad_obras` example) has no write path.
3. **Audit attribution differs by interface.** Catalog batch confirmation
   passes an actor only for Staff (`import_service::confirm` uses
   `store.import_as(actor)` when `live` is set, otherwise the bare store), so
   CLI catalog imports are logged with a null actor although `--operator` is
   required (checked: `import_service::confirm` picks `(store, actor)` from
   `live` and falls back to `(&local.store, None)`). Registration, authority and movement writes use `submit_as(actor)`
   in both interfaces. Detail for part B.
4. **Indexing after registrations.** Patron search is a live SQL query
   (`elzevir-store/src/patron_desk.rs::search`); authority imports are
   reindexed through the triggers in `authority_index.sql` and
   `authority_index::announce`; movement imports reindex the Instance through
   the `availability_loan_added` trigger and `availability::announce`. No
   stale index was found (checked in part B).
5. **Export.** Catalog imports keep the original record in `original_records`
   and identities in `import_identities`, `instance_origins` and
   `item_origins` (`crates/elzevir-store/src/import_provenance.sql`). Export
   goes through the normal catalog exporter. `import_native_sheet.rs::twenty_native_books_resolve_names_export_marc_and_match_on_reimport`
   checks the export of a sheet import. No import-specific export route exists.

## Traceability matrix

State vocabulary: IV = implemented and verified; INV = implemented, not
verified here; PI = partially implemented; DA = documented but absent;
A = absent. C1 to C4 in the test column refer to "Commands run"; the test passed in that run.

| # | Requirement (master prompt section) | Code (file, symbol) | Test (file::name) | PR | State |
|---|---|---|---|---|---|
| 1 | §3 Three classes as separately selectable modules sharing source identity | `import/independent.rs::Class`, `RegistrationPlans`; `import_batches/source_set.rs` | `staff_import/registration.rs::single_class_staff_capture_requires_only_its_native_permission` (ran C4) | before shallow history | IV |
| 2 | §3 An author string is not an authority; operators are not patrons | `evidence/keys/roles.rs`; `patron/mod.rs::Plan` | `import_roles.rs::a_join_between_descriptions_and_authorities_does_not_establish_a_role` (C1); `staff_import/registration.rs::patron_copy_selection_commits_on_staff_and_replays_without_importing_operators` (C4) | #999 (roles) | IV |
| 3 | §3.1 Standalone bibliographic import (MARC, sheet, partial dump) | `import_service::{prepare,confirm}`; `sheet.rs`; `koha_sql` | `import_batch.rs::partial_koha_sql_uses_preview_revision_and_the_same_iso_writer`, `::positional_toml_prepares_a_sheet_and_refuses_duplicate_barcodes_in_a_new_batch`, `::a_nested_ods_stores_twenty_native_books_matches_isbn_and_blocks_duplicates` (C4) | before shallow history | IV |
| 4 | §3.1 Standalone patron import | `import/patron/mod.rs`; `import_service/registration.rs::run` | `staff_import/registration.rs::patron_review_commits_on_staff_and_replays_offline_with_private_counts` (C4); store `import_patrons.rs::repeated_registration_is_idempotent_and_stale_confirmation_rolls_back` (C3) | before shallow history | IV |
| 5 | §3.1 Standalone authority import with later linking to existing bibliographic occurrences | `import/authority/*`; `elzevir-store/src/authority_import.rs` | store `import_authorities.rs::qualified_occurrences_reconcile_before_and_after_with_their_roles_and_origins` (C3) | before shallow history | IV |
| 6 | §3.1 Mixed dump: detect all classes without name hints, select 1 to 3 | selection: `RegisterSelected`, `mixed::Plan`; detection only as 4b cell evidence (`evidence/records.rs`) | `staff_import/selection.rs::all_seven_native_selections_write_only_approved_classes_and_replay` (C4) | before shallow history | PI: selection works; classes are named by the operator's plan, not detected |
| 7 | §3.1 Complementary source sets, installation confirmed, no cross-institution ID join | `import_batches/source_set.rs`; manifest origin | `import_batch.rs::source_set_cornell_inventory_keeps_origins_separate` (C4); `import_mixed.rs::same_table_name_in_two_members_is_scoped_before_resolving_item_parents` (C2) | #307 (docs) | IV |
| 8 | §3.1 Import at different times, re-encounter without duplication | origin tables; movement retry | `staff_import/combined_oracle.rs::seven_selections_and_complementary_circulation` (C4) | before shallow history | IV |
| 9 | §3.1 Reimport: create, link, update selected fields, preserve, skip, pending | catalog: `matching::{OnMatch,OnNoMatch,ItemAction}`; registrations: `independent::Review` has only create, unchanged, linked | store `matching.rs::a_match_can_replace_the_stored_description` (C3) | before shallow history | PI: field-level update exists for catalog only; no update for patrons or authorities |
| 10 | §3 Circulation optional; only proven types; holds, fines inventoried | `import/movements.rs` (loans, returns) | `staff_import/movements.rs::movements_require_current_scoped_evidence_then_commit_and_replay_without_reopening_a_loan` (C4) | before shallow history | PI: loans and returns only; holds and fines not reported by class |
| 11 | §3 Out-of-scope subsystems inventoried with declared destination | `inspection` `sql-values` counts; mixed review "outside selection" counts | `source_inspection.rs::sql_counts_original_layouts_by_source` (C2) | before shallow history | PI: counted, not classified or explained |
| 12 | §4, §4.1 One engine: staging → plan → three projections → reconciliation → preview → writer | separate pipelines: `RecordSink` (catalog batch), `ImportRegistrations`, `ImportMovements`, dedicated Koha switch | n/a | n/a | PI |
| 13 | §4.1 Staff and CLI share the service; no business rules in handlers | `import_service::WebImports` (`BatchPort`), `import_service::execute` | `staff_import.rs::inspected_source_is_private_scoped_and_identical_in_cli_and_staff`, `::mixed_dependency_review_replays_the_same_private_member_in_cli_and_staff` (C4) | before shallow history | IV (audit actor differs, note 3) |
| 14 | §4.1, §5 No dump executed; Rust-only runtime | `sql_lexer.rs`, `postgres.rs`, `inspection/values` | `import_postgres.rs::incomplete_data_and_unsupported_commands_return_no_inventory` (C2); `source_inspection.rs::sql_literals_layouts_offsets_and_incomplete_inputs` (C2) | #305 (docs) | IV |
| 15 | §4.2 Typed contracts (SourceDescriptor, Inventory, RecordRef, SchemaProfile, MappingRecipe, MigrationPlan, MigrationOutcome) | manifest and member digests, positions; at least ten unrelated plan types (`edits::Recipe`, `sheet::Profile`, `patron::Plan`, `authority::Plan`, `movements::Plan`, `mixed::Plan`, `relations::Plan`, `RelationalMapping`, `fields::Plan`, `keys::mapping::Plan`) | n/a | n/a | PI: no unified recipe or migration plan |
| 16 | §4.2 Distinguish absent, null, empty; keep leading zeros | `postgres.rs`, `sql_rows.rs`, `patron/marc.rs` | `import_postgres.rs::copy_counts_lexical_cells_without_disclosing_them`; `import_mixed.rs::mariadb_movement_dates_distinguish_sql_null_from_text_and_require_both_dependencies`; `import_patrons.rs::explicit_registration_marc_fields_preserve_leading_zeroes_and_refuse_unmapped_or_repeated_values` (C2) | before shallow history | IV |
| 17 | §4.2 Declarative versioned recipe with typed operators (normalize, dates, split, lookup, group, join, vocabulary) | `edits::Change` (MARC tag edits); `sheet::Profile` (`trim`, `GroupBy::{Isbn,Title}`); joins only in read-only `relations::Plan` | `import_batch.rs::preview_revision_and_original_are_required_then_only_the_edited_field_changes` (C4) | before shallow history | PI |
| 18 | §4.2, §14.2 Streaming, no whole base in RAM | streaming readers; `joint_catalog::MAX_BYTES` 8 MiB and `MAX_RECORDS` 1,024 per transaction | n/a (no scale run) | n/a | INV |
| 19 | §5 Detection by content; extension is a weak hint | `import_detection/{mod,sql}.rs` | `import_detection.rs::every_format_has_content_evidence` (C2); `staff_import.rs::selecting_a_marc_reader_does_not_override_container_evidence` (C4) | before shallow history | IV |
| 20 | §5 gzip, ZIP, zstd, zlib, tar with cumulative limits | `containers/{mod,zip}.rs` (ZIP, gzip) | `import_containers.rs::a_large_declared_expansion_is_refused`, `::the_member_limit_counts_both_archive_levels` (C2) | before shallow history | PI: zstd and tar absent |
| 21 | §5 MARC ISO/MARCXML/MRK; bib, holdings, authority; UNIMARC bib and authority | `import/mod.rs`, `unimarc.rs`, `authority/unimarc.rs`; holdings records refused (`RecordFailure::NotBibliographic`); 852/866 only via `export/holdings_import.rs` | elzevir `import_preview.rs::three_marc_formats_preview_without_creating_a_catalog` (C4); `import_authorities.rs::all_three_transports_bind_the_semantics_to_the_exact_private_original` (C2) | before shallow history | PI: standalone MARC holdings records are refused |
| 22 | §5 CSV, TSV, XLSX; evaluate XLS, ODS, DBF | `table.rs`, `containers/book.rs` | `import_containers.rs::recognizes_xlsx_and_ods_by_structure_and_reads_saved_values` (C2) | before shallow history | PI: XLS and DBF absent |
| 23 | §5 JSON, JSONL, XML, FOLIO exports; RDF input | `relations/rows.rs` (JSONL, TSV envelope, read-only) | `import_batch.rs::relations_preview_reconstructs_the_cornell_hierarchy` (C4) | #308 (docs) | PI: read-only; no JSON write path; no RDF in the import tool |
| 24 | §5 SQL text: MySQL, PostgreSQL COPY and INSERT, SQLite | `inspection/values`, `postgres.rs`, `koha_sql/parser.rs` | `import_postgres.rs::pg_dump_10_fixture_reconciles_both_tables` (C2) | #305 (docs) | PI: PostgreSQL INSERT and SQLite dialect not shown by a test |
| 25 | §5 Binary SQLite read-only; PGDMP | none | none | n/a | A |
| 26 | §5 ISIS/CISIS, Biblioteca Fácil decoding | none (evidence README studies them offline) | none | n/a | DA |
| 27 | §5 Encodings (UTF-8, BOM, MARC-8, ISO 5426, Latin-1, Windows-1252), `NULL` vs `\N` | `elzevir-marc` charset (`marc8_to_utf8`, `iso5426_to_utf8`); `table.rs::Encoding::Latin1` | store `import_preview.rs::marc8_conversion_retains_the_original_record_and_its_declaration` (C3); `import_table.rs::tsv_decodes_latin1_only_when_selected` (C2) | before shallow history | PI: no Windows-1252 option |
| 28 | §5 No support claim from magic bytes; explicit block | `koha_sql::DumpProblem::FullBackup`; `ImportFormat::Unknown` | elzevir `import_detection.rs::unsupported_formats_leave_an_existing_catalog_unchanged` (C4) | before shallow history | IV |
| 29 | §6.1 Full streaming inventory; DDL, PK/FK; order-independent schema fingerprint | `inspection/values` layouts; 4f header-digest binding in `evidence/keys/mapping.rs` | `import_roles.rs::a_junction_plan_survives_new_values_and_order_but_never_swaps_roles` (C1) | #1003 | PI: no PK/FK or constraint extraction as evidence |
| 30 | §6.1.4 Bounded statistics without PII leakage | `evidence/mod.rs::analyze` | `import_evidence.rs::opaque_fields_use_all_rows_without_exposing_the_header_or_values` (C1) | before shallow history | IV |
| 31 | §6.1.5 Strong markers (MARC, ISBN, ISSN, ISNI, ORCID, card, barcode, accession) | `identifiers.rs`, `evidence/identifiers.rs`, `evidence/records.rs` | `import_evidence.rs::opaque_serials_and_dois_need_independent_complete_spellings`, `::record_evidence_separates_embedded_classes_and_counts_rows_once` (C1) | #1009 | PI: ISBN, ISSN, DOI, embedded MARC only |
| 32 | §6.2 Classify tables and records into roles (bib, items, patrons, authorities, circulation, auxiliary, security, unknown) | `evidence/records.rs::Classification` (catalog/authority in cells); `relations/folio.rs` | `import_evidence.rs::record_evidence_abstains_when_the_native_projection_or_leader_disagrees` (C1) | before shallow history | PI: no patron, circulation or security role |
| 33 | §6.2 Junction tables and N:N detection | `evidence/keys/roles.rs` | `import_roles.rs::shared_keys_require_review_even_when_both_associations_are_complete` (C1) | #999 | IV |
| 34 | §6.2 Several possible profiles → show alternatives, do not force | `relations/folio.rs` (only profile) | `import_relations.rs::recipes_require_an_unambiguous_binding_or_explicit_absence_for_each_role` (C1) | #308 (docs) | IV (one profile) |
| 35 | §6.3 Independent signals with documented, calibrated weights | lexical aliases `data/import-header-aliases.tsv`; value tests; key coverage | `import_evidence.rs::contradictory_sparse_and_repeated_values_hold_back_a_suggestion` (C1) | before shallow history | PI: thresholds documented as not calibrated |
| 36 | §6.3 Keys, composite keys, coverage, orphans; budget against quadratic comparison | `evidence/keys/{mod,composite}.rs` | `import_keys.rs::coverage_does_not_explain_coincidences_or_repair_incomplete_keys`, `::a_failed_last_member_or_a_budget_overrun_discards_the_report` (C1) | #998 | IV |
| 37 | §6.4 Per-proposal states, deterministic, ties stay pending | `evidence::Assessment` | `import_evidence.rs::alternatives_and_repeated_destinations_never_resolve_by_position` (C1) | before shallow history | IV |
| 38 | §6.4 Unknown source requires explicit approval of the mapping, then full revalidation before writing | explicit plans + writer revalidation; no approval step for inferred proposals | `import_batch.rs::catalog_change_between_cli_preview_and_confirmation_requires_another_review` (C4) | before shallow history | PI |
| 39 | §6.5 Persist approved recipes; reoffer on same schema with compatibility check; local vs distributed profiles; PII-free export | 4f plan reuse (operator keeps the JSON); no recipe store | `import_roles.rs::a_junction_plan_survives_new_values_and_order_but_never_swaps_roles` (C1) | #1003 | PI |
| 40 | §6.5, §6.7 Separate evaluation set; generalization proof | none | none | n/a | A |
| 41 | §6.6 Same engine with profile, variant and no profile; profile-disabled diagnostic | shared evaluator for `folio-v1` and explicit recipe; Koha SQL and Biblivre are dedicated paths | `import_batch.rs::explicit_recipe_replays_by_content_and_refuses_changed_or_ambiguous_sources` (C4) | #308 (docs) | PI |
| 42 | §6.6 Human corrections become executable declarative recipes without Rust patches | explicit plans (notes item 2); inferred plans not executable | `staff_import.rs::field_review_rechecks_staff_decisions_in_the_cli_and_rejects_ambiguous_forms` (C4, read-only) | #1006 | PI |
| 43 | §6.7 Holdout gate: a never-seen source goes from inventory to validated import after approval | none | none | n/a | A |
| 44 | §6.7 Comparison: profile vs heuristic vs reused recipe vs AI, with metrics | none | none | n/a | A |
| 45 | §7.1 MARC21 authorities in three transports; Leader/06 z; split mixed lots | `authority/document.rs`; bibliographic stream refuses authorities | `import_authorities.rs::wrong_class_and_unqualified_families_cannot_enter_as_marc21_authorities` (C2); store `import_preview.rs::mixed_stream_detects_format_for_each_bibliographic_record_and_refuses_authorities` (C3) | before shallow history | PI: mixed lots are refused, not split |
| 46 | §7.1 UNIMARC/A with its own rules | `authority/unimarc.rs` | `import_authorities.rs::unimarc_authorities_preserve_their_original_and_reconcile_to_native_semantic_forms` (C2) | before shallow history | IV |
| 47 | §7.1 SQL authorities: embedded MARC, normalized author or subject tables, Koha `auth_header` | MariaDB XML cell (`import_mariadb_authorities`); no normalized-table authority reader | `import_mariadb_authorities.rs::the_whole_source_is_bound_and_each_selected_cell_must_be_one_authority` (C2); `staff_import/selection.rs::reviewed_mariadb_authority_from_an_operator_named_table` (C4) | before shallow history | PI |
| 48 | §7.1 Tabular authorities proposed, never auto-promoted | `authority/table.rs` | `import_authorities.rs::explicitly_mapped_authority_table_keeps_order_exact_source_and_unprojected_cells` (C2) | before shallow history | IV |
| 49 | §7.1 RDF, BIBFRAME, SKOS authorities | none (spec lists as future input) | none | n/a | DA |
| 50 | §7.2 1XX/4XX/5XX/670/667 semantics; unprojected fields kept; internal notes private | `authority/document.rs` | `import_authorities.rs::unsupported_fields_and_qualified_relationships_keep_their_positions_and_bytes` (C2) | before shallow history | IV |
| 51 | §7.3 Origin-qualified identity; no merge by name; two passes for cycles; unresolved targets pending | `authority_import.rs::apply` | store `import_authorities.rs::a_private_authority_document_creates_native_homonyms_and_reciprocal_references_once`, `::local_reconciliation_refuses_conflicts_ambiguity_and_edits` (C3) | before shallow history | IV |
| 52 | §7.3 Update and reimport without duplicating authorities or variants | replay reports unchanged; no update | `staff_import/registration.rs::staff_authority_confirmation_retains_original_after_cli_cancel_and_replays` (C4) | before shallow history | PI |
| 53 | §7.4 Mandatory authority fixtures (homonyms, person vs organization, hierarchy, cycles, two origins, late arrival, internal note, all formats) | fixtures under `crates/elzevir-store/tests/data/import-v4/` | rows 45 to 51 | before shallow history | PI: person vs same-named organization and organization hierarchy not identified in test names |
| 54 | §8 Keep Work/Instance/Item mapping; separate barcode, accession, copy number, chronology; note visibility | `marc_mapping/*`, `import/mod.rs` | store `import_preview.rs::two_copies_retain_separate_barcodes_inventory_numbers_and_chronology`, `::confirmed_overlay_preserves_local_fields_and_omitted_item_columns` (C3) | #228 (docs) | IV |
| 55 | §8 Item profiles by source: Koha 952, Biblivre 949, Pergamum zero items, external tables, sheets | `koha_sql/assemble.rs`, `biblivre.rs`, `joint_catalog_relational.rs`, `sheet.rs` | `import_batch.rs::biblivre_profile_reviews_commits_and_replays_the_eighteen_holdings` (C4); store `import_preview.rs::mnemonic_fixtures_keep_local_fields_and_agency_control_numbers` (Pergamum 10 records, 0 items, C3) | #229 (docs) | IV (MARC holdings records: row 21) |
| 56 | §8 Verify OPAC, public search, RDF and exports after import | export: notes item 5; search count only in ignored cutover tests and `verify.py --native-koha` | store `import_native_sheet.rs::twenty_native_books_resolve_names_export_marc_and_match_on_reimport` (C3) | before shallow history | PI: search and OPAC not run here |
| 57 | §9 Patron only when role is shown; card vs external ID; zeros; CPF and email are not merge keys | `patron::Plan` (explicit columns, `agency`) | `import_patrons.rs::duplicate_or_unmapped_claims_refuse_every_row_without_echoing_values` (C2) | before shallow history | IV |
| 58 | §9 No credentials, privileges or staff flags migrated | `patron/mod.rs` | `import_patrons.rs::registration_uses_native_fields_and_keeps_credentials_out_of_the_candidate`, `::mariadb_uses_named_columns_and_never_decodes_omitted_credentials` (C2) | before shallow history | IV |
| 59 | §9 Branch and category resolved before writing; no unapproved default | `patron::Plan.branch`, `.category` | store `import_patrons.rs::repeated_registration_is_idempotent_and_stale_confirmation_rolls_back` (C3) | before shallow history | IV |
| 60 | §9 Circulation by explicit migration commands; no notices or fines; orphans pending; one open loan per item | `movement_import.rs::apply` | `import_mixed.rs::conflicting_open_loans_block_each_other_even_if_one_patron_is_absent` (C2); `staff_import/movements.rs::movements_defer_the_whole_item_and_revalidate_incomplete_timelines` (C4) | before shallow history | IV |
| 61 | §10.1 Source identity: installation, class, system, value | `import_identities`, `patron_origins`, `instance_origins` | store `import_authorities.rs::local_keys_are_framed_and_unique_across_statements` (C3) | #228 (docs) | IV |
| 62 | §10.2 Matching: none, unique, ambiguous, conflict; no silent duplicate | `elzevir-app/src/matching.rs`, `elzevir-store/src/matching.rs` | store `import_preview.rs::ambiguous_stale_and_cross_instance_matches_cannot_write_even_part_of_a_unit` (C3) | before shallow history | IV |
| 63 | §10.3 Preview counts reached objects (shared Work, items, loans) | `import/preview.rs` | store `import_preview.rs::preview_tracks_shared_work_versions_holding_branch_and_open_loan` (C3) | before shallow history | IV |
| 64 | §10.4 Confirmation bound to digest, recipe and versions; writer revalidates | `import_service::confirm`; `joint_catalog::revalidate` | `import_batch.rs::tampering_and_protected_identifiers_block_confirmation` (C4) | before shallow history | IV |
| 65 | §10.5 Single writer; atomic unit; bounded transactions with checkpoints | `writer.rs::commit_batch`; `joint_catalog::Checkpoint` | store `import_preview.rs::refusal_on_the_last_item_rolls_back_a_reviewed_replacement` (C3); `staff_import/selection.rs::mariadb_catalog_pages_resume_after_restart_and_rollback` (C4) | before shallow history | IV |
| 66 | §10.6 Dependency order: registrations, authorities, catalog, links, movements | `elzevir-store/src/elzevir.rs` `ImportRegistrations` arm | `staff_import/registration.rs::joint_catalog_rolls_back_on_second_item_then_links_authority_and_replays` (C4) | before shallow history | IV |
| 67 | §10.7 Persist identity, recipe versions, decisions, durable outcomes | identities and checkpoints in SQLite; recipe and receipt only in the private batch directory (`Batches::clean` removes it) | n/a | n/a | PI |
| 68 | §10.8 Cancellation, resume, no concurrent incompatible runs | `import_batches` lock; `State::Confirming` | `import_batch.rs::concurrent_confirmation_can_submit_the_batch_only_once`, `::interruption_refuses_replay_until_explicit_cleanup` (C4) | before shallow history | IV |
| 69 | §10.9 Reindex through the official mechanism; audit without sensitive material | `writer.rs::apply_one`; `catalog::reindex`; authority and availability triggers | none targets audit payload content | n/a | INV (CLI catalog actor null, note 3; part B finding B-01) |
| 70 | §10 Ingestion security: limits, traversal, symlinks, bombs, XML entities, fuzzing | `containers/*`, `import_batches::open_path` | `import_containers.rs::refuses_traversal_aliases_special_members_and_a_third_container`, `::refuses_coordinate_and_repeat_amplification_and_dtd_before_decoding` (C2); `import_batch.rs::staging_and_batch_access_refuse_symlinks` (C4) | before shallow history | IV (fuzz targets not run) |
| 71 | §11.1.1 Choose file, several files or folder; progress and cancel | `stage`, `stage-set`; no folder input | `staff_import.rs::staff_source_sets_require_current_permissions_and_complete_uploads` (C4) | #307 (docs) | PI |
| 72 | §11.1.2 "What we found": format, system, evidence, three selectable areas; zero vs absent vs undecoded vs unselected | per-class routes `/equipe/importar/{classe}`; inspection page | `staff_import.rs::inspected_source_is_private_scoped_and_identical_in_cli_and_staff` (C4) | before shallow history | PI: no automatic three-area summary |
| 73 | §11.1.3 Map and review with suggested profile or heuristic map | Staff inspection (read-only suggestions); `import_sheets.rs` column form (executable) | `staff_import.rs::staff_import_maps_custom_spreadsheet_columns_by_form` (C4) | #1006, #1009 | PI: suggestions and executable mapping are separate screens |
| 74 | §11.1.4 Non-destructive cleaning rules (MarcEdit-like, tabular) | `import_rules.rs`, `edits::Change` | `staff_import.rs::staff_import_rules_form_edits_the_saved_recipe` (C4) | before shallow history | PI: MARC rules only |
| 75 | §11.1.5 Simulate: counts by type and action, PII masked | `independent::Review`, `BatchPreview` | `staff_import/registration.rs::patron_review_commits_on_staff_and_replays_offline_with_private_counts` (C4) | before shallow history | IV |
| 76 | §11.1.6, §11.1.7 Confirm with impact; import valid units only; progress; final report | receipts, pages | `staff_import/selection.rs::relational_null_barcodes_require_consent_and_keep_separate_native_identities` (C4) | before shallow history | PI: no per-phase progress |
| 77 | §13 Phase 0 exit (study, baseline, holdout strategy) | `docs/evidence/import-v4/README.md` | `docs/evidence/import-v4/verify.py` (not run) | #304 (docs) | INV: holdout strategy written, not executed |
| 78 | §13 Phase 1 exit (all eligible sources recognized or diagnosed; counts; no SQL executed; limits) | rows 19 to 28 | C2, C4 | #305, #307, #308 (docs) | PI: PGDMP, ISIS and Biblioteca Fácil only studied outside the product |
| 79 | §13 Phase 2 exit (three isolated flows in CLI and Staff; reimport; transactional confirmation) | rows 3 to 5 | `staff_import/registration.rs::combined_registration_rolls_back_both_classes_and_replays_across_staff_and_cli` (C4) | before shallow history | IV |
| 80 | §13 Phase 3 exit (one dump with three classes, seven combinations, real Koha counts, loans, interruption) | `RegisterSelected`, movements | `staff_import/combined_oracle.rs::seven_selections_and_complementary_circulation`, `staff_import/selection.rs::seven_native_selections_from_one_mariadb_dump_keep_registrations_private_and_replay` (C4) | before shallow history | PI: full-size Koha tests are `#[ignore]` and were not run |
| 81 | §13 Phase 4 exit (never-seen source, explainable candidates, import after approval, holdout metrics) | 4a to 4h readers (candidates) | C1, C4 inspection tests | #998, #999, #1003, #1006, #1009 | PI: candidates only; no inferred plan → recipe → write chain; no holdout |
| 82 | §13 Phase 5 exit (binary decoders with oracle, advanced review editor) | none | none | n/a | A |
| 83 | §13 Phase 6 exit (optional AI, pilot, performance report) | none in the import tool | none | n/a | A |
| 84 | §11.2 Optional AI suggestions behind a port | none (`grep` finds no AI use under `import/`) | none | n/a | A |
| 85 | §14 Full dump with three classes and reference tables, classes discovered automatically | as row 6 | as row 6 | n/a | PI |
| 86 | §14 Dump with bib, holdings and authorities, or multi-file container, classed per record | as rows 21 and 45 | as rows 21 and 45 | n/a | PI |
| 87 | §14 Unknown labeled schema in holdout, import after approval without exclusive profile | none | none | n/a | A |
| 88 | §14 Known source with profile disabled or altered schema | explicit recipe vs `folio-v1`; 4f drift detection | `import_batch.rs::explicit_recipe_replays_by_content_and_refuses_changed_or_ambiguous_sources` (C4); `import_roles.rs::a_junction_plan_survives_new_values_and_order_but_never_swaps_roles` (C1) | #1003 | PI (read-only) |
| 89 | §14 Operator recipe for an unknown source executed, exported without PII, reused without recompiling | explicit plans (notes item 2) | `import_batch.rs::positional_toml_prepares_a_sheet_and_refuses_duplicate_barcodes_in_a_new_batch` (C4) | before shallow history | PI: flat tables and explicit plans only |
| 90 | §14 Misleading columns, coincident IDs, N:N, missing FKs: no destructive link | `evidence/keys/*` | `import_keys.rs::competitors_across_and_within_members_veto_every_choice` (C1) | #998, #999 | IV (inspection only) |
| 91 | §14 Same identifier in two origins and types stays distinct | origin-qualified identities | store `import_authorities.rs::explicit_local_keys_reconcile_work_positions_only_in_the_selected_origin` (C3) | before shallow history | IV |
| 92 | §14 Excel zeros, ambiguous dates, sheets without header | `containers/book.rs` (saved values); `sheet::CellReason::NoHeader` refuses | `import_containers.rs::recognizes_xlsx_and_ods_by_structure_and_reads_saved_values` (C2) | before shallow history | PI: no header-less mode, no date-convention choice |
| 93 | §14 AI unavailable: deterministic flow complete | no AI dependency in import | n/a | n/a | INV (trivially; AI absent) |
| 94 | §14 Same recipe and source in CLI and Staff give the same counts and state | `import_service::execute` | `staff_import.rs::key_evidence_in_cli_and_staff_uses_every_verified_member`, `::postgres_inventory_agrees_with_cli_and_cannot_confirm_a_stale_report` (C4) | before shallow history | IV |
| 95 | §14.2 Scale: 1k, 100k, 1M rows; write, index, resume measured | inventory measurements in the evidence README only | none run | n/a | PI: write path not measured |

Count by state (95 rows): implemented and verified 40, implemented, not
verified here 4, partially implemented 41, documented but absent 2, absent 8.
Several IV rows are qualified in the cell (for example "inspection only" or
"one profile"): the test proves the stated behavior, not the wider goal.

## Documentation vs code

1. **Doc 03 track table is out of date and records only one approval.**
   `docs/architecture/03-reconstruction-strategy.md` "Universal import v4
   track" marks only increment 1a as approved and has no row for phases 4a to
   4h, although 1b through 4h are merged. `CLAUDE.md` says each phase starts
   after Paulo approves it in doc 03. Either the approvals live elsewhere or
   doc 03 needs the missing rows.
2. **Doc 03 Phase 4 says "declarative recipe and conservative inference in
   the same runner".** The code has inference only in read-only readers.
   The executable recipes (`sheet::Profile`, explicit class plans) are a
   different runner, and nothing converts an inferred plan into one.
3. **Specs are accurate about the read-only boundary.**
   `structural-inventory.md` 4a, 4c, 4d, 4e, 4f and 4g each state that no
   mapping, write or approval follows. This matches the code (notes item 1).
   The gap is that no spec yet describes the bridge the master prompt §13
   Phase 4 exit requires.
4. **The evidence README stops before phase 4.** Its delivery sections end at
   "MariaDB catalog dependency review". Phases 4a to 4h have commands in
   `structural-inventory.md` but no evidence section, measurements or
   Chromium check in the README.
5. **The evidence README's corpus table is stale in places.** The fictional
   patron CSV row says "Patron support in universal import remains open", and
   the Koha row says the universal import "recognizes and rejects the full
   backup". Later sections of the same README and the code show patron
   registration (`ImportPatrons`) and the MariaDB mixed workflow that reads
   the Koha snapshot. The table should say which revision it describes.
6. **The evidence README cites a path that does not exist.** "Code, gaps and
   traceability" names `import/koha_sql/{lexer,parser,assemble}`. The files
   are `import/koha_sql/{mod,database,parser,assemble}.rs` and the lexer is
   `import/sql_lexer.rs`.
7. **cross-source-relationships.md** says evaluation "leaves the BIBFRAME
   catalog for the projection stage". No projection stage exists for FOLIO
   JSON or JSONL. FOLIO is preview-only in the product (master prompt §13
   Phase 4 lists FOLIO qualification).
8. **universal-import-v4.md "Evidence, plan, and staging" item 4** says
   "Use the same deterministic staging in CLI and Staff". True for staging.
   Item 5 says the writer "writes identity, pending reindex effects, and a
   durable outcome together with the unit". Reindexing holds (notes item 4),
   but recipes and receipts are deleted with the batch (row 67).
9. **Spec and test agree on a narrower vocabulary than the evidence.** The
   4h section says "Executable sheet profiles ... remain unchanged", and the
   test asserts ISSN and DOI are not sheet targets. A field plan can
   therefore be "checked" for destinations that no executable recipe accepts.
10. **Reverse case (code ahead of docs).** Joint catalog paging with
    `Checkpoint` and the relational COPY catalog
    (`relational_copy_catalog_pages_resume_after_restart_and_rollback`) are
    covered by tests and by the spec section "Resuming a large relational
    catalog", but not by any doc 03 row or README evidence section.
**Answer to the central question.** Confirmed: phases 4a to 4h are
read-only, and no inferred or reviewed 4a to 4h plan reaches a writer. Refined:
sources without a dedicated Rust profile can still be written, but only
through hand-written explicit plans (flat sheet profile, patron, authority,
movement and relational-with-MARCXML mappings). So the master prompt §13
Phase 4 exit (a never-seen source importable after approving the proposed
candidates) is not met. For normalized non-MARC SQL or JSON catalogs there
is no write path at all.

## Commands run

All from `/home/user/elzevir`, offline, against the existing `target/`. No
`#[ignore]` test was run. No network, oracle or Koha snapshot was used.

| ID | Command | Result |
|---|---|---|
| C1 | `cargo test --locked --offline -p elzevir-app --test import_evidence --test import_fields --test import_keys --test import_roles --test import_relations` | passed: 14, 5, 12, 9 and 7 tests (47), 0 failed |
| C2 | `cargo test --locked --offline -p elzevir-app --test import_authorities --test import_patrons --test import_mixed --test import_movements --test import_detection --test import_containers --test import_postgres --test import_table --test source_inspection --test import_koha_sql --test import_copy_xml --test import_mariadb_authorities` | passed: 7, 8, 8, 9, 7, 6, 6, 5, 7, 8, 5 and 3 tests (79), 0 failed |
| C3 | `cargo test --locked --offline -p elzevir-store --test import_authorities --test import_patrons --test matching --test import_preview --test import_native_sheet --test import` | passed: 6, 1, 12, 18, 6 and 6 tests (49), 0 failed |
| C4 | `cargo test --locked --offline -p elzevir --test import_batch --test staff_import --test import_preview --test import_detection` | passed: import_batch 23, import_detection 4, import_preview 3, staff_import 40 with 5 ignored (70 passed), 0 failed |

Not run: `cargo fmt`, `clippy`, `cargo deny`, `cargo xtask ci`, fuzz targets,
`docs/evidence/import-v4/verify.py`, the five ignored full-size Koha tests
(`selection::catalog_dependency_review_counts_all_external_items_in_the_koha_snapshot`,
`selection::catalog_pages_report_the_missing_barcode_in_the_full_koha_snapshot`,
`selection::cutover::full_catalog_cutover`,
`selection::cutover::full_catalog_authorities_after_independent_import`,
`selection::reviewed_mariadb_authority_from_the_full_koha_snapshot`), and any
browser test.
