# Universal import audit, part B: findings

Base: commit `8c5288f2` ("docs(handoff): remove the phase 4h handoff
files", PR #1015), 2026-12-16. Part A (PR #1018) was written against
`d7cd6d7b` plus PR #1015; the code paths cited here were reread on
`8c5288f2`.

## Method

- Read `CLAUDE.md`, Part A (PR #1018) and the earlier identifier
  probe. Every Part A claim used here was rechecked in the code; one Part A
  claim turned out to be wrong (see "Leads checked without a finding").
- Traced each lead from the CLI (`crates/elzevir/src/import_batch_cli.rs`)
  and Staff (`crates/elzevir-web/src/importing/`) through
  `crates/elzevir/src/import_service/` and `crates/elzevir/src/import_batches/`
  to `elzevir-app` and the writer in `elzevir-store`.
- Reproduced behaviour with temporary integration tests, all deleted before
  finishing (`git status --short` was empty afterwards):
  `crates/elzevir/tests/audit_probe_tmp.rs` (CLI processes against a
  temporary data directory), `crates/elzevir-app/tests/audit_probe_tmp.rs`
  (public `elzevir_app` and `elzevir_domain` functions, key inference at
  scale) and a copy of the identifier probe (kept outside the repository) with one added test. All
  fixtures were synthetic (`example.invalid` addresses, "Fictional Reader"
  names, generated numbers). No sample file under `samples-import-tool/` was
  opened, no `#[ignore]` test was run, and neither the network nor the Koha
  oracle was used.
- Severity scale used here:
  - **P0**: data loss or corruption, or a privacy breach, reachable now.
  - **P1**: an integrity, accountability or authorization failure reachable
    now, without data loss or disclosure to an unauthorized person.
  - **P2**: wrong or misleading behaviour, a policy deviation, or a
    capability failure that has a workaround and causes no direct damage.
  - **P3**: duplication, cosmetic or documentation issues.
- Status: **confirmed** means reproduced by a test or command whose result
  is quoted; **suspected** means code reading only. Mixed cases say which
  part is which.

## Summary table

| ID | Severity | Title | Status |
|---|---|---|---|
| B-01 | P1 | CLI catalog batch confirmation writes with no actor and skips the staff permission check | confirmed |
| B-02 | P2 | A 979-0 ISMN passes the domain ISBN rule, so the form, sheet import, matching, desk scan and inference accept it as an ISBN | confirmed |
| B-03 | P2 | The CLI does not apply the mixed-source access policy to source sets (stage, inspect, keys) | confirmed |
| B-04 | P2 | A catalog batch can stage a SQL dump that holds patron tables, for staff with cataloguing permission only | confirmed (CLI), suspected (Staff) |
| B-05 | P2 | Staged originals have no retention limit, and one operator's batches exhaust a quota shared by all operators | confirmed (quota), suspected (no expiry) |
| B-06 | P2 | "Preserve" in the 4g field review promises a durable original that does not exist | suspected |
| B-07 | P2 | Key and junction inference refuses realistic table sizes (100k rows, 5 columns) | confirmed (measured) |
| B-08 | P3 | ISSN and DOI are offered and "checked" in the field review but no executable recipe accepts them | confirmed |
| B-09 | P3 | Header aliases are defined twice with different normalization | confirmed |
| B-10 | P3 | ISBN and ISSN recognition rules are repeated in six places and disagree | confirmed |
| B-11 | P3 | Inspection and field review read UTF-8 only; the sheet write path also reads Latin-1 | confirmed |
| B-12 | P3 | A header label plus one chance checksum makes a "likely" identifier column | confirmed (measured) |

Counts: P0 0, P1 1, P2 6, P3 5.

## Findings

### B-01 (P1) CLI catalog batch confirmation writes with no actor and skips the staff permission check

- **Where:** `crates/elzevir/src/import_service/mod.rs::confirm`
  (`let (store, actor) = if let Some((imports, actor)) = live { ... } else { ...; (&local.store, None) }`,
  then `None => input.submit(store, &options)`);
  `crates/elzevir-store/src/writer.rs::apply_one` (stores `actor` as given);
  `crates/elzevir-store/src/staff_profiles.rs::check_actor`
  (`let Some(actor) = tx.actor() else { return Ok(()); };`).
- **Scenario (confirmed):**
  1. Temporary test `cli_catalog_confirmation_actor`: CLI `import stage`,
     `preview`, `confirm` with `--operator 7` on one synthetic MARC record.
     Result: receipt `"stored":1`; `audit_log` holds one row
     `kind=catalog.add_record actor_is_null=true`.
  2. Temporary test `cli_catalog_confirmation_by_disabled_operator_without_cataloguing`:
     a staff account 7 with only `staff_interface`, listed in
     `disabled_staff`, runs the same three CLI steps. Result: confirm
     succeeds (`"stored":1`) and `audit_log` has one `catalog.add_record`
     row with a null actor.
- **Impact:** CLI catalog imports cannot be attributed although
  `--operator` is mandatory, and the permission and disabled-account checks
  that every Staff write and every CLI registration, authority and movement
  import go through (`registration.rs` and `movements.rs` pass the operator
  as actor to `submit_as`) do not run. A disabled or non-cataloguing operator
  id can write catalog records from the CLI. The CLI user already has file
  access to the data directory, which limits the blast radius, but the audit
  trail is wrong and the two interfaces enforce different rules (master
  prompt §4.1, spec "The CLI enforces the same personal data access policy").
- **Proposed fix (binary service layer, `crates/elzevir/src/import_service`):**
  pass `operator` into `confirm` and always submit through
  `store.import_as(StaffId(operator))`, as `registration::run` does. Decide
  and specify whether a CLI operator must be an existing, active staff account
  (today `Batches::open` only checks `operator != 0`). Add a CLI test that
  reads `audit_log.actor` after a catalog batch confirmation and one that a
  disabled operator is refused.

### B-02 (P2) A 979-0 ISMN passes the domain ISBN rule

- **Where:** `crates/elzevir-domain/src/catalog.rs::isbn13` (13-digit branch
  accepts any `979` prefix); wrapped by
  `crates/elzevir-domain/src/capture.rs::capture_isbn`.
- **Affected callers (from `grep` of `isbn13` and `capture_isbn`):**
  - Cataloguing form and edit command:
    `crates/elzevir-app/src/editing.rs::{is_isbn, check_isbn, normalize_identifier}`,
    used by `crates/elzevir-web/src/editing.rs::check_isbn_field`
    (`/equipe/acervo/isbn`).
  - Spreadsheet catalog import: `import/sheet.rs::Draft::finish` →
    `creating::new_record` → `validate_instance_changes` →
    `normalize_identifier`.
  - Matching by ISBN: `crates/elzevir-app/src/matching.rs::identifier_key`
    (`MatchRule::Isbn`); duplicate check `duplicates.rs::isbn_keys`;
    `suggestion_catalog.rs`.
  - Desk and listing scan: `listing.rs::scanned_isbn`.
  - AI capture validation: `crates/elzevir-ai/src/lib.rs` (`isbn13(&text)`);
    capture review and lookup (`capture_lookup.rs`, `capture_matches.rs`,
    `capture_review.rs`).
  - Import inference: `import/identifiers.rs::Scheme::recognize` (via
    `capture_isbn`) and the 4g field review (`DescriptionMapping::accepts`).
  - MARC import does not validate 020 at all
    (`marc_mapping/instance.rs::identifiers` maps `020` to `Isbn`), but its
    matching key goes through `identifier_key` above.
  - Only `cover_lookup/mod.rs::normalized_isbn` excludes the prefix, with the
    comment "979-0 is an ISMN, a music number, which Koha does not take as an
    ISBN".
- **Scenario (confirmed):** temporary test `ismn_callers` with
  `979-0-060-11561-5`:
  `editing::check_isbn` → `Valid { isbn13: "9790060115615", .. }`;
  `matching::identifier_key(Isbn, ..)` → `Some(MatchKey { rule: Isbn, .. })`;
  `listing::scanned_isbn("9790060115615")` → `Some(..)`;
  `cover_lookup::normalized_isbn` → `None`. Rerun of the earlier probe: an
  unlabeled CSV column with three distinct ISMNs is assessed `"likely"`
  `Instance.catalog.isbn`; the same ISMN repeated three times stays
  `"ambiguous"`.
- **Impact:** a printed-music number typed or mapped as an ISBN is stored as
  an ISBN and exported in MARC `020` instead of `024` with first indicator
  `2` (`marc_mapping/export/mod.rs::identifier_field`), and inference
  proposes ISMN columns as ISBN. Nothing is lost, but the identifier type is
  wrong, and the codebase holds two answers to the same question.
- **Proposed fix (domain):** make `isbn13` return `None` for `9790`, keep
  `isbn10` unchanged, drop the special case in `normalized_isbn`, and add a
  domain unit test. In the app, the ISBN field check can then tell the
  cataloguer that the value looks like an ISMN. Side effects to handle in the
  same PR: `crates/elzevir-store/tests/items.rs` scans `9790000000001` as an
  unknown ISBN; stored `Isbn` identifiers that start with `9790` would fail
  validation on their next edit and change matching key form
  (`normalized_identifier` fallback). A read-only report of such stored
  values should precede the change.

### B-03 (P2) The CLI does not apply the mixed-source access policy to source sets

- **Where:** `crates/elzevir/src/import_batch_cli.rs` calls
  `import_service::execute(&owner.data_dir, owner.operator, None, true, command)`
  (`mixed_access = true`); `import_service::execute` checks
  `elzevir_store::can_review_mixed_import` only for `MixedReview`,
  `RegisterBoth`, `Movements` and mixed-source `Register`;
  `import_service::load_for_access` uses `mixed_access` for everything else.
  `crates/elzevir-store/src/elzevir.rs::mixed_permissions` does not consult
  `disabled_staff` (code reading).
- **Scenario (confirmed):** temporary test
  `cli_source_set_inspection_without_patron_permission`. Operator 9 (no staff
  account in the data directory) runs `import stage-set` with two synthetic
  CSV members (fictional card numbers, names and `example.invalid`
  addresses), then `import inspect ... --reader columns-csv` and
  `--reader keys-csv`. Result: stage-set succeeds; both inspections succeed
  (2120 and 2684 bytes of JSON report).
- **Impact:** Staff hides source sets and inspection from anyone without
  cataloguing, patrons and circulation (`StaffIdentity::can_inventory_sources`,
  covered by `staff_source_sets_require_current_permissions_and_complete_uploads`),
  but the CLI does not, contrary to `universal-import-v4.md` ("The CLI
  enforces the same personal data access policy and uses the same
  application port"). The reports are aggregate and value-free, and the CLI
  user staged the files, so this is a policy deviation rather than a
  disclosure.
- **Proposed fix (binary service layer):** for the CLI, compute
  `mixed_access` from `can_review_mixed_import` instead of `true`, and make
  `mixed_permissions` refuse disabled accounts (store). Add CLI tests that
  mirror the Staff permission test.

### B-04 (P2) A catalog batch can stage a SQL dump that holds patron tables

- **Where:** `crates/elzevir-app/src/import_detection/sql.rs::Inventory`
  (full backup only when all five of `biblio_metadata`, `items`, `borrowers`,
  `issues`, `systempreferences` are declared);
  `import/koha_sql/mod.rs::CatalogTarget::table` (refuses only
  `KohaFullBackup`, ignores other tables);
  `crates/elzevir-web/src/importing/mod.rs::ImportSession::from_request_parts`
  (catalog routes require `Permission::Cataloguing` only) and `upload`.
- **Scenario:** confirmed for the CLI by the existing test
  `crates/elzevir/tests/import_batch.rs::partial_koha_sql_uses_preview_revision_and_the_same_iso_writer`
  (rerun, passed): a dump with an `INSERT INTO borrower_attributes` row and a
  `biblio_metadata` row is staged with `stage --koha-sql`, previewed, edited
  and confirmed as a catalog batch; the private value never appears in output.
  By code reading, a dump that declares `borrowers` and `issues` but not
  `systempreferences` is also a "partial" catalog dump, and Staff accepts the
  upload from a cataloguing-only account (suspected; not run in Staff).
- **Impact:** the batch directory then holds patron rows under an account
  that may lack patron permission, for as long as the batch exists (see
  B-05). The spec says "Restrict mixed originals and staging to staff
  authorized for the classes present, even for a bibliographic-only
  preview." Values are not shown, so there is no disclosure through the UI.
- **Proposed fix (app and binary service):** have the SQL inventory report
  any declared non-catalog table (not only the five marker tables), and have
  the service refuse to stage such a dump as a catalog batch unless the
  operator can inventory sources, pointing the user to a source set instead.

### B-05 (P2) Staged originals have no retention limit, and the batch quota is shared by all operators

- **Where:** `crates/elzevir/src/import_batches/mod.rs` (`MAX_STAGED_BATCHES = 10`,
  `usage` counts every entry of the shared `imports` directory; batches of
  another operator are invisible, line 347 comment "another operator's batch
  is not visible"); `Batches::clean` is called only from
  `import_service::cancel` and the end of `import_service::confirm`.
- **Scenario:** confirmed quota part with temporary test
  `batch_limit_is_shared_across_operators`: operator 1 stages 10 synthetic
  MARC batches; operator 2's `stage` then fails with
  `import batch count limit exceeded`. Code reading (suspected): no scheduler,
  job or command outside `import_service` removes batches (`grep` for
  `import_batches` and `"imports"` in `crates/elzevir/src`), so a source set,
  which can never be confirmed ("source sets are inventory only"), lives
  until its owner cancels it.
- **Impact:** originals that may contain patron data stay on disk
  indefinitely, although the spec requires a retention period and tests of
  "retention, expiration, directory permissions, recovery, and disposal
  before using a library's copy". One operator's abandoned batches block
  imports for every other operator, who cannot see or cancel them.
- **Proposed fix (binary layer, `import_batches`):** specify and enforce a
  retention period per batch kind, give an administrator a listing and
  cleanup command, and make the quota per operator or reserve capacity per
  operator.

### B-06 (P2) "Preserve" in the 4g field review promises a durable original that does not exist

- **Where:** `import/inspection/fields.rs::Review::observe` (counts
  `preserved_cells`); `import/sheet.rs::DescriptionMapping::compile` maps
  `preserve` to `Target::Ignore`; messages `import-fields-help` ("keep the
  column only in the private original"), `import-fields-keep`,
  `import-fields-preserved`; `import-cancel-copy` ("Canceling removes the
  original file and saved edits").
- **Lifecycle (code reading, suspected):** the field plan is never consumed
  by a writer (`grep` finds `preserve` only in `fields.rs`, `sheet.rs`, the
  Staff view and Fluent). The "private original" is the source set member in
  the batch directory. It is removed only by an explicit cancel; nothing
  expires (B-05). The cancel warning does not mention preserved columns.
  For an executable spreadsheet import, the confirmed batch is cleaned and
  `sheet::PreparedTable` carries no copy of the source row (unlike MARC,
  whose original is kept in `original_records`), so an `ignore`d column is
  not kept anywhere after confirmation.
- **Impact:** today nothing marked `preserve` is lost automatically, because
  nothing is written and nothing expires. But the wording tells the operator
  the column is retained, while the only copy disappears on cancel, and any
  future retention limit (B-05) or bridge to a write path would silently
  drop it. Minor: `preserved_cells` counts whitespace-only cells, while the
  rest of the review treats them as blank (`!value.is_empty()` versus
  `trim()`).
- **Proposed fix (web and app):** until a durable store exists, reword
  "preserve" as "leave unmapped" and say that the column is discarded when
  the batch is cancelled; warn on cancel when the last field plan had
  preserved columns. When a write path is built, persist preserved cells with
  the record's import provenance, and specify it.

### B-07 (P2) Key and junction inference refuses realistic table sizes

- **Where:** `import/evidence/keys/mod.rs::index` (inline caps
  `entries > 400_000 || bytes > 48 * 1024 * 1024` distinct entries per
  member), `MAX_LOOKUPS = 4_000_000`; `keys/composite.rs` (`MAX_CELLS =
  2_000_000`, `MAX_BYTES` 48 MiB over all members, all rows held in memory in
  `Budget::table`); `keys/roles.rs::inspect`.
- **Scenario (confirmed, measured):** temporary tests in the unoptimized
  test profile, two synthetic tables (child with item id, parent id,
  barcode; parent with id, title, 13-digit code; "5 columns" adds two unique
  text columns to each). Peak RSS is the growth of `VmHWM` after resetting it
  through `/proc/self/clear_refs`, so it excludes the generated fixture.

  | Reader | Rows per table | Columns | Time | Peak RSS growth | Result |
  |---|---|---|---|---|---|
  | keys | 10,000 | 5 | 216 ms | 9 MiB | 25 pairs |
  | composite | 10,000 | 5 | 631 ms | 8 MiB | 25 pairs, 0 paths |
  | keys | 100,000 | 3 | 1,345 ms | 50 MiB | 9 pairs |
  | composite | 100,000 | 3 | 2,894 ms | 56 MiB | 9 pairs, 0 paths |
  | roles | 100,000 | 3 | 3,250 ms | 56 MiB | 9 pairs, 0 junctions |
  | keys | 100,000 | 5 | 637 ms | 36 MiB | refused: "key comparison budget exceeded" |
  | composite | 100,000 | 5 | 5,978 ms | 77 MiB | refused: "key comparison budget exceeded" |

  The keys refusal follows from the per-member cap: about 100k + 63k + 3 ×
  100k distinct values in the child exceed 400,000. The error does not say
  which budget stopped the composite run.
- **Impact:** inference is read-only, so the failure is safe, but a
  catalog-sized table with five mostly unique columns gets no key evidence at
  all, which is below the master prompt §14.2 target of 100k and 1M rows.
  Time and memory are not the limit at 100k; the fixed caps are.
- **Proposed fix (app, `evidence/keys`):** skip or sample columns that cannot
  be keys (for example columns whose distinct count already equals the row
  count on the child side are only parent candidates), cap per column rather
  than per member, report which budget was hit, and record measurements at
  100k and 1M rows in the evidence README. Name the inline numbers as
  constants.

### B-08 (P3) ISSN and DOI are offered and "checked" in the field review but no executable recipe accepts them

- **Where:** `import/sheet.rs::description_targets` (adds
  `Scheme::Issn`, `Scheme::Doi`) versus `sheet::mapping_targets` (ISBN only);
  `crates/elzevir-web/src/importing/inspection.rs` offers
  `description_targets()`; message `import-fields-help` ("an identifier
  (ISBN, ISSN or DOI)").
- **Scenario (confirmed):** the existing test
  `crates/elzevir-app/tests/import_fields.rs::native_serial_and_doi_choices_rehearse_every_row_without_widening_sheet_profiles`
  (suite passed, 5 tests) asserts that the two targets rehearse but are not
  executable sheet targets.
- **Impact:** a field plan can end in status `checked` for destinations
  that the only executable table recipe cannot express (an ISSN can still be
  written through the generated-model column `Instance.identifiedBy` as JSON).
  The operator learns this only when building a sheet profile.
- **Proposed fix (app and web):** either add ISSN and DOI to
  `mapping_targets` with the same recognition, or mark such plans as
  "checked, not executable" in the review status and help text.

### B-09 (P3) Header aliases are defined twice with different normalization

- **Where:** `import/sheet.rs::suggested_target` (exact lowercase match
  against `crates/elzevir-app/data/import-header-aliases.tsv`, used by the
  Staff sheet form `crates/elzevir-web/src/import_sheets.rs` and CLI
  `mapping_help`) versus `import/evidence/mod.rs::header_target` (strips
  accents and punctuation, adds hard-coded `issn`, `doi`, `titre`,
  `code barres`, `code a barres`, `edicion`, then calls
  `suggested_target`).
- **Scenario (confirmed):** temporary test `alias_divergence`:

  | Header | `suggested_target` (sheet form) | inspection `header_target` |
  |---|---|---|
  | `Código de Barras:` | none | `Item.catalog.barcode` |
  | `Título.` | none | `Work.title` |
  | `Edición` | none | `Instance.editionStatement` |
  | `ISSN` | none | `Instance.catalog.issn` |
  | `ISBN-13` | none | none |
  | `CODIGO DE BARRAS`, `Tombo`, `isbn ` | same in both | same in both |

- **Impact:** the inspection page suggests a destination that the sheet
  mapping form for the same file does not prefill.
- **Proposed fix (app):** one alias function and one normalization in one
  module; keep every alias in the TSV with a column that marks
  inspection-only hints.

### B-10 (P3) ISBN and ISSN recognition rules are repeated and disagree

- **Where:** ISBN: `elzevir-domain::catalog::isbn13` (ignores any non-digit
  character), `capture::capture_isbn` (digits, `X`, space, hyphen),
  `elzevir-app::editing::is_isbn` (compact, `X` only last),
  `listing::scanned_isbn`, `cover_lookup::normalized_isbn` (excludes 979-0),
  `import/identifiers.rs::Scheme::recognize` (length gates). ISSN:
  `editing::is_issn`, `import/identifiers.rs::issn` (adds a leading-digit
  rule and refuses `00000000`), `search::normalized_identifier`.
- **Scenario (confirmed):** temporary test `placeholder_issn`: a column of
  `0000-0000` gets `valid_issns: 0` from inference, while
  `editing::validate_instance_changes` accepts the same ISSN (`Ok`), so the
  cataloguing form and any write path store it. The same test showed
  `isbn13("Tel 0306406152 ramal")` returns `Some("9780306406157")`; only
  callers that pre-filter characters (`capture_isbn`, `is_isbn`,
  `scanned_isbn`) avoid that, while `matching::identifier_key` and
  `duplicates::isbn_keys` call `isbn13` on raw stored values.
- **Impact:** the 4g rehearsal and the writer disagree on placeholder
  ISSNs, and ISMN handling (B-02) exists in one of six places.
- **Proposed fix (domain):** one ISBN and one ISSN parser in
  `elzevir-domain` with explicit modes (whole value versus Koha-style
  normalization of a 020 subfield), used by every caller listed.

### B-11 (P3) Inspection and field review read UTF-8 only

- **Where:** `import/inspection/mod.rs::read` and `read_set`,
  `import/inspection/fields.rs::inspect` (`TableReader::new(.., Encoding::Utf8)`;
  the plan binding has no encoding) versus `import/sheet.rs` and
  `import_service` (`settings.encoding`, Latin-1 selectable).
- **Scenario (confirmed):** temporary test `latin1_inspection` with a
  two-line Latin-1 CSV: `inspection::read(.., columns-csv)` →
  `Err("cannot read row 1")`.
- **Impact:** a Latin-1 spreadsheet export can be imported with an explicit
  sheet profile but cannot be inspected or field-reviewed first, which is the
  case where help is most needed.
- **Proposed fix (app):** carry the encoding in the inspection reader and
  bind it in the field plan digest.

### B-12 (P3) A header label plus one chance checksum makes a "likely" identifier column

- **Where:** `import/evidence/identifiers.rs::Column::{corroborated, assess}`:
  a header that names the destination corroborates on its own; `Likely`
  then needs only `matches == filled` and `filled * 2 >= rows`.
- **Scenario (confirmed, measured):** added test in the copied probe, 1,000
  random columns each: header `isbn` with random 10-digit values is
  `"likely"` in 82/1000 columns with 1 row and 11/1000 with 2 rows; header
  `issn` with random 8-digit values in 82/1000 and 8/1000. With 3 or more
  rows, and without a header, the earlier probe found 0/200.
- **Impact:** small tables (one or two rows) get a "likely" proposal from a
  label and one check digit. It still needs approval and nothing writes it.
- **Proposed fix (app):** require `MIN_EXAMPLES` checksum-valid cells even
  when the header corroborates, and document the rule in
  `structural-inventory.md`.

### Leads checked without a finding

- **Reindex after patron, authority and movement imports (lead 3).** No
  stale search found. Part A note 4 and its "Documentation vs code" item 8
  should be corrected:
  - Patron search is a live SQL query
    (`crates/elzevir-store/src/patron_desk.rs::search`); there is no patron
    search index.
  - Authority import: `ElzevirHandler::apply`
    (`crates/elzevir-store/src/elzevir.rs`) calls
    `authority_index::announce` after every command, which turns rows
    recorded by the triggers in `authority_index.sql` (agents, subjects,
    variants, contributions) into `REINDEX_AUTHORITY` effects. Linked
    occurrences go through `authority_occurrences::apply`, which bumps
    `works.row_version` and calls `catalog::record_changed` (Instance
    `row_version` and `REINDEX_INSTANCE`) for every Instance of the Work.
  - Movement import inserts into `loans`; the `availability_loan_added`
    trigger plus `availability::announce` reindex the Instance.
- **Circular reinforcement (lead 9).** None found. In 4b, `competing` and
  record `conflict` only veto; corroboration uses the same column's header
  and values. In 4c to 4e, `Pair::assess` uses alternatives only to veto,
  `composite::Search::paths` requires both edges to be independently
  `Candidate` and does not upgrade them, and `roles::inspect` only examines
  pairs of existing candidates. The nearest weakness is B-12 (two weak
  signals from one column, not one column feeding another).
- **CSV dialects.** All delimited readers go through
  `import/table.rs::TableReader` (sheet, patron, authority table, movements,
  inspection, Koha patron sheet). `relations/rows.rs` reads a different
  format (JSONL or a TSV id plus JSON envelope) by design, and PostgreSQL
  COPY has its own lexer. No duplicate CSV parser.
- **Staff route permissions (lead 7).** Every Staff import route requires
  `Cataloguing` (or `Patrons` under `/equipe/importar/leitores`); source sets,
  inspection, relations, mixed review, combined registration and movements
  additionally require `can_inventory_sources` through `load_for_access` or
  `can_review_mixed_import`. Batches are visible only to their owner. No path
  was found that shows patron values or counts to a cataloguing-only Staff
  user; the deviations are in the CLI (B-03) and at staging (B-04).
- **Preview versus confirmation of catalog batches (lead 6).** `confirm`
  re-runs `prepare` and compares `preview_sha256` and the issue list before
  writing; the 4g rehearsal builds rows with the same `sheet::Draft` as the
  writer. No validation that the preview applies and the write skips was
  found, apart from B-08 and B-10.

## Not investigated

- Fuzz targets, `#[ignore]` tests, the full Koha snapshot, Chromium checks
  of the Staff pages, and anything that needs the oracle.
- Staff-side reproduction of B-04 and B-06 (code reading only).
- Whether backups or the update and restore journals copy the `imports`
  directory (only `backup_archive.rs` was skimmed; no reference to
  `imports` was found).
- Scale of the 4b column evidence, 1c relations preview, mixed review,
  combined registrations and the catalog writer; key inference at 1M rows;
  optimized (`--release`) timings.
- Koha's own ISBN behaviour for 979-0 (the `reference/koha` submodule is not
  checked out); B-02 relies on the repository's own statement in
  `cover_lookup`.
- What `elzevir import list` prints for another operator (the command failed
  with this argument order in the probe and was not pursued).

## Commands run

All from a local clone, offline. Temporary test files were created
under `crates/*/tests/` and deleted at the end; `git status --short` then
printed nothing.

| # | Command | Result |
|---|---|---|
| 1 | `cargo test --locked --offline -p elzevir --test audit_probe_tmp -- --nocapture` (test `cli_catalog_confirmation_actor`) | passed; `audit_log: kind=catalog.add_record actor_is_null=true` |
| 2 | same file, filter `cli_source_set` | passed; stage-set and both inspections by operator 9 succeeded |
| 3 | same file, filter `disabled` | passed; confirm by disabled operator 7 stored 1 record; 1 null-actor row |
| 4 | same file, filter `batch_limit` | passed; operator 2: `import batch count limit exceeded` |
| 5 | `cargo test --locked --offline -p elzevir-app --test audit_probe_tmp -- --nocapture --test-threads=1 ismn alias latin1 placeholder` | 4 passed; outputs quoted in B-02, B-09, B-10, B-11 |
| 6 | `cargo test --locked --offline -q -p elzevir-app --test audit_probe_tmp -- --nocapture --exact <scale test>`, once for each of seven scale tests | all passed; numbers in B-07 |
| 7 | `cargo test --locked --offline -q -p elzevir-app --test probe_identifiers_tmp -- --nocapture` (copy of the identifier probe) | passed; same figures as the earlier run (0.085 to 0.091 valid per cell, 0/200 likely, ISMN 3 distinct `"likely"`) |
| 8 | same file, filter `header_plus` (added test) | passed; 82, 11, 82 and 8 per 1000 (B-12) |
| 9 | `cargo test --locked --offline -q -p elzevir-app --test import_fields --test import_evidence --test import_keys --test import_roles` | passed: 14, 5, 12 and 9 tests |
| 10 | `cargo test --locked --offline -q -p elzevir --test import_batch partial_koha_sql_uses_preview_revision_and_the_same_iso_writer` | 1 passed |
| 11 | `rm` of the three temporary test files; `git status --short` | empty output |
