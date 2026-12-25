# Universal import decision study

**Revision of 28 November 2026.** Base `be79b410` of main, PR #304. Source identity and preservation from PR #228 (`9b330865`) and the 949 item profile from #229 (`369d6a48`) are already in the base. Investigation 0A and contract 0B distinguish the results reproduced in this revision from future capabilities. [Contract and oracles](../../specs/catalog/universal-import-v4.md) ·
[Implementation order](../../architecture/03-reconstruction-strategy.md)

## Decision

Start with **private streaming inventory and evidence-backed relationships**. A column containing all the IDs of another can represent a patron, an operator, or an Instance. In the trial below, accepting inclusion as the sole criterion suggested three false relationships in seven proposals. The operator should be able to consult which evidence supports the role, how many links resolve and which are pending. The first proposed product result is a preview of PostgreSQL COPY tables in the CLI and staff interface. The sample with 11,561 descriptions also allows you to check the difference between read lines and catalogable descriptions.

## Anatomy of the corpus and qualification

[manifest](corpus.tsv) identifies the 32 files tracked by path, SHA-256, size and measurement. Two are auxiliary (mandate and image).
[Evergreen inventory](evergreen.tsv) identifies each of the 96 members
regular, and [SQL inventory](tables.tsv) records statements and counts per table and set. For files without a verified release, this revision identifies each version by its digest. Producer project versions are never inferred from directory names.

SQL counts are lexical readings of DDL, VALUES lists and COPY lines, without database connection. Expressions and row-generating statements are left unevaluated. A zero with DDL indicates no rows in the forms counted. In SELECT scripts, functions or dynamic creation, zero may mean that the amount generated is unknown. The final column counts recognized INSERTs whose cardinality could not be determined. PGDMP data were counted by textual output of `pg_restore` 17.12, without server or restoration. For ISO 2709, length, terminator and type of leader per record were measured. For XML it was counted by element. This leaves content validation and projection equivalence for specific tests.

**Levels.** 1 recognizes transport, 2 inventories structure, 3 extracts units, 4 explains semantics in the preview, 5 writes and presents the result again with integrity, 6 qualifies operation for a particular version. The product column below records what can be sustained for the indicated path. “Study” identifies the local reading performed here, regardless of the availability in the product. “Open” requires testing of the semantic path or oracle. The omitted classes had no migration demonstrated. None of these measurements grants level 6. [catalogue by class](profiles.tsv) uses P for proven product behavior, E for offline study, a dash for a class without evidence in the set, and a question mark for an undetermined role.

| Source and nature | Verified anatomy and decisive risk | Product frontier and next oracle |
|---|---|---|
| Koha SQL/gzip, mixed dump | 149,343,360 expanded bytes, 297 tables. 18,919  `biblio`, 18,919  `biblio_metadata`, 30,034  `items`, 1  `borrowers`, **1  `auth_header`**, 10  `old_issues`, 0  `issues`. The offline key oracle joins all 18,919 metadata records to descriptions, all 30,034 items to descriptions, and all ten historical loans to both an item and a patron. | Universal import recognizes and rejects the full backup, level 1 for this input. The store tests the **partial** bibliographic SQL path. A dedicated CLI migrates Koha patrons and circulation under a separate contract. Reconcile IDs, embedded MARC, and external items, then compare history and authorities against the local oracle. |
| MRK Koha / Biblivre / Pergamum, exports | Each has ten bibliographic records. Koha has 18 fields 952, Biblivre has 18 fields 949. Pergamum does not present any of them. All have ten 001 and seven 035. | Biblivre reaches level 5 for the sample catalog and items, including redisplay and rejection of an ambiguous accession number. Koha 4 or higher in cases covered by matching. For Pergamum require zero fabricated items. Do not transfer the meaning of a local tag between origins. |
| Report `MARCXML-sample.sql` | Each of 30 lines has an XML record, zero 952 internal and suffix with seven vertical separators. | Study 3 for XML block. Create envelope reader that holds prefix, XML and suffix. Validate physical suffix meaning/identity before adding items. The extension does not authorize treating it as dump. |
| Fictional patron CSV | 100 rows, 84 columns, 100 distinct cards, 100 distinct IDs, four units, five categories, one `flags=1`. | Existing tabular transport. Patron support in universal import remains open. Oracle of 100 explicit destinations or to-dos, zero staff accounts. Solve unit and category in advance. |
| XLSX without header | 56 lines, A–L, 672 cells. A has 53 and J has 56 distinct values. L uses strings. | Spreadsheet reading exists. Grouping using A or J changes cardinality. Test including the first line as given, show both results, and distinguish text, display formatting, and numbers that have already lost their leading zeros. |
| `BKP_BIBLIOTECA (2).backup`, pg_dump 10.20 | COPY text. 11,561 MFNs distinct in collection, 18 local records and 72 null/empty titles. Of the five occurrences, three have empty/null book code. | Study 3. Phase 1a measures both tables. Future projection must retain MFN with origin, distinguish personal/collective authorship and leave incomplete title and movement for review. |
| Biblioteca Fácil `.bkp`, binary legacy | 30 distinct names DAT/IDX and 33 streams zlib with verifiable end under limit of 4 MiB per flow. The two quantities measure different things. | Level 1 study with a partial label inventory. Framing, layout, version, and system reports for keys, encoding, patrons, events, and items are missing. Request authorized demonstrative copy with totals and links or intermediate export. |
| FOLIO Cornell | TSV without header, UUID in envelope and object JSON. 62 Instances, 107 Holdings and 536 items. 107/107 holdings point to an Instance in the set, and 536/536 items point to a holding. Separate MARC has 62 bibliographic and 107 holding records. | Product level 4 for the hierarchy preview in 1c's TSV/JSON. The combination with MARC and the cataloging projection still require own evidence. |
| FOLIO 5kItems | 47,745 Instances and 49,580 Holdings, all parents found. No item files in this set. | Product 4 for holding relations → Instance on the TSV/JSON. The report identifies the missing item member separately. |
| SLiMS | DDL/seed in `senayan.sql`, data on `sampledata.sql`. 15 bibliographic, 10 items, 24 lines of authorship, 29 topics assignments, 24 authors and 17 topics. | Study 3. The roles of the binding tables explain N:N. Verify column compatibility with the DDL. Author named on a list and controlled authority require distinct evidence. |
| OpenBiblio | Four fragments. 22 records, 93 copies, 604 fields and 1,299 subfields. All items and fields have a parent by bibid. All subfields have a parent by (bibid, fieldid). | Study 3. Reconstitute by sequence, tag and occurrence, including 001 with zeros. No eligible sample of readers or history. |
| Biblivre installation SQL | The two `biblivre4.sql`s are identical. The pg17 variant has another digest. The scripts include schemas, translations, configuration and autocomplete. Declared central tables appear without collection data. | Study 2 for declared classes. Separate schema `global` from `bib4template`. Preserve independent sets and count the identical copy only once per selection. |
| Biblivre laboratory PGDMP | 1.16.0 file. 61 entries TABLE DATA. In `single`, 10 distinct bibliographic records, 20 different holdings with zero missing parents, 10 `users`, zero `authorities_records` and zero `lendings`. | Study 3 via PostgreSQL utility. Specify meaning of registrations and compare ISO, identifiers, and links against an independent report. Qualification of the Rust runtime remains open. |
| PMB | `minimum.sql` is seed. 913 INSERTs of observed parameters. A line in `users` requires role verification; the corpus does not prove catalogable readers. | Study 2 for observed structure. Get demonstrative export with identified records, copies and readers. |
| Compacted synthetic SQLite | SQL textual, 30 tables. 12 books, 40 copies, 1,000 movements, 30 `users`, 35 enrollments, 10 staff profiles. Includes payments, roles, and audit. | Study 3. Negative test for `users = leitores` and to exclude necessary lookups along with administrative tables. The gzip extension also appears in Koha. |
| Authorities in tagged text | 12 leaders 000, 12 controls 001, twelve 035, 22 fields 670. There is personal/collective name, title, topics, places, gender, subdivision and local field 199. 4XX variants and 5XX cross-references have different roles. | Study 3. Preserve indicators, notes, origin of the term, local 199 and subfields. The bibliographic MARCXML path refuses the first leader of authority. This refusal is covered with synthetic XML. |
| Evergreen, ZIP | 43 files Concerto Enhanced, 26 Concerto, 25 MARC and two auxiliary files. Commit indicated in the package `2187620a632961edfa2780585b538f70bb8360d0`. Enhanced contains 344 `biblio.record_entry`, 195 `authority.record_entry`, 245 `authority.bib_linking` in the forms counted. The file called `auth-subset100.mrc` has 17 records and `auth-1066.mrc` has 1,066 leaders z. XML holding has seven records. | ZIP inventory in the product, study 2–3 per member. Concerto includes row-generating INSERTs with unknown cardinality. Do not add variants, installation scripts, MARC and SQL as if they were entities of a single library. `actor.usr` count includes roles to confirm. |
| ABCD/ISIS, DSpace-CRIS, zstd of a library | Absent in this corpus. The presence of zstd in Elzevir's operational backup function does not qualify bibliographic import. | Request demonstrative export and oracle of an identified version. For ISIS require MST/XRF and repetitions, for DSpace distinguish metadata, authorities, accounts and digital objects. |

The manifest records only structural statistics and digests. The original folder includes authentication tables, registration and circulation. Redistribution rights and the fictional nature of all dump records are unverified. The analysis has been local, with aggregated results. The patron spreadsheet identified as fictional and the two authority fixtures are for testing. Keep the originals under the maintainer's access conditions. The upstream Evergreen README also distinguishes the sources of its MARC files. No personal information was necessary to calculate the metrics.

The tracked Koha dump retains its schema and row counts with synthetic account
details and sanitized authentication and operational fields. The PostgreSQL text
dump retains its record and occurrence rows with synthetic occurrence notes.
The Biblivre archive retains its catalog, table data, and row counts with
synthetic patrons and disabled sample login passwords. The manifest identifies
these sanitized artifacts.

## Code, gaps and traceability

| Request | Effective path and observed limit | Existing evidence or next delimited proof |
|---|---|---|
| Entry, limits, neutrality | `elzevir-app/src/import_detection` scans up to 8 KiB. `import/containers` limits members to 1,000, expansion to 512 MiB, reason 100 and depth to 2. The container API receives a slice and selects a member. The limit of the prepared file is 512 MiB, with 100.000 records. | `elzevir-app/tests/import_{detection,containers,table}.rs` and fuzz targets. Next COPY proof: absent terminator, null versus literal, escapes, cancellation, cumulative, unwritten limits. Dataset FOLIO divided and ZIP with independent classes in 1b. |
| Bibliographic and items | `import/koha_sql/{lexer,parser,assemble}`, `import/biblivre.rs`, `marc_mapping/items.rs` and `import/sheet.rs` produce entry for the catalog. Original ISO and UNIMARC projection are on the edge. `marc_mapping/export` is sensitive to cataloging changes. | `elzevir-store/tests/{import_digest,import_preview,unimarc}.rs`; `elzevir/tests/import_batch.rs::biblivre_profile_reviews_commits_and_replays_the_eighteen_holdings`. Store digest, note visibility, bytes, 245, origins, ownership and reimportation. |
| Identity and confirmation | `elzevir-app/src/matching.rs` separates absence, unique, ambiguity and conflict. `elzevir-store/src/matching.rs` consultation `import_identities` with origin, type, system and value. `HoldingScope` includes library, version and loan. The private batch receipt does not equal a multi-entity checkpoint. | `import_preview.rs` covers rollback in the last item and local preservation. `import_batch.rs` covers change between preview and confirmation. Add restart after commit before receipt and cross conflict between origins in the 3 phase. |
| Authorities | `elzevir-app/src/authorities.rs` and `elzevir-store/src/authorities.rs` offer update, bond by paper and reach. The assisted connection of spec v0 admits to find/create by class and name, inadequate to consolidate two unknown authorities. The `elzevir-marc/src/marcxml_reader/state.rs` border interrupts bibliographic reading when reading authority leader. | New `standalone_authorities_never_create_bibliographic_records` test proves typed refusal in the first record and stable digest. Phase 2 needs reading by class, equivalence MARC21/UNIMARC, independent record, variants, reciprocal 5XX, homonymous and reindexed work linked. |
| Readers and circulation | `elzevir-app/src/koha_migration/{dump,accounts,circulation,history}.rs` and dedicated store deal with Koha migration. `koha_keys` uses (kind, koha_key) in the context of this operation. Reuse registration validation, restrictions and privacy rules. The dedicated migration contract provides for OPAC password and has different assumptions from the universal importer. | `elzevir-store/tests/koha_migration.rs`, `verify-koha` specs, circulation and LGPD. Require two installations with repeated number, isolated reader, mixed selection, orphan, consented history and zero privileges. |
| Review, indexing and access | `import/{batches,preview,edits}.rs`, `elzevir/src/{import_service,import_batches,import_batch_cli}.rs` coordinate review and confirmation. Template Staff and CLI have the same preparation. Existing commands leave reindexing effects on the writer. Cataloging permissions and readers have different borders. | `elzevir/tests/{staff_import,import_batch}.rs` on real server, OPAC/RDF tests and search. Add access matrix by class, restricted note and absence of PII on diagnoses, public index, export and recipes. |

Doc 04 and ADR 0003 define relational BIBFRAME and preservation of the original. Doc 05 reserves written to typed commands per institution. The historical view mentions categories that ADR 0003 replaced. The proposal follows the current ADR. The native tabular projection continues using the bibliographic model without manufacturing an intermediate MARC. [Decisions](../../architecture/04-decisions.md) ·
[Contracts of the writer](../../architecture/05-implementation-decisions.md) ·
[ADR BIBFRAME](../../adr/0003-complete-bibframe.md)

## Relationship experiment and architecture alternatives

[local verifier](verify.py) only uses the default Python library to check digests and development oracles. The executable and import path continue in Rust. To play in the checkout of this review:

```sh
python3 docs/evidence/import-v4/verify.py
cargo test --locked -p elzevir-store --test import_marcxml
cargo test --locked -p elzevir --test staff_import
```

The first command reads the digests of the 32 files and each Evergreen member, confers the Koha count for a second independent reading of the overall SQL counter, runs through the COPY 10.20, confers the parents in OpenBiblio and compares the copyright fixtures with keys and handwritten relationships. With a PostgreSQL 17 client available, pass `--pg-restore /caminho/para/pg_restore` to the verifier reproduces the count of the five PGDMP tables and checks the father of each holding. In the experiment, the exit by line is inclusion, proposed after restrictions and expected truth. Each line is **a hypothesis about a full relationship**, regardless of the number of records.

| Method | Correct proposals | Fake proposals | Correct relationships omitted | Correct Abstentions |
|---|---:|---:|---:|---:|
| Inclusion of child values in parental values | 4 | 3 | 0 | 1 |
| Inclusion + common origin + single parent + corroborated paper | 3 | 0 | 1 | 4 |

Positive cases use Cornell's links and fixture's FK. Pairs of equal local numbers between systems, matching operator IDs and duplicate parent key explain the three false proposals. An orphan reader affects a fixture movement. The omitted true relationship is the same link of FOLIO with the withdrawn paper evidence. The corroborated role was provided by the test (FK or known source semantics). The test measures the effect of requiring this evidence, and not the ability to discover it automatically. The future executioner should also show the resolvable lines and the orphan, so that the team can act per unit.

In this machine (Linux x86-64, EPYC 9V74, cgroup 4 CPUs and 32 GiB), a heated verifier cache execution including digests led 0.82 s and 34,468 KiB of maximum child RSS process, measured with `perf_counter` and `getrusage(RUSAGE_CHILDREN)`. These numbers describe offline reading. Confirmation time, reindexation, competition and resumption of the multi-origin engine remain unmeasured. The 1 and 6 phases must separate reading/staging/confirmation, RSS peak, disk, writer queue, UI p95 and cancellation effects on 1 thousand, 100 thousand and 1 million records, with repeated and declared cache. Use the existing store benchmark and [performance spec](../../specs/migration/performance.md) for the already implemented part.

| Alternative | Cost, Explanability and Risk | Decision |
|---|---|---|
| Extend each dedicated importer with its own patron and authority handling | Low cost in the first profile. Duplicates confirmation, exclusion of privileges and treatment of orphans. Dedicated exchange already presupposes a Koha facility. | Preserve existing paths and gradually extract common operations. |
| Flatten all sources in a table | Cheap for CSV. Lose occurrence, order, links N:N and distinction between holding and piece. The spreadsheet without header shows that a single cluster axis is insufficient. | Offer grid as presentation. Store registration address, path and occurrence under the grid. |
| Persistent generic graph and global solver | Expresses competing relationships. Requires lifecycle, extra indexes, explanation of choices and persistent copy of PII. There is no evidence that it compensates in the first COPY reader. | Defer. Candidate relationships with composite key and counters solve the first trial without new infrastructure. |
| Typed recipe with rereading of the original and key index only where needed | Refuses batch revision and writer. One pass characterizes, another executes the approved plan. Exact index by key has memory cost proportional to the different keys; a large junction may require private storage with expiration. | Selected for the first increment. Maintaining limited examples by structure and anomaly, measuring cardinality and pagination. Any approach serves to propose candidates, any confirmation requires exact checking. |

**Change in relation to the initial design.** formally separate “there is key cover” from “there is paper evidence”. The interface can ask once for the paper and the institution for the entire compatible relationship and still show exceptions per line. This question economy is a hypothesis to be measured with catalogers. The plan maintains three projections, combined selection, evidence, prior, preservation and a single writer. It postpones persistent graph, weight training, external framework, new dependencies and AI until measurable gain.

## Comparison with references

- **Cerulean Next.** The public README in the review `246437a2` describes thirteen steps, snapshots, comparison, quality, mapping and reconciliation suggestions. Declares proprietary license of ByWater Solutions. The analysis was limited to the features declared in the README. Take advantage of the question to the operator about what changed between revisions. Offloading operations and adjusting the SIGB database do not fit in the preview of Elzevir. [README](https://github.com/brendan1226/Cerulean-Next/blob/246437a2dcb0a513ef024de3f6a17370dd22dd09/README.md)
- **FOLIO Migration Tools.** The description of the 1.14.0 distribution documents transformation, load and reports for correction. Separate mapping configuration and load task. Cornell keys and hierarchy have been checked locally. Elzevir should distinguish resolvable pending failure of the unit. [Distribution 1.14.0](https://pypi.org/project/folio-migration-tools/1.14.0/)
- **MarcEdit.** Library Carpentry material shows profiling of fields, batch operations and reusable ordered tasks. A sequence that reapplies can duplicate a field addition. Preserve unchangeable original, generate diff from it and separate edit recipe from confirming data. The product page was not accessible in this session. [Tasks and automation](https://github.com/LibraryCarpentry/lc-marcedit/blob/9df4a60266a792f3a7077bb18a4d45ff11d0e606/episodes/08-tasks-and-automation.md)
- **OpenRefine.** Facetas allow delimiting problems and reconciliation requires human review of candidates. Using conflict facets, missing values and orphaned references. Textual grouping approval does not allow permanent merger of two authorities. [Reconciliation Manual](https://github.com/OpenRefine/openrefine.org/blob/9cbe4f396b95ef6037676815c11a2a717d56eee4/docs/manual/reconciling.md)
- **Library of Congress.** The converter documents MARCXML input, RDF/XML output and comparison with BIBFRAME/MADS descriptions. It serves as external reference for specific cataloging cases. Save bytes and local context remains required for round-trip. Avoid recovering terms by network during confirmation. [marc2bibframe2](https://github.com/lcnetdev/marc2bibframe2/blob/b099392b1bbe5caf34eacf522c4244a114216e4d/README.md)

## Audit of the staff interface

In the system Chromium, with disposable institution and cataloging synthetic account, the route login → Catalog/import → upload of the MRK Biblivre → preview opened revision 1 ready for confirmation. DOM exhibited `import-preview` and `import-rules`. Local capture was compared with the PNG of the maintainer. HTTP Staff tests also exercised rules submissions and confirmation of 949. The two procedures cover interaction and persistence at different depths.

| Appraisal in visual reference | Status in today's interface | Verifiable change |
|---|---|---|
| Source, format, samples and navigation | **Functional** for upload, preview, counts and pages. Status and review appear at the top. | Include origin, member, classes with their own permissions and count by selection. |
| Resizeable grid and occurrence selection | **Partial.** There are mapping columns, examples and editing. The rendered MARC screen opens in the vertical form of rules. | Maintain repeatable structure under grid, keyboard navigation, explicit field selection/occurrence and caption to null/empty. |
| Edit and Restore Recipe | **Functional** to add, remove and apply field/subfield rules per record or batch, change spreadsheet mapping and compare prior. **Partial** for reuse between sources. | Link revenue written to the version and structural fingerprint, allow to reverse and compare results. The original remains inspectable as per permission. |
| Searchable destination and contextual help | **Partial.** There is a list of destinations and registration forms, without link evidence panel or mockup normative fields. | Show paper, norm, alternatives, grounded trust and impact, in Portuguese and English. |
| Action bar, reader and authority | **Functional** to separate preview, confirmation, and cancellation; selection controls of the three classes are **only in the reference**. | Express multiple selection, errors per drive and progress with cancellation. Test focus after exchange, screen reader and parity with CLI. |
| Smart correction and copy association | **Partial.** There is a 949 profile with confirmation of registrations and tumble. There is no proof of orthographic correction/safe generic association. | Every suggestion needs diff, revision and refusal possible. Personal data deletions remain active even with AI turned off. |

Flow references: [template Staff](../../../crates/elzevir-web-templates/templates/staff_import.html),
[server test](../../../crates/elzevir/tests/staff_import.rs) and
[interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md).

## Independent validation and blockage

1. **Development frozen by digest.** All `samples-import-tool`, the copyright fixtures and the eight cases studied belong to development.The subgroups of the same ZIP, SQL variants or lines of the same table do not constitute independent families.
2. **Validation.** Prepare variants labeled separately by family. Translate and exchange columns, separate person registration, move holding to bridge table, introduce composite keys, false cognates, homonyms, absence of class, dirty data and collisions between systems. Validate both correctness and abstention. Compare the same plan with profile, no profile and with reused recipe. AI only enters as fourth arm when it exists.
3. **Holdout.** A separate maintainer or appraiser holds a family of unknown schema and the oracle signed with keys/relations. Fix engine commit, budget and acceptance rules before revelation. If there is no independent source authorized, another appraiser generates schema and synthetic values and seal seed and jig before the round. After correcting code using this case, it passes for regression. The corpus available still does not allow claiming approval of this test.
4. **Acceptance.** For risk relationships, zero mergers, substitutions, physical links or incorrect privileges in labeled cases. Require all units and relationships to be accounted for; an unheard family must go from inventory to revised recording with the same application and no patch by origin. Measure accuracy and class coverage, field and relationship, correct abstention, orphans, manual decisions, time and RSS by class. Calibrate additional goals with labeled validation before opening the holdout. The 3/3 correct suggestions of the local test do not estimate accuracy outside the test.

For libraries with real data, the Koha exchange check requires oracle under maintainer control and aggregated reports. Before releasing binaries require secure decoder and system report per version. Before releasing mixed selection require the seven combinations and the spec link matrix against SQLite WAL. Scale, complete accessibility, holdout and operational migration remain unqualified.

## Baseline and local verification

| Verification | Result |
|---|---|
| `cargo fmt --all --check` | It's over. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Posto warned about future incompatibility of `proc-macro-error2 2.0.1`. |
| `cargo xtask ci` | Layers, size, codegen, deviations and preferences checked. |
| `cargo test --workspace --all-targets --locked --no-fail-fast` | Local alternative to nextest, absent in the environment. Before: 1,385 approved, two ignored. After the protection test: 1,386 approved, zero failures, the same two ignored. |
| `cargo test --doc --workspace --locked` | A doctest approved in both executions. |
| `cargo test --locked -p elzevir --bin elzevir -- --ignored` | The two ignored local integration tests with /usr/bin/rclone passed separately. |
| `cargo deny check` | He passed with cargo-deny 0.22.2 and project configuration. 45 warnings of duplicate versions and 11 of exceptions to unfound advisories. 0.18.5 version did not interpret CVSS 4.0 from the current RustSec base. |
| Chromium flow and evidence checker | Eight bond cases, verified counts/identities and previous rendered Staff. The additional Rust test covers refusal and catalog integrity. |

The operating database, schema, runtime dependencies and production implementation preserve the base review. Local tests did not run pilot with actual data, write benchmark to 1 million or remote CI. The next approval point is the 1a increment in doc 03.

## 1a delivery on main a0be08ba (PR #305)

The first implementation takes the textual dump PostgreSQL 10.20 to ** level 2 in the product**. CLI and Staff checked the lines and totals of fields of the same sample identified in the manifest. The interface does not expose values nor has confirmation action for this report.

| Table | Lines | Null fields | Empty fields |
|---|---:|---:|---:|
| public.collection | 11,561 | 196.081 | 13,319 |
| public.recurrences | 5 | 0 | 6 |

The `pg_dump_10_fixture_reconciles_both_tables` test fixes the totals. The `postgres_inventory_agrees_with_cli_and_cannot_confirm_a_stale_report` test compares the CLI with the authenticated HTTP response and verifies refusal of access, token, truncation and attempt to confirm. The upload flow was also covered in Chromium. The inventory uses the flow of private bytes without writing in the catalog. [Contract, limits and future integration](../../specs/catalog/universal-import-v4.md)

Exploratory measurement of an execution of `elzevir import inventory` per file in the local test build Linux x86-64, CPU EPYC 9V74, cgroup of four CPUs and 32 GiB. The newly written synthetic files contained a single COPY block with three fields per line (sequential integer from zero, null and empty). Wall time includes JSON startup and output. RSS obtained by `wait4.ru_maxrss`. Active system cache, no cleaning between executions and with the suite running on the same machine.

| Source | Lines | Bytes | Seconds | RSS Peak (KiB) |
|---|---:|---:|---:|---:|
| Synthetic | 1,000 | 7,941 | 0,0804 | 52,408 |
| Synthetic | 100.000 | 988.941 | 0,0475 | 51,364 |
| Synthetic | 1,000,000 | 10,888,941 | 0,4549 | 52,248 |
| Dump 10.20 | 11,566 | 2,182,920 | 0,0438 | 51,064 |

This measurement covers structure inspection. Load in the writer, indexing and projection of the classes continue with their own acceptance criteria.

## 1b delivery on main 280ad9f5 and 1a phase on 80bf1422

This step demonstrates **private inventory of the selected members** (level 2 for the structure of the set). Each line of the preview represents a file, including when its content includes many records. The entity counts in the reference study remain oracles for readers of the next steps.

| Selection | Evidence conferred on the product | Oracle |
|---|---|---|
| FOLIO Cornell, `instances.tsv`, `recordholdings.tsv`, `items.tsv` | Three members, respectively 115.610, 28,462 and 460.749 bytes. The same trio in two origins generated distinct batches. The three SHA-256 remained in the reopening by CLI. | [Per file](corpus.tsv) |
| 3 and ZIP 1 | The selected set saved `auth-1066.mrc` (293.410 bytes) followed by `oss.marc` (58,820 bytes), with the paths and SHA-256 of the origin. The verification worked after removing the batch from ZIP. | [Container](corpus.tsv) and [members](evergreen.tsv) |
| Synthetic files | An identical copy remained as a third member with reference to the first. Byte modification, truncation, extra bytes or exchange of the origin of the manifest invalidate the verification. | `source_set_*` Tests on `elzevir/tests/import_batch.rs` |
| Staff | Authenticated access, current permissions, batch owner, CSRF and revision. A aborted shipment or unexpected field after two files leaves batch count unchanged. The attempt to confirm the set is refused. | `staff_source_sets_*` and `staff_groups_archive_members_*` tests on `elzevir/tests/staff_import.rs` |

In Chromium, one operator uploaded the three TSVs, checked the integrity and cancelled the set. In the same stream, selected two ZIP members and checked their names in the table. The CLI integration test confers the digest and order requested for the same members. The MARC file of authorities is preserved as a private original. The future projection depends on the contracts of the native module.

An exploratory command execution, on Linux x86-64, with the test build, active cache and other ongoing checks, produced the measurements below. Time includes CLI startup and RSS peak is the whole process, measured by `wait4`. The selection in ZIP validates its 96 members before publishing the batch with both sheets. This read uses limited expansion buffers. The values measure these samples and this environment.

| Operation | Wall time | RSS Peak |
|---|---:|---:|
| Prepare three TSV Cornell | 0.076 s | 51,428 KiB |
| Check Cornell Set | 0.043 s | 50,196 KiB |
| Prepare Evergreen ZIP | 0.324 s | 71,708 KiB |
| Create the set with 3 and 1 positions | 0.345 s | 79,288 KiB |
| Check the Evergreen set | 0.024 s | 51,132 KiB |

The local validation of 1b passed `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo xtask ci`. The available runner was `cargo test --workspace --all-targets --locked --no-fail-fast`, with 1,402 approved tests. The two rclone tests marked as ignored also passed when executed with `--ignored`, using installed binary. The separate execution of doctests passed in an example. The suite includes matching regressions, Biblivre reimportation, reading and export MARC and BIBFRAME, privacy and transactional confirmation of the catalog stream.

The 0 phase oracle verifier has passed. The 0.22.2 cargo-deny approved advisories, dependencies, licenses and sources, with 45 duplicate version notices and 11 exceptions without applicable advisory. Cargo also reported future incompatibility in `proc-macro-error2` 2.0.1. The 1b proof measures limb preservation. FOLIO junctions, class recognition and generalization on unknown bases require own evidence in the next steps.

## 1c delivery on the 1b phase published in 2abbfb79

CLI and Staff started to link ** registers of origin** (level 4 for qualified relationships). The Cornell test renames the three files to `a`, `b` and `c` and presents them outside the order of the hierarchy. The profile identifies their roles by typed properties. The re-presentation of explicit revenue, with recognition off, reproduces the decisions. The independent test uses JSON per line, nested fields and a two-component key. An association table uses two rules on the same line. This demonstrates re-use of the executioner. The ability to discover the semantics of an unknown scheme alone requires the 4 phase trials.

| Fixture and relationship | Daughter lines | Resolved | Different parents with children | Maximum of children per parent |
|---|---:|---:|---:|---:|
| Cornell, holding → Instance | 107 | 107 | 62 | 20 |
| Cornell, Item → holding | 536 | 536 | 38 | 132 |
| 5kItems, holding → Instance | 49,580 | 49,580 | 47,745 | 23 |
| 5kItems, Item → holding | Absent member | 0 | 0 | 0 |

An independent count of foreign fields in the TSV confirmed the four values of Cornell and the two of 5kItems in multiplicity columns. In Cornell, the 100 line of the item file (byte 54,370) leads to the holding of the 5 line (byte 1,044), which leads to the 2 line (byte 1,298). The test fixes the three addresses. Chromium reproduced the chain and the junction report by explicit recipe. The SHA-256 of the five entries are in the
[corpus manifest](corpus.tsv). Prior includes installation, batch, review,
Digest of the manifest and digests per member.

Exploratory local measurement of an execution of CLI by set, on Linux x86-64, test build, active cache and other checks running. The wall stopwatch covered the verification of the originals, recognition, indexes, junctions and emission of JSON from the report. The RSS peak of the entire process was obtained by `wait4`. The time to prepare the batch was measured on 1b.

| Set | Lines of origin | Time of preview | RSS Peak |
|---|---:|---:|---:|
| Cornell | 705 | 0.204 s | 57,852 KiB |
| 5kItems | 97,325 | 13.378 s | 76,652 KiB |

The index holds keys and positions under explicit budget. The cataloging values continue in the private originals. The analysis has its own lock to allow the cancellation of the lot while limiting concurrent work by institution. The catalog, the search and the RDF will only participate in the future transactional projection. During delivery, `main` advanced from `280ad9f5` to `7b36fd19` with the merge of 1b by PR #307. 1c follows this base. The review of the native files of authorities at this point identified `AuthorityReader` and the history of editing and binding in the application and store. The next integration checkpoint remains the re-evaluation of `main` before designing authorities. [Revenue, limits and interpretation](../../specs/catalog/cross-source-relationships.md)

Local Linux validation on the 1c tree:

| Verification | Result |
|---|---|
| `cargo fmt --all --check`, Clippy on all targets with `--locked -- -D warnings`, `cargo xtask ci` | Approved, including layers, file size and codegen. |
| `cargo test --workspace --all-targets --locked --no-fail-fast` | 1,412 approved. The two cases of rclone marked as ignored passed in separate execution with `--ignored`. The runner available was the Cargo. |
| `cargo test --doc --workspace --locked` | A doctest approved. |
| `cargo deny check` 0.22.2 | Advisories, bans, licenses and approved sources. There were 45 warnings of duplicate versions and 11 exceptions without applicable advisory. Cargo signaled future incompatibility of `proc-macro-error2` 2.0.1. |
| `import_relations` with libFuzzer | 20,000 plays, four initial seeds, seed 7431. Coverage LLVM Instrumentation in the application library and target. No faults. The environment used coverage without ASan. |
| Offline Oracle and Chromium | Verified Manifesto and oracles. In the browser, Cornell upload, 100 line revision and repeat report by explicit recipe passed. |

The cancel test keeps the reading open while another operation removes the batch and proves the interruption in the reader. The Staff test covers ownership/permissions together with the 1b, CSRF, review and change of the bytes. Workspace regressions also exercise matching, Biblivre 949, MARC/BIBFRAME round-trip and circulation. The integrity proof refers to the originals received. An export that already arrives incomplete, ending in a valid record, requires a total regardless of the origin to detect the omission.

### Recipe replication after renaming and reordering the originals

In the review of the commit `8020478e`, two JSONL sources with the same fields `id` and `ref` exposed a silent association. The parent member contained `P → C` and the child member contained `C → P` and `D → P`. Reapplying the positional recipe v1 after inverting the members reduced the bonds from two to one. Both results seemed valid to the operator.

In the recipe v2 each paper declares the SHA-256 of the original conferred, or `null` for a missing role. The preview publishes the execution positions in `report.identities[].member`. The tests check the following results.

| Implementation | Expected result |
|---|---|
| Same fields in two independent JSONL, renamed files and reverse order | The saved recipe remains identical and solves the same two bonds. The father and son positions pass to 2 and 1. |
| Same content in two candidate members | Refuses by ambiguity, with the positions of the candidates. |
| New content in the position previously occupied by the child | Refusal for missing digest. After the operator expressly binds the new digest to the child, the same rule finds a bond. |
| Paper omitted, only positional or two roles assigned to the same original | Refusal. A paper declared with `null` remains absent, even if there is another member available. |
| Cornell in Chromium, first with profile and then with explicit recipe | Three renamed and inverted files. The recipe, the 107 and 536 relationships, the evidence by line and the Item chain of the line 100 are maintained. |

To play the regressions with the workspace and corpus versioned:

```sh
cargo test --locked -p elzevir-app --test import_relations
cargo test --locked -p elzevir --test import_batch explicit_recipe_replays_by_content
cargo test --locked -p elzevir --test staff_import staff_private_relation_review
```

The browser job starts a disposable server with cataloging permissions, readers, and circulation. After installing Playwright from the `e2e` folder, the test can also be repeated with `npm --prefix e2e run import-relations` pointing `ELZEVIR_URL`, `ELZEVIR_LOGIN`, and `ELZEVIR_PASSWORD` for that instance. The four fuzzing seeds follow the evidence. To replay with post-fuzz in nightly from the root:

```sh
corpus=$(mktemp -d)
cp docs/evidence/import-v4/relationship-seeds/* "$corpus/"
cargo +nightly fuzz run import_relations "$corpus" -- -runs=20000 -seed=7431
```

SHA-256 testifies to the identity of the bytes. The meaning of the role comes from explicit attribution or structural evidence of the profile. Subsequent exports with altered content require a new verification. Inference evaluation of unknown schemes remains reserved for blind tests of the v4 plan.

The corrected tree, based on PR #`61d14370` merge #308, passed 1,414 workspace tests on Linux x86-64. The two rclone tests passed in the separate execution, in addition to a doctest. They also passed formatting, Clippy with warnings treated as error, `cargo xtask ci`, cargo-deny, 25 testing tools, Koha extraction checks and BIBFRAME, the corpus oracle, the Chromium scenario above and 20,000 executions of libFuzzer with seed 7431. The local coverage instrumentation used LLVM without ASan. The JSONL example of the specification was executed by CLI with members in reverse order and produced a link and positions 2 and 1.

In the Windows x64 and ARM64 jobs, 1,396 of 1,397 tests passed. The `cancelled_set_interrupts_an_open_reader_while_analysis_lock_is_held` test found the 32 sharing error when canceling with open files. The regression scenario now keeps the reader open while another thread asks for cancellation. Verifies that the original still exists when the reader receives the signal and that the directory is removed after closing. It can be run with `cargo test --locked -p elzevir --bin elzevir cancelled_set_interrupts`.

## Structural inventory of phase 1d

| Preserved source | Result of native reading |
|---|---|
| OpenBiblio in four members | 22 tuples in `biblio`, 93 in `biblio_copy`, 604 in `biblio_field` and 1,299 in `biblio_subfield` |
| SLiMS, `install/senayan.sql` | 61 tables declared. The bibliographic table has zero tuples |
| SLiMS, `install/sampledata.sql` | Eight tables with inserts, 15 bibliographic tuples, ten copies and two expressions pending in `biblio` |
| Hybrid report | 30 descriptions, zero internal 952 and 30 external proposals with intervals in the original |

```sh
cargo test --locked -p elzevir-app --test source_inspection
cargo test --locked -p elzevir --test staff_import inspected_source_is_private_scoped_and_identical_in_cli_and_staff
cargo test --locked -p elzevir --bin elzevir cancelled_set_interrupts
python3 docs/evidence/import-v4/verify.py
```

The integration test creates two sources with identically named tables, compares the JSON of CLI with the response of the authorized Staff session and tries to review with another permission, invalid token, old revision, ambiguous and original digest changed. The Chromium scenario of `npm --prefix e2e run import-relations` inspects the two formats after renaming the members. The instructions for starting the test server are in the scenario of the 1c phase above.

To repeat the fuzzing of both readers, run at the root of the repository.

```sh
corpus=$(mktemp -d)
head -n 1 samples-import-tool/MARCXML-sample.sql > "$corpus/report"
printf '%s' "CREATE TABLE q (code TEXT,n INT); INSERT INTO q VALUES ('001',NULL),('',NOW());" > "$corpus/tuples"
cargo +nightly fuzz run source_inspection "$corpus" -- -runs=20000 -seed=7431 -max_len=8192
```

On Linux x86-64, with the test executable without optimizations, a CLI reading counted 100.000 tuples on 1,164,000 bytes (2,000 instructions of 50 tuples) on 0.41 s and used 53 MiB of peak RSS. Another read 100 repetitions of the hybrid report (3,000 lines, 10,077,100 bytes) in 3.79 s and used 54 MiB. The 3,000 lines were left with the repeated barcode decision. Time includes the revalidation of private originals. The measurement uses the monotonic clock and `wait4` of the `elzevir import inspect` process, without including staging.

Local validation on Linux x86-64 passed 1,422 workspace tests, in the two rclone tests performed separately, in a doctest and in the 25 tool tests. They also passed the Chromium scenario, Clippy with warnings such as error, formatting, `cargo xtask ci`, cargo-deny and extractions Koha and BIBFRAME. The cancellation regression passed on 30 consecutive runs. Target `source_inspection` completed 20,000 libFuzzer entries with 7431 seed and LLVM coverage instrumentation without ASan.

### Forms and references of authority in MARC21

The revision in the private set uses the member digest and batch revision. To play the proof with the synthetic fixture, run at the root:

```sh
cargo test --locked -p elzevir-app --test import_authorities
cargo test --locked -p elzevir --test staff_import inspected_source_is_private_scoped_and_identical_in_cli_and_staff
```

In `authorities.xml`, the two records have distinct controls, a variant in all and two reciprocal references. The transport test compares the native forms in ISO 2709, MARCXML and MRK and confers the positions in the original bytes. The interface proof compares the JSON of CLI with that of the authenticated Staff.

### Independent patron records

```sh
cargo test --locked -p elzevir-app -p elzevir-store --test import_patrons
cargo test --locked -p elzevir --test staff_import patron_review_commits
```

The projection oracle uses fictitious identifiers with initial zeros and an explicitly omitted password column. The writer test changes the category between the preview and confirmation. The interface test confirms in the Staff and repeats by CLI, comparing the number of readers in the database after the two actions.

### Independent authorities, origin and reconciliation

The synthetic fixture `crates/elzevir-store/tests/data/import-v4/authorities.xml` contains two homonymous persons, one variant, one source and two reciprocal references. The integration test creates two authorities, discards the batch and confers the original document at the institution. The Work test imports a contribution before the authority and another later, preserves the role of illustrator, refuses an obsolete confirmation and verifies the separation by origin.

```sh
cargo test --locked -p elzevir-app --test import_authorities
cargo test --locked -p elzevir-store --test import_authorities
cargo test --locked -p elzevir --test staff_import registration::
```

A MARCXML authority recipe takes `version` equal to 1, `reader` equal to `marcxml` and `source_sha256` equal to the integral digest of the member displayed in the capture. `iso` and `mrk` select the other MARC21 transports. The `table` option adds `delimiter`, `encoding` and `columns`. Each position has an explicit destination. Positions `omit` with value enter the information count kept only in the original. The tabular test uses repeated headers and two columns of variants. At CLI, run `elzevir import authorities --data-dir DIR --operator N LOTE REV --plan plano.json` and repeat with `--confirm STAMP` after reviewing the counts.

### Independent MARC class checks

Run the two unit suites together and then the native writer and interface checks.

```sh
cargo test --locked -p elzevir-app --test import_authorities --test import_patrons
cargo test --locked -p elzevir-store --test import_authorities --test import_patrons
cargo test --locked -p elzevir --test staff_import registration::
```

The UNIMARC Authorities fixture uses leader type x and explicit issuing agency.
The version 1 plan uses `reader: "unimarc"`, `transport: "xml"` and
`agency: "example"` in addition to the exact source digest. A 200 preferred
name, 400 variant, 500 links and 810 source reconcile to the same native
form, typed date, variant and source as the MARC21 fixture. The complete
document retains the internal 830 note. An unhandled access-point class,
unresolved relation, or conflicting agency prevents confirmation. The
UNIMARC reader currently accepts UTF-8. Its limited set of projected
access points is explicit in the reader and its tests.

Registration MARC uses the operator's field mapping. The tests use synthetic
local fields, preserve leading zeroes and reject repeated scalar values
before writing. Both registration readers use the same native validator,
permission, transaction and origin identity.

### Mixed source dependency review

```sh
cargo test --locked -p elzevir-app --test import_mixed --test import_postgres
cargo test --locked -p elzevir --test staff_import mixed_dependency_review
```

The private source-set command and the Staff form read the same member by
digest and revision. The version 1 mapping is in
`crates/elzevir-store/tests/data/import-v4/mixed-plan.json`. With all classes
and movements selected, the source keys resolve for two descriptions, three
items, two registrations, two headings, one contribution, one open loan and
one returned loan. One contribution and one movement remain pending. Two
operator rows are outside the selection. The counts measure source-local key
resolution before native validation. The read-only review has no commit step.

The mixed registration writer has a separate test with complete, fictional
registration fields and a staff table sharing the same column names. The
CLI previews it, Staff confirms it, and an offline replay finds one existing
patron. The original mixed dependency fixture has no surname. A native
registration cannot be committed from that fixture alone.

```sh
cargo test --locked -p elzevir-app -p elzevir-store --test import_patrons
cargo test --locked -p elzevir --test staff_import patron_copy_selection
```

The multi-member CLI and Staff check binds movements to a second dump
containing a different table of the same name. The primary source's three
movements then contribute to the count outside the selection; exactly one
movement from the other original resolves. The receipt identifies both
verified members. The model test checks a missing bound member and an orphan
item when the descriptions and items come from different files.

## Native Koha cutover from the sanitized MariaDB sample

From the repository root, build the binary and run the independent source
oracle and native cutover together. The rehearsal creates and removes its own
temporary institution. It needs space for SQLite and the search index.

```sh
cargo build --locked -p elzevir
python3 docs/evidence/import-v4/verify.py --native-koha target/debug/elzevir
```

On Windows, pass `target/debug/elzevir.exe`. The script checks the corpus
manifest before invoking the binary. It reads source keys from the numeric
tuple prefixes after checking the column positions against the dump DDL.

| Evidence | Expected result |
| --- | ---: |
| Bibliographic source keys with a retained MARCXML original | 18,919 |
| External item numbers paired with the exact source parent | 30,034 |
| Search documents after cutover | 18,919 |
| Patrons | 1 |
| Returned loans accounted for by native verification | 10 |
| Standalone authority rows reported by native verification | 1 |

`verify-koha` checks original bytes, item fields, and circulation by source
key. The script also queries SQLite read-only and independently decodes the SQL escapes in every metadata cell, compares
the original SHA-256 by bibliographic key, and checks the complete multiset
of item–parent pairs. The small CLI regression changes one retained original by one byte and
deletes another. It requires a failing verification and a difference for each
affected number.

The cutover report accounts separately for unsupported borrower columns and
8,318 excluded account offsets in this fixture. The ten returned loans are
retained without patron history. The dedicated Koha cutover also imports
standalone authorities. The reviewed multi-class MariaDB workflow remains a separate milestone.

### Reviewed MariaDB authority from the same snapshot

The independent Python oracle checks the digest of the entire decompressed
member, the declared `auth_header.marcxml` position and the SHA-256 of the XML
after decoding the SQL literal. The full-size Rust rehearsal stages the member,
previews one authority on the CLI, confirms it through an authenticated Staff
session, and checks the native agent and its retained original in SQLite. A
second review must report one unchanged authority. The temporary institution
has zero bibliographic instances, items, patrons and loans after confirmation.

| Evidence | Expected |
| --- | --- |
| SQL member | 149,343,360 bytes |
| SQL SHA-256 | `6eda6caf001b81b022030f39296a9c5b1f590392a99a109068af81e48bbf67f1` |
| Selected XML | 1,244 bytes |
| XML SHA-256 | `c85fe4a37b40a249ca3844cb08c5a538e3a9b6091a9dc9e2280075574921dae7` |

Run from the repository root. Set `ELZEVIR_TEST_KOHA_DUMP` to the local
path of the sanitized gzip listed in `corpus.tsv` when using an external copy.
The full-size rehearsal needs temporary space
for the decompressed dump and its staged copy. The default suite also exercises
the same CLI and Staff workflow with operator-defined table and column names.

```sh
python3 docs/evidence/import-v4/verify.py
cargo test --locked -p elzevir --test staff_import reviewed_mariadb_authority_from_the_full_koha_snapshot -- --ignored
```

### MariaDB catalog dependency review

The pinned gzip has 18,919 distinct bibliographic metadata keys and 30,034
distinct item keys whose parent occurs in the metadata table. The Python
oracle checks the source identities and counts 171,132 other rows. The
full-size test stages this file, requests the catalog class through the CLI
and Staff, compares the reports, and checks that the institution still has
zero instances and zero items. Set `ELZEVIR_TEST_KOHA_DUMP` to the local
sanitized gzip listed in the manifest.

```sh
python3 docs/evidence/import-v4/verify.py
cargo test --locked -p elzevir --test staff_import catalog_dependency_review -- --include-ignored
```

For the same review on a staged member, supply the following plan to
`import mixed-review` with `--class catalog`, or paste it in the Staff
dependency form. The counts measure source identities and parent links.
MARC interpretation and native catalog writes are subsequent operations.

```json
{
  "version": 1,
  "reader": "mariadb_values",
  "descriptions": {"table": "biblio_metadata", "id": "biblionumber"},
  "items": {"table": "items", "id": "itemnumber", "description": "biblionumber"}
}
```

## Identifier detector false positives (step 4i)

Roadmap step 4i measured how often the weighted identifier detectors
(ADR 0013, definition `identifiers-2`) propose a synthetic numeric column.
The full table and the command are in
[detector-rates.md](detector-rates.md); 1,000 columns per line, seeded.

| Column, without an identifier heading | Proposed at 3 / 20 rows | Likely, any size |
|---|---|---|
| Mobile phone, 11 digits | 0 / 0 | 0 |
| Landline phone, 10 digits | 238 / 865 | 0 |
| Phone, 8 digits with hyphen | 270 / 861 | 0 |
| Enrolment, year and 4 digits | 0 / 0 | 0 |
| Enrolment, year and 6 digits | 250 / 863 | 0 |
| Accession, 8 digits in sequence | 0 / 0 | 0 |
| Accession, 10 digits in sequence | 263 / 957 | 0 |
| Retail barcode, EAN-13 789 | 0 / 0 | 0 |

- No column without an identifier heading reached `likely` at 1, 2, 3, 5 or
  20 rows. A chance check digit still adds an ISBN or ISSN candidate, so
  ten-digit and hyphenated eight-digit columns are often proposed and stay
  `ambiguous` for the operator to reject.
- Eight-digit codes without a hyphen are not proposed: the version 3 rule
  keeps ISSN out unless a hyphen, a heading or three distinct valid values
  cover the column.
- Under a misleading heading, B-12 measured 82 and 11 per 1,000 for `isbn`
  over random ten-digit values at one and two rows, and 82 and 8 for
  `issn`. Now `isbn` gives 0, 0 and 1 per 1,000 at one, two and three rows,
  `issn` over compact values 0, and `issn` over hyphenated values 0 at one
  row and 7 at two rows, the expected one in 121 for two passing check
  digits.

## Key discovery at scale (step 4j)

Roadmap step 4j moved key discovery to one pass with buckets on disk
(ADR 0014). The table, the command and the baseline it replaces are in
[key-scale.md](key-scale.md). With the 1 GiB spill budget, the `keys`
reader now finishes every case that version 1 refused, up to 64 tables of
100,000 rows at five columns, with about 27 MiB of memory; past the budget
it reports an incomplete result instead of refusing.

## Holdout evaluation (step 4p)

[holdout.md](holdout.md) freezes the engine at `4f3ac3ac7` with the key and
detector versions, the conversion and scoring scripts, and the blind
protocol. Its non-blind baseline on the synthetic SQLite, OpenBiblio and
SLiMS samples proposes 1 of 50 true relations and no false one: integer
surrogate keys leave most true references with competing parents.

Blind run 1 (2026-12-24), on a 14-table dump made outside the repository
by a chat with no access to Elzevir: 9 relations proposed, all right, out
of 15 (1 preselected, 8 offered for review with their orphans), and the 6
misses left as `ambiguous` with the right parent among their alternatives.
Results, causes and proposals are in [holdout.md](holdout.md).

## A recipe at scale (step 6b)

[scale/README.md](scale/README.md) has the time and memory of staging,
rehearsing, writing and undoing a recipe at 1,000, 100,000 and 999,999
titles, before and after two corrections. A page of a million titles went
from 9.3 s to 0.3 s, and the whole member takes 322 s.
