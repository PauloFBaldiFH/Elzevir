# Reporting Studio continuity guide

This is a snapshot of [main at 1144d08aa](https://github.com/PauloFBaldiFH/Elzevir/tree/1144d08aaf88c0fc1957416fabc9322a97ff36ce).
The last feature in this handoff was **Holdings by Hub**, merged in
[#1455](https://github.com/PauloFBaldiFH/Elzevir/pull/1455) at `29e728f4d`.
Integration into main does not imply a published release.
[PR #1466](https://github.com/PauloFBaldiFH/Elzevir/pull/1466) also contains the original Portuguese handoff.

## Start here

1. Read [AGENTS.md](../../AGENTS.md) and [CLAUDE.md](../../CLAUDE.md).
   Fetch main and check recent commits and open PRs. The previous feature
   branch was already merged. [#1459](https://github.com/PauloFBaldiFH/Elzevir/pull/1459)
   was open at the snapshot and covers clearing My reports filters in one step.
2. Review the [expansion plan](report-studio-expansion.md),
   [report specification](../specs/operations/reports.md) and
   [ADR 0009](../adr/0009-report-studio.md). Open the staff editor at
   `/equipe/relatorios/estudio` and its gallery at `/equipe/relatorios/estudio/modelos`.
3. Treat the [evidence matrix](../evidence/reports-studio/README.md) as historical.
   Its early five-field description and pending categories, favorites and sharing
   entries predate the implementations below. Reconcile each requirement with
   current code and tests before assigning work.
4. If available, consult sections 13, 17 and 18 of the original project brief,
   `MASTER-PROMPT-ELZEVIR-REPORTS.md` in `ELZEVIR-REPORTS-MASTER-PROMPT-EN.zip`.
   The attachment and six reference images may be absent on another machine.
   The milestone and acceptance lists below are self-contained.

**Suggested first task** — verify the cost and totals of the new Hub projection.
Check for subsequent work first. The remaining work has no fixed PR count.

## Design commitments

- Use Elzevir's native BIBFRAME 2.0 entities and relationships. Use Koha for
  behavioral comparisons and MARC21 at the interchange boundary. Cover relevant
  bibliographic classes, properties and relationships as well as circulation,
  patrons, acquisitions and institutional management.
- Keep Rust and SQLite, simple installation and low maintenance costs. Extend
  the shared typed catalog used by blocks, SQL, filters, measures and exports.
  Avoid per-property engines and dependencies without demonstrated need.
- Declare what one row represents, its key, relationship direction, cardinality,
  missing values and units. Use existence checks or separate detail sources
  for repeated relationships. Count each level before joining to its children.
  Use distinct counts only when the metric calls for them.
- Preserve isolated read-only SQL, time, row and byte limits, institution and
  branch boundaries, grant checks and minimal auditing. Use synthetic data.
  Keep real patron data, credentials and report contents out of test evidence.
- Keep keyboard workflows, visible focus, accessible labels and announcements.
  Maintain English and Brazilian Portuguese UI text. Use English for repository
  changes and Portuguese for progress reports to the maintainer.

## Delivered capabilities

The editor supports ordered columns, nested Boolean filters, typed relationships,
term lookup, keyboard and pointer composition, undo and redo. SQL conversion
covers a defined subset and reports unsupported expressions. Existing fixed
reports remain available.

Inventory previews use at most 1,000 source rows and return up to 100 rows.
Live pages can reflect intervening edits. Full block exports use a consistent
snapshot. Preview downloads include CSV, TSV, JSON, ODS and XLSX where permitted.
Applicable full block exports use CSV, TSV and JSON. Check the source contract
before promising a format or a full SQL export. Grouped summaries, count charts,
guided requests and explanations have source-specific limits.

The private library supports saving, concurrent revision checks, history,
editing from an older revision, copying, JSON definition transfers, categories,
favorites, search, filters, sorting and pagination.

### Source map

Block version and SQL name suffix are independent. Check `InventorySource`,
`BlockSource` and `Field` in the [catalog](../../crates/elzevir-app/src/reports/catalog.rs).

| Block version | Source | One row represents |
| --- | --- | --- |
| 1 | `inventory_v1` | An Item with the original five fields, retained for compatibility |
| 2 | `inventory_v2` | An Item linked to Instance, Work and optional Hub |
| 3, 4 | `works_v1`, `instances_v1` | A Work or Instance, including those without Items |
| 5, 6 | `contributions_v1`, `agents_v1` | A contribution or an Agent. One Agent can have several roles |
| 7 | `hubs_v1` | A Hub with a Work presence flag |
| 8, 9 | `work_subjects_v1`, `subjects_v1` | A subject assignment or a catalog subject |
| 10, 11, 12 | `work_languages_v1`, `work_relations_v1`, `instance_identifiers_v1` | A language occurrence, directed Work link or Instance identifier |
| 13, 14 | `work_holdings_v1`, `instance_holdings_v1` | Holdings for one Work or Instance |
| 15 | `hub_holdings_v1` | Holdings for one Hub |
| 101 | `branch_circulation_v1` | An assigned branch with checkouts, returns and local uses in the period |
| 102 | `branch_patrons_v1` | An assigned home branch with registered patrons and patrons active since an inclusive date |
| 103 | `fund_orders_v1` | An authorized fund with allocation, orders, spending and availability in millionths |

Versions 101–103 are scoped block projections. Keep them outside the inventory
SQL registry. Recheck access at execution and delivery. Sharing a definition
never grants the owner's permissions.

### Recent merged work

| PR | Behavior to preserve |
| --- | --- |
| [#1409](https://github.com/PauloFBaldiFH/Elzevir/pull/1409) | A named recipient can open a revision as a draft. A new revision invalidates the grant. Revocation cannot recall copies. |
| [#1411](https://github.com/PauloFBaldiFH/Elzevir/pull/1411), [#1428](https://github.com/PauloFBaldiFH/Elzevir/pull/1428) | Library updates preserve pending filters and selection. |
| [#1429](https://github.com/PauloFBaldiFH/Elzevir/pull/1429) | Last 20 prepared responses for the operator, using `reports.run` and migration 228's partial index. No title, SQL, parameters or results. A prepared download does not establish delivery. |
| [#1438](https://github.com/PauloFBaldiFH/Elzevir/pull/1438) | Recheck access and inspect the exact revision without executing it. |
| [#1441](https://github.com/PauloFBaldiFH/Elzevir/pull/1441), [#1452](https://github.com/PauloFBaldiFH/Elzevir/pull/1452) | Announce pending, unsent and confirmed library changes. |
| [#1444](https://github.com/PauloFBaldiFH/Elzevir/pull/1444) | Native leave warning for local edits depends on JavaScript and browser policy. No autosave. A new preview starts a new baseline. |
| [#1450](https://github.com/PauloFBaldiFH/Elzevir/pull/1450) | Title search ignores accents, case and repeated spaces. Punctuation stays literal. Count authorized matches before paging. |
| [#1455](https://github.com/PauloFBaldiFH/Elzevir/pull/1455) | Hub holdings in the catalog, blocks, SQL, measures, filters, chart and export. Version 7 is unchanged. |

## Remaining work by original milestone

Milestones overlap. Evidence for one feature does not establish completion of its phase.

| Phase | Status and gaps |
| --- | --- |
| 0. Audit and architecture | ADR, plan and executable tests exist. Update the Koha comparison and evidence matrix with an explicit status, test and deviation for each requirement. |
| 1. Catalog and security | Working foundation. Verify cancellation of long operations, adversarial queries and limits under load by route. Close gaps in user-facing cancellation. |
| 2. Library, SQL and templates | Core workflow available. Inventory the initial templates, parameters, management operations and SQL gaps. Distinguish fixed reports from editable templates. |
| 3. Intermediate representation and blocks | Functional editor. Extend types, parameters, operators and relationships with explicit semantics. Verify equivalence, lossless refusals, accessibility and edit conflicts. |
| 4. Analysis and delivery | Exports, aggregation, basic charts, history and sharing exist. Verify or implement configurable series, saved results, protected caching, durable scheduling and a secure results API. Run history stores metadata only. |
| 5. Coverage and qualification | Expand BIBFRAME and operational sources. Measure performance, security, usability, browsers, operating systems, migration and restore. Publish evidence for outstanding requirements. |

### Suggested increments and acceptance criteria

1. **Measure Hub holdings.** The [inventory benchmark](../../crates/elzevir-store/benches/inventory_preview.rs)
   uses `--hubs` for the lightweight presence source. Add a separate scenario
   for version 15, for example `--hub-holdings`. Include empty Hubs and skewed
   populations with many descendants. Record fixture sizes, index plans and
   p50/p95 on the same machine before and after changes. Measure preview and
   full export separately.
2. **Offer a ready-made Hub summary.** Manual aggregation exists. Check whether
   a template has since landed. Reuse `holdings_summary` and `summary_template`
   in [templates.rs](../../crates/elzevir-web/src/report_studio/templates.rs).
   Count Hubs and sum Works, Instances, Items and withdrawn Items. Compare the
   full result with an independent query beyond 1,000 Hubs. Include empty Hubs
   and exclude unlinked Works.
3. **Extend bibliographic coverage by family.** Inventory persisted BIBFRAME
   properties and indexes first. Declare keys, nullability, sensitivity and
   operators. Test empty populations, repeated links, negative filters,
   namesakes, conversion, paging and export.
4. **Complete operational templates.** Compare the original list with the gallery.
   Prioritize most borrowed books with multiple authors and subjects, then
   overdue Items with date and branch parameters. Count events before combining
   repeated links. Check historical categories, different return branches,
   anonymization and revocation. Review chronological and recently cataloged
   books, current loans, returns, renewals, patron registration and activity,
   frequent borrowers, holds, withdrawals, missing identifiers and call numbers,
   classification, content, branch distribution, permitted loan history,
   metadata quality, fines, payments, acquisitions and serials as the domains
   become available. Define the population and scope of institutional measures.
5. **Long runs, charts and saved results.** Start with cancellation and temporary
   file cleanup. Reconcile charts with complete exports. Define access, retention
   and expiry before storing results. Separate institution, account or authorized
   scope, revision, parameters and data freshness. Recheck access on read and
   download. Never reuse broader results for a narrower scope.
6. **Scheduling and API.** Inspect the native scheduler first. Pin revision and
   scope. Cover time zones, daylight saving, restart, missed runs, idempotent
   retries, cancellation and revocation. Define authorization, expiry, auditing
   and cross-institution tests before publication. Keep public access off by default.

These are proposed increments, each potentially spanning several PRs. Confirm
priorities and current coverage before starting one.

## Acceptance checklist from the original brief

Use independent synthetic fixtures with hand-calculated answers or reference
queries. Record the test name and outcome for each case. This list describes
the verification target, not a claim that every case passes.

1. Build, order, save, run, reopen, edit and export an Item report. Compare rows and types with manual SQL.
2. Count loans with multiple authors and subjects. Distinguish event counts and distinct Works.
3. Test nested overdue conditions, inclusive dates, NULL and branch parameters.
4. Check monthly totals, historical and deleted categories, anonymization and separate issue and return branches.
5. Round-trip supported SQL through blocks with preserved order and parameters. Explain refusals and retain the text.
6. Reject incompatible sockets and tampered JSON. Exercise keyboard editing, undo, redo, reload and concurrent revisions.
7. Verify read-only execution, forbidden statements, schema and function access, scope bypass attempts, expensive queries and cancellation.
8. Exercise restricted, single-branch, personal-data-limited and administrative accounts. Revoke rights across URLs, API, files, charts, cache and schedules.
9. Export 30,000 rows without a giant DOM. Check separators, quotes, newlines, accents, dates, leading zeros and formula-like text with an independent reader.
10. Reconcile charts across pages with multiple series, explicit totals, empty results and incompatible types.
11. Test scheduling through restart, daylight saving, missed runs, retries, cancellation, revocation, duplicate prevention and expiry.
12. Isolate cached results by revision, parameters, scope and lifetime. Show snapshot time and data refresh.
13. Measure WAL, memory and latency alongside checkout, return and search. Simulate disk failure and verify cleanup.
14. Exercise desktop, keyboard, light and dark themes, screen readers, Chromium and Firefox where available. Capture evidence.
15. Upgrade an existing installation. Preserve fixed reports and settings. Verify backup and restore without reviving expired results.

### Regression fixture for Hub holdings

The source is `hub_holdings_v1`, keyed by `hub_id`. Total Items include
withdrawn Items. Full JSON scope is `full_hub_holdings`. The test
`hub_holdings_count_each_level_once_including_empty_parents` includes an
unlinked Work with an Item that must not contribute.

| hub_id | work_count | instance_count | item_count | withdrawn_count | has_items |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 3 | 4 | 5 | 2 | 1 |
| 4 | 1 | 1 | 0 | 0 | 0 |
| 6 | 0 | 0 | 0 | 0 | 0 |

Expect **3 Hubs, 4 Works, 5 Instances, 5 Items and 2 withdrawn Items**.
A separate Portuguese Chromium run without JavaScript exported one Hub with
2 Works, 5 Instances, 1,103 Items and 110 withdrawn Items, plus one empty Hub.

## Code map and verification

| Location | Responsibility |
| --- | --- |
| [Application reports](../../crates/elzevir-app/src/reports/mod.rs) | Catalog, block definitions, SQL conversion, summaries and guided interpretation |
| [Store reports](../../crates/elzevir-store/src/reports/mod.rs) | Projections, SQL authorization, limits, compiled runs, private ownership and sharing |
| [Studio routes](../../crates/elzevir-web/src/report_studio/mod.rs) | Grants, editor, templates, run history, circulation, funds and transfers |
| [Page of the blocks](../../crates/elzevir-web/src/report_studio/editor.rs), [its script](../../crates/elzevir-web/assets/elzevir-report-page.js) | Opens, saves, and runs the reports of the catalog as blocks |
| [Studio script](../../crates/elzevir-web/assets/elzevir-reports.js) | Library state, templates, the query in SQL, and the form of circulation, patrons, and funds |
| [Template data](../../crates/elzevir-web-templates/src/staff_reports.rs) | Studio, gallery and history templates with English and Brazilian Portuguese Fluent resources |
| [Population tests](../../crates/elzevir-store/src/reports/population_tests.rs), [HTTP tests](../../crates/elzevir/tests/report_favorites/mod.rs), browser scripts of the [blocks](../../e2e/report-page.mjs) and of [the rest of the Studio](../../e2e/report-studio.mjs) | Independent data checks and complete user journeys |

Start from a clean worktree. Preserve other contributors' changes. For the
suggested benchmark, check for an existing branch before creating one.

```bash
git status -sb
git fetch origin main
git log -5 --oneline origin/main
gh pr view 1459 --json state,mergeStateStatus
gh pr list --search "studio OR reports"
git switch -c perf/studio-hub-holdings origin/main
python3 -I tools/pr-integration.py overlaps crates/elzevir-store/benches/inventory_preview.rs docs/evidence/reports-studio/
```

Follow current repository instructions for the temporary branch handoff, test
first, draft PR, merging current main and removing the temporary handoff before
review. Keep this permanent guide separate. Preserve published migration order.
Verify the final merge rather than assuming a green check means integration.

```bash
cargo test --locked -p elzevir-store --lib population_tests
cargo test --locked -p elzevir --test patrons -- report_favorites inventory_studio_checks
cargo fmt --all --check
cargo deny check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo test --locked -p xtask --features i18n-gate-tests i18n::
cargo nextest run --workspace --all-targets --locked --no-fail-fast
cargo test --doc --workspace --locked
```

In `e2e/`, run `npm run report-page -- ../target/debug/elzevir chromium`, and
the same with `report-editor` and `report-studio`. Each starts its own library
with fictional holdings. Repeat changed paths in Brazilian Portuguese, by keyboard and
without JavaScript where applicable. Consult the evidence matrix and CI for
setup. Do not depend on temporary files from a previous session.

**Evidence for #1455 only.** The run passed 18 population tests, nine localization
tests and 5,126 Nextest tests with 11 skipped. Documentation tests, formatting,
Clippy, dependency policy, xtask checks and all four GitHub checks passed.
Recheck the current revision before reporting new results.
