# Optional AI assistance in Elzevir

> **Status (Paulo, 2026-12-21).** The plan in force is the one under
> "Approved plan" below, decided in
> [ADR 0028](../adr/0028-one-assistant-with-typed-tools.md). The line of
> increments IA5 to IA13 is closed: what it delivered stays on `main`, and
> no increment is added to it. Everything from "IA0 decision for review"
> down is the record of that work.

## Approved plan: one assistant in stages E1 to E9

An audit of the assistant ran `main` at `cb003814` with the fictional
rehearsal package. Photo capture is the one real use of a model. The
catalog chat and the guided search are a grammar of phrases: of 16
ordinary first questions, 3 brought a useful answer. The plan replaces
the growth by phrase with one assistant whose model chooses among typed
tools that Elzevir runs. Its contracts are in the
[assistant specification](../specs/interface/assistant.md).

| Stage | Priority | Delivers | Pull requests | Needs |
| --- | --- | --- | --- | --- |
| E1 | P0 | ADR 0028 and the assistant specification | 1 | Paulo's approval (given) |
| E2 | P0 | Model layer: turns, tools, reading by events, model listing, connection probe | 2 | E1 |
| E3 | P0 | AI Center: key by screen, providers, models, functions, limits, consumption, diagnosis, first run | 3 | E2 |
| E4 | P0 | Conversation about the catalog and the system: side panel, service, tools, scenario suite | 4 | E2, E3 |
| E5 | P1 | Patrons and circulation, read only, resolved locally | 2 | E4 |
| E6 | P1 | Proposals and the first assisted operations | 3 | E4, E5 |
| E7 | P1 | Assisted cataloging: more fields from photographs, subjects matched to authorities | 2 | E2, E3 |
| E8 | P2 | Reports through the Report Studio | 2 | E4 and the engine of ADR 0027 |
| E9 | P2 | Cost and validation with people | 1 or 2 | E4 |

### E2. Model layer

- **Scope.** Messages with roles. Tool definitions and tool calls in
  `chat-completions` and `anthropic-messages`. Reading the answer by
  events. Model listing. A probe of connection and of capabilities (tool
  calling and image). Token usage. Size limits by kind of request. A
  short queue in place of the busy refusal. A simulated provider for
  tests.
- **Crate.** `elzevir-ai`.
- **Accepted when** the capture tests pass unchanged; a dialogue of three
  turns with two tool calls works in both protocols against the simulated
  provider; a malformed, truncated or oversized answer, or one naming an
  unknown tool, is refused with a typed error; the parser has a fuzzing
  target.
- **Pull requests.** Turns and tools; then events, listing and probe.
- **Out.** Elzevir's own tools, screens, and adapters per brand.

### E3. AI Center

- **Scope.** The secret store. Provider presets. Key: save, replace,
  remove, test. Model list and free text. Three uses. Functions on or
  off. Daily limit per institution and per operator. Usage by function,
  in tokens. Diagnosis on the screen. Guided first run. Applying without
  a restart. The permission to use the assistant. The lock in the server
  file. History of changes.
- **Crates.** `elzevir-app`, `elzevir-store`, `elzevir-web`,
  `elzevir-web-templates`, `elzevir`.
- **Accepted when** a library goes from nothing to AI on by the screen,
  against the simulated provider, with no file and no restart; a test
  looks for the key's value in HTML, logs, audit and diagnosis and does
  not find it; replacing and removing work; a profile by file and
  environment variable still works and has precedence; a reached limit
  refuses with its explanation; `check-entries` and `check-terms` pass.
- **Pull requests.** Secrets, profiles, usage and the migration; then
  the provider, model and function screens; then consumption, diagnosis
  and first run.
- **Out.** Prices in money, the operating system's key vault, local
  models.

### E4. Conversation about the catalog and the system

- **Scope.** The conversation service, with up to four steps a turn. The
  search tool over the typed search, in the staff scope, with the
  approximate mode as a fallback. The record tool, from the record
  projection of pull request 1514, with editions, Items, availability
  and location. Help tools over the screen registry, the choice
  registry, the glossary and the help topics. The side panel with the
  answer arriving as it is written, Stop, cards, "what I understood" and
  the context tag. The path without a provider. Audit of each turn,
  without text. A frequency limit. Removal of the phrase chat route.
- **Crates.** `elzevir-app`, `elzevir`, `elzevir-web`,
  `elzevir-web-templates`.
- **Accepted when** the scenario suite passes, judged by criteria and
  not by matching text; a record with planted instructions changes
  nothing; with no provider the panel offers local help; a provider that
  drops in the middle of an answer does not hold the screen; the privacy
  policy states what is sent. Exit class: N2, awaiting N4.
- **Pull requests.** Service, search and a minimal panel; then cards,
  "what I understood", context, events and Stop; then help about the
  system; then the scenario suite, removal of the old route and the
  staff guide.
- **Out.** Patrons, operations, reports, and the OPAC.
- **Delivered** on 2026-12-22 (pull request 1647), with a fifth part asked
  by Paulo that day: whether a person may use a key of their own (item
  2.11 of the specification).

### E5. Patrons and circulation, read only

- **Scope.** A local patron picker in the panel, and the open patron
  record as context. The patron situation tool, which returns to the
  model only a reference, counts and dates. The Item situation tool. The
  fixed counters of the desk. Cards drawn locally. The consultation in
  the patron's History.
- **Accepted when** what goes to the provider, captured at the simulated
  provider, holds no value of the personal columns of the test patron;
  without permission the answer is the refusal that explains; a
  reference of one conversation is not valid in another.
- **Pull requests.** Picker, patron situation and cards; then Item and
  counters.
- **Added.** The library decides whether the assistant takes questions
  about patrons at all, and that choice starts off (item 2.12 of the
  specification).
- **Chosen in the second part.** The Item is found by its barcode, as the
  search field does with a scan. The counters are the ones that the hubs
  of Circulation and Patrons show, with their permissions, so there is no
  second list of them to keep.
- **Out.** A search for a patron by name made by the model, edits, and
  reading history.

### E6. Proposals and assisted operations

- **Scope.** The proposal mechanism of the specification. First
  operations: renew the loans of a patron; edit a field of the open
  record; add a subject with the authority validated by role. Second
  group: correct an authority's name, with the warning of its scope, and
  prepare a publication in the repository.
- **Accepted when** confirming twice executes once; a proposal that
  expired, belongs to another operator, or was built on a changed state
  is refused with its explanation; a typed "yes" executes nothing; each
  execution shows in the History of its entities; circulation refusals
  are those of the existing command. A circulation rule that changes
  needs a scenario on the oracle first.
- **Pull requests.** Mechanism and renewal; then catalog edits; then the
  second group.
- **Chosen in the first part.** No table for proposals: what makes a
  confirmation safe is the command, which writes what was shown or
  refuses. The focus stays on the question and does not go to Confirm.
- **Out.** A patron's personal data by value, loan rules, categories and
  other configuration, fines and money, batches without a checked list,
  deletions.

### E7. Assisted cataloging

- **Scope.** A wider closed schema: edition, place, publisher and date
  of publication, extent, series and language, each field marked as read
  from the photograph or suggested. Subject suggestions from a
  photographed table of contents or back cover, matched to existing
  authorities. The suggestion by ISBN comes after the Z39.50 and SRU
  sources. Use of the AI Center's profiles and usage record.
- **Accepted when** a field outside the schema is refused; nothing is
  saved without approval; a subject with no matching authority appears
  as text to check, never as a link; the MARC round trip of the new
  fields is tested.
- **Pull requests.** Schema and station; then subjects.
- **Out.** Automatic approval, automatic classification as a final
  value, local models.

### E8. Reports through the Report Studio

- **Scope.** Find a saved report. Open a report with parameters. Prepare
  a Studio definition that the Studio's compiler validates and the
  person checks in the editor before running.
- **Accepted when** the assistant never sends SQL; an invalid definition
  is refused by the Studio's compiler; the Studio's permission and
  report branches are respected; a result with personal data does not
  return to the model.
- **Needs** the contracts of the new engine
  ([ADR 0027](../adr/0027-compiled-report-queries.md)) and its editor.
  This stage anticipates none of them.

### E9. Cost and validation with people

- **Scope.** Prompt caching where the provider offers it. A budget per
  person. The script and material of a session with people who use the
  system, and the adjustments it asks for.
- **Accepted when** the cost of a turn falls against what E4 measured,
  with the number before and after, and the session has its record.
- **Cost, measured without a provider** by
  `crates/elzevir/tests/assistant_cost.rs`, with the real instructions and
  tools, two rounds of tools in each question, bytes in place of tokens
  and the dearest reading of a cache (a tenth of the price). Against
  sending everything at the full price, what the model reads costs 51% in
  the first question, 13 to 15% in the next ones, and 33% once the oldest
  turn leaves the conversation. A question answered with no tool, or
  asked more than a few minutes after the last one, gains less, or pays
  up to a quarter more for what it writes to the cache. A real provider
  was not measured.
- **The budget per person** is the daily limit per operator that E3
  delivered. A limit in tokens waits for a library that needs it.

### Rules of every stage

Each pull request starts from the `main` of the moment, checks overlaps
with `tools/pr-integration.py overlaps`, brings the specification before
the code and a failing test before the change, has text in English and
in Brazilian Portuguese, keeps its handoff file until the last commit,
and states its exit class. No stage adds a phrase family.

### Pull request 1514

Pull request 1514 (IA5e) stayed a draft (Paulo, 2026-12-21). Stage E4
took its record projection and its recheck as the body of the record
tool and did not publish its phrases. With that part of E4 on `main`
(pull request 1647), it was closed, with credit, on 2026-12-22.

### Put off

An assistant for the public in the OPAC and saved conversations (P3).
Semantic search, local models, an adapter per provider brand and the
operating system's key vault (deferred, with the reasons in ADR 0028).
Operations without confirmation and training with the library's data
stay out, as before.

## Record of the increments IA0 to IA13

The sections below record the work delivered between 2026-12-03 and
2026-12-21, as it was written at each increment. They describe behavior
that is still on `main` and are kept unchanged, so links to their
headings stay valid.

## IA0 decision for review

At `3153ad5a` the first useful delivery is a validator for a bibliographic proposal. A cataloger should eventually be able to photograph a title page, compare what was read with the catalog and an external source, correct one value, and approve the result through ordinary cataloging. The first PR that enables a provider must still let that same cataloger work with the network disconnected. Reporting, search and other uses can share the provider transport. Each module owns the meaning of its inputs, its permissions and its commands.

This plan proposes an independent infrastructure track. The global schedule places the general assistant after Phase 12, while the catalog specification already defines an optional capture station. Review of IA0 settles the scope of early infrastructure. Opening the general assistant to staff or changing another phase's schedule requires agreement with the owners of that phase. [Reconstruction strategy](03-reconstruction-strategy.md) · [Capture station design, §§16–17](../UI_BIBFRAME_INTERACTION_SPEC.md)

## What can be reused now

| Area | Evidence on main | Consequence for implementation |
| --- | --- | --- |
| Bibliographic model | The generated LC ontology and vocabularies live in `elzevir-data`. The catalog represents descriptions, typed identifiers, contributions, subjects and relationships. `catalog::NewRecord` keeps Work, Instance, Hub links and Items distinct. | For each supported proposal property, identify its native target, repeatability, value type and vocabulary. Check those choices against the pinned ontology and the command that accepts it. Expand the permitted subset as each mapping gains tests. [Model](../specs/catalog/bibliographic-model.md) · [Coverage](../specs/catalog/complete-bibframe.md) · [ADR 0003](../adr/0003-complete-bibframe.md) |
| Deterministic catalog rules | `elzevir-domain/src/catalog.rs` implements ISBN validation and normalization. Editing, matching, call numbers and role-sensitive authority links have application contracts. | An AI suggestion cannot establish a local identity, invent a barcode or assign circulation status. Resolve candidate IDs on the server. Use the institution's configured classification and author tables where available. [Call numbers](../specs/catalog/call-number.md) · [Authorities](../specs/catalog/authorities.md) |
| External sources | `elzevir-app/src/drafts.rs` defines `DraftQuery`, `DraftSource`, per-source outcomes and approval. `Draft.record` is a MARC record. `approved` maps incoming MARC into a native command. `DraftQuery` deliberately permits a bad ISBN check digit for manual searches. | The proposed P0 lookup port already exists. Use it for configured SRU and Z39.50 lookups. Reject a bad photographic ISBN before querying, while preserving the manual behavior. Native AI proposals need property-level evidence that the current draft cannot carry. [Draft sources](../specs/catalog/draft-sources.md) · [MARC mapping](../specs/catalog/marc21-mapping.md) |
| Composition and persistence | The binary wires source clients and configuration. The web receives application ports. Store mutations run through the institution's writer, with existing audit and indexing mechanisms. SMTP configuration already resolves a server-side environment reference. | Keep networking in a boundary crate, secrets in server configuration, and writes in the reviewed application command. No AI database, inference process or startup connection. [Layers](../../tools/layers.json) · [Writer and institutional isolation](05-implementation-decisions.md) |
| Discovery, reporting and import | Search has typed application queries and a Tantivy adapter. Reporting Studio has a typed block definition, SQL conversion diagnostics, an isolated bounded preview and permission checks. Universal import has its own preview, identity, recipe and confirmation rules. | Use the same scoped query, preview and export as the respective module. Cross-entity circulation analytics and import recipes require their owners' contracts. Never send a dump, query the operational database from a model, or import directly from a response. [Search](../specs/catalog/search.md) · [Reporting ADR](../adr/0009-report-studio.md) · [Universal import](../specs/catalog/universal-import-v4.md) |

The workspace contains `elzevir-sources`, search, web/templates and the binary. Its manifest and layer list contain no `elzevir-ai`, `elzevir-enrich`, `elzevir-names` or `elzevir-quality` crate at this revision. The existing authority search is a separate port. Published BIBFRAME input in an import workflow does not establish a configured remote BIBFRAME draft source. Add each source only when a real adapter and a supported input contract exist.

## Dependencies to revisit

These observations are dated 3 December 2026. They describe visible branches and PRs. Recheck their status and changed paths before selecting the next increment.

| Work in progress | Shared surface | Independent work while the dependency is open |
| --- | --- | --- |
| [#401](https://github.com/PauloFBaldiFH/Elzevir/pull/401), Report Studio | SQL conversion, studio UI and analytical catalog planning. Current preview covers the bounded `inventory_v1` item projection. | Work on IA1. Revisit IA6 when a released typed catalog can express the particular question, including joins and aggregation at the correct grain. A planning document alone cannot enable a query. |
| [#402](https://github.com/PauloFBaldiFH/Elzevir/pull/402), Koha migration and ended holds | Migration, writer/schema and circulation evidence | Keep circulation decisions and migration out of the first integrations. IA1 validation can use fictional native examples. |
| [#399](https://github.com/PauloFBaldiFH/Elzevir/pull/399) and [#241](https://github.com/PauloFBaldiFH/Elzevir/pull/241), operations and panel | Binary composition, local administration, backup, panel and dependency files | Keep administrative screens and secret/backup policy with their owners. Check the precise changed files before registering a new crate or changing the lockfile. Review independent contracts while an overlap remains. |

Before each PR, fetch main, record its SHA and CI result, check all open PRs and recent branch activity, and compare affected paths and symbols. Record an actual overlap here with its owner/PR, release condition and available independent task. Start a dependent increment from the merged predecessor. Keep one reviewable delivery per PR. Recheck main and integration tests after concurrent changes. A regression introduced by a PR keeps it open.

### IA1 implementation review

IA0 merged in `c69a4bce` after the circulation changes from #402. The
[proposal contract](../specs/catalog/ai-proposals.md) covers a Work title,
ordered agent headings and Instance ISBNs. The new workspace member uses
existing dependency versions. Its generated lockfile entry is independent
of the panel packages in #399. Public draft consumers, binary composition
and staff screens are outside this increment. IA2 depends on the IA1 merge
and a fresh review of the server configuration and transport owners.

### IA2 provider increments

At `6cbce1ed`, IA1 is on main and #399 still edits the server configuration
and binary manifest. IA2a implements the independent [text wire formats](../specs/catalog/ai-provider-formats.md)
for Chat Completions and Messages, including bounded replies and usage.
IA2b can test a real HTTPS transport against simulated servers after IA2a
merges. Recheck #399 before wiring credentials or administrative settings.
Image capabilities and measured photo budgets require a subsequent multimodal
exchange before integrating the catalog pipeline.

### Functional reference and current dependencies

After IA2a merged in #406, the [Nexus functional review](ai-assistant-functional-review.md)
compared the earlier staff assistant with each planned integration. Use its
acceptance cases for grounded links, scoped follow-ups, native report previews,
idempotent approvals and provider failures when the owning increment starts.
The review at `2e8154a3` found #399 integrated, with #401 (Reporting Studio)
and #241 and #412 (panel and backup recovery) open. IA2b can now assess the merged server configuration.
The native application and writer retain authority over every operation.

### IA2b transport review

At `4649c360`, IA2a and the Nexus review are integrated. The Reporting
Studio planning change in #401 has landed. A second check at `9f565d3c` found
#415 and #412 integrated and #241 confined to separate panel work. The [HTTPS transport](../specs/catalog/ai-provider-formats.md)
uses the async HTTP stack already present after #399. One institution can
share one bounded client. TLS tests cover local cancellation, deadlines,
redirect refusal, body limits and protocol-specific authentication with
ephemeral credentials. The next integration must own client lifetime,
resolve the institutional secret on the server and keep a disabled or
unconfigured installation offline. Photo budgets remain a separate increment.

### IA2c vision exchange and pending configuration

At `20db9086`, #416 delivers HTTPS and the institution service composition
in the binary entry point overlaps the open panel PR #241. Defer the shared
client lifetime and secret-resolution wiring until that surface is available.
The independent [photograph exchange](../specs/catalog/ai-provider-formats.md)
uses explicit vision capability, sanitized JPEG pixels and the same bounded
transport. At `3b51c3bf`, the backup changes from #417 and #418 were merged
and #419 was confined to the panel. Staff capture, on-disk
configuration and catalog writes remain future integrations. Recheck all of
these dependencies before selecting the next increment.

### IA3a reading a photographed publication

IA2c merged in #421 with all seven checks passing. At `4dc6d1f4`, #241 still
touched institutional server composition. Leave secret resolution and client
lifetime there for a later increment. The [catalog photo reading](../specs/catalog/ai-proposals.md#reading-catalog-photographs-ia3a)
can use the existing vision client and native proposal validator independently.
A second check at `7ff50790` found #419 merged, #422 limited to the panel
and the new main CI running. No existing catalog or draft-source contract
changes. The next catalog step is to use validated ISBNs to find local
candidates and compare configured source results, retaining their separate
provenance. Staff access and approval still depend on server composition.

### IA3b ISBN lookup for capture review

At `6ca7c91f` the photo reading from #423 is on main. The open #241 still
owns changes to server composition. The independent [ISBN lookup](../specs/catalog/ai-proposals.md#comparing-a-selected-isbn-ia3b)
takes one ISBN from the reading and uses the existing draft-source port.
The scanner returns only the oldest owner of an ISBN. Capture review needs
to see competing editions, so a bounded staff read uses the same SQLite
match keys. The scanner, manual draft search, matching rules and schema
keep their existing contracts. No model participates in comparing identifiers.
On recheck, #424 covered backup recovery and #425 covered Reporting Studio;
neither touched the capture changes. CI for the base was still running.

The next catalog increment can compare fields for a selected candidate and
identify unresolved values before considering any gap-filling request. Server
composition, staff authorization and the capture screen remain dependencies
for exposing the combined workflow.

### IA3c field comparison for one selected edition

At `5741bbf9` #427 was on main with all seven PR checks passing. The #443
circulation changes and the recovery work had landed by `88f8572b`; its
main CI was running. #241 still owns the server composition changes.
The [field comparison](../specs/catalog/ai-proposals.md#field-comparison-after-selecting-an-edition-ia3c)
takes the validated photographic fields through the domain layer. It compares
one selection from the lookup, with an ordinary catalog read or the native
mapping of an exact external match. No source is contacted again.

A workspace search found the capture lookup is the sole constructor of
`SourceCandidate`. It now supplies a compact native description for review.
The source port, manual search, protocol adapters, approval mapping and
catalog reader keep their signatures. Existing binary and web clients use
the ordinary drafts. There is no new crate dependency or storage format.

The next catalog increment can use the missing-field statuses to bound an
optional suggestion. Conflicts require operator review. Permission checks,
secret resolution and the staff interface still belong to server integration.

### IA3d optional suggestions for reviewed gaps

At `ef0f3da6` the comparison from #446 was on main, with its CI running.
A second check at `2d1e5344` found #447 and #448 integrated and the main
CI running. On resuming at `91ee3f01`, all seven checks for #446 had passed.
The new main baseline had a failing due-notice Python test and a failed
Windows x86-64 test job. #241 still touches server composition. The independent
[gap-suggestion exchange](../specs/catalog/ai-proposals.md#optional-suggestions-for-gaps-ia3d)
uses the existing institution text transport. The application comparison is
the only workspace constructor of `CaptureReview` and now retains the
selected ISBN. A small domain request carries only this identifier and the
missing Work properties across the existing layers. Completed suggestions
remain separate from the photograph and the selected source values.

Before exposing capture to staff, recheck institutional configuration and
client lifetime, permissions at dispatch, and review and approval through the
ordinary catalog commands. The comparison and optional suggestion do not
require a provider at application startup.

## Draft compatibility decision

Inventory every consumer with a reference search before proposing a public API change. At this baseline that includes the source clients and query translators, the binary CLI and logged source wrapper, the web state and staff capture station, the authority source's shared query/outcome types, and their integration tests. Also check protocol server uses of shared draft fields. The manual CLI and web searches must retain per-source paging, partial failure, timeouts, labels and original MARC approval. Capture their existing outputs before modifying a boundary. [Draft port](../../crates/elzevir-app/src/drafts.rs) · [Source adapter](../../crates/elzevir-sources/src/lib.rs) · [Capture station](../specs/catalog/capture-station.md)

IA1 can validate native proposals without changing that port. IA3 can call the existing lookup port as a consumer. Before the station accepts an AI result, review the smallest additive application contract that can carry typed proposals through the common capture workflow. Specify how native approval reaches matching, including duplicate ISBNs, marks and audit, without manufacturing a MARC original. Retain the original bytes for actual MARC sources. If a single port requires a public change, document the alternatives against UI §17, prove all current consumers and serialized inputs compatible, and land that change separately. A second search protocol, a universal agent trait and a new MARC intermediary are outside the proposal.

## Proposed increments and acceptance evidence

Each row is a review unit. Split a row at a real interface boundary when its tests or changes would be too large for one PR. IA0 through IA4 form the catalog path. After IA2, a module-specific read-only integration can advance independently when its own dependencies are integrated. Prioritize IA7 over IA6 if the analytical catalog is still under development.

| Increment | Expected files and prerequisites | Evidence required for review |
| --- | --- | --- |
| IA0 · Architectural inventory | This document in `docs/architecture/` | Compare the plan with current source, open work and CI. Identify a viable first increment, named dependencies and tests for each later delivery. |
| IA1 · Proposal validation | Proposed `crates/elzevir-ai/{Cargo.toml,src/lib.rs}`, validation module and fixtures, workspace manifest, lockfile, layer entry and parser fuzz target. Start with domain/data reads. | A fictional title page yields a validated Work title, ordered contributions and an Instance ISBN. Reject unknown or unsupported properties, wrong domain/range, cardinality, invalid identifiers, excessive depth/count/bytes and truncated JSON. Bound the input before parsing. Assert proposals cannot set local operational fields or claim their own provenance. No network or writes. |
| IA2 · HTTPS adapters | IA1. Provider modules in the new crate, minimal binary configuration and existing example config when available. Check existing `ureq` and TLS settings, dependency policy and the current official API docs. | Simulated Chat Completions and Anthropic Messages servers cover text, images where supported, response limits, invalid JSON, authentication failure, 429, 5xx, timeout, cancellation and optional usage counters. A provider with only text support refuses photos before sending. An unconfigured installation makes zero provider calls. |
| IA3 · Catalog pipeline | IA1–2. Application draft lookup, ISBN validation, matching and composition in the binary. Approve the native draft boundary separately if needed. | Read CIP/title page first. Validate ISBN, search for a local duplicate and query configured sources. Send only unresolved fields to the model. A complete source causes zero gap-filling calls. Surface disagreements side by side. Timed-out sources leave a reviewable partial result. Tests distinguish photo, named source and suggestion per value. |
| IA4 · Staff capture and administration | IA3, stable capture and configuration surfaces. Web, templates, Fluent packs, binary wiring and application approval. | Staff can cancel, edit, reject or approve individual fields by keyboard. Test focus restoration, English and pt-BR, duplicate matching, stale revision, denial after permission loss, and audit marks on approved values. Verify via browser and writer tests that cancel/drop creates no records and no key reaches the browser. |
| IA5 · Contextual assistance | IA2, staff session and scoped documentation. Web and app read paths. | Given a focused block or error, show a relevant documented procedure and a link the operator can open. Missing documentation yields an explicit limitation. Test cross-user isolation, hostile text and revocation. The librarian initiates any existing action. |
| IA6 · Reporting Studio | IA2 and a released analytical catalog for the requested fields. Use `elzevir-app/src/reports`, native web editor and store preview/export. | A supported request opens editable blocks, round-trips to the same definition and yields expected counts in a synthetic dataset. Test duplicate-producing joins, truncation and out-of-scope fields. Preserve unsupported-conversion diagnostics, SQL sandbox and download grants. Explain authorized aggregate results using values computed by the engine. |
| IA7 · Discovery | IA2, typed search and existing visibility scopes. Application search → Tantivy via its normal port. | Translate text into inspectable filters. Compare results with the equivalent manual query. Hidden deposits, restricted files and patron data stay outside the caller's projection. Unsupported expressions can return to ordinary search. |
| IA8 · Bibliographic quality | IA2 and an identifiable deterministic finding with stable field references. Integrate with the owner of that finding. | Given a known inconsistency, show the original finding, evidence and a reviewable correction. On a clean control record show no invented finding. A dedicated quality engine remains a dependency for broader coverage. |
| IA9 · Batch proposals | IA8 where findings drive selection, existing `elzevir-app/src/batch/mod.rs`, preview, permissions and writer. | List selected records, old/new values, provenance and counts. Test partial selection, rejection, changed revisions and duplicate submission. Commit only confirmed changes with native audit and recovery semantics. |
| IA10 · Institutional content | IA2 and an actual editable page, notice or template with an authorized preview and publisher. | A staff editor can review a proposed text in the existing preview. Escaping, access checks, cancellation and confirmation are tested. No model-generated executable markup or publication as a side effect of generation. |
| IA11 · Authority reconciliation | IA2 and established authority/enrichment contracts. Reuse authority sources, local roles and IDs. | Test homonyms, conflicting dates, incompatible roles, identifiers and ambiguous names. Only confirmed matches reach normal linking commands. External providers require configured sources and terms. Revisit absent enrichment/name modules when their owners deliver them. |
| IA12 · Operational assistance | IA2 and the specific approved circulation, patron, acquisition or communication workflow. | Explain a policy or an aggregate indicator using synthetic records and native results. Prove fines, eligibility, holds and due dates are identical with the assistant enabled, disabled or unavailable. Record parity dependencies in the corresponding specification. |
| IA13 · Consolidation | Integrated capabilities only. Module specs, operator docs, end-to-end, accessibility and performance tests. | Exercise a fresh offline installation and a configured one, permission changes, provider outage and cross-institution isolation. Measure latency, peak memory, calls and bytes for a representative catalog request. Publish supported capabilities, recovery instructions and outstanding dependencies. |

## Security, operating budget and review

- Authenticate the staff action and check the institution and module grant before gathering context, sending data, revealing results and approving a write. Keep provider credentials server-side, referenced from institution configuration. Mask diagnostics and Debug output. Test rendered pages, failed requests, exports and backup policy with synthetic sentinel secrets. Keep prompts, response bodies, images, credentials, session tokens, patron identifiers and individual reading history out of logs.
- Application instructions, staff input and external evidence have distinct roles. A model may propose typed values. A server-side validator assigns provenance from the actual pipeline stage, offers readable conflicts and independently checks supported values and IDs. Proposals have no filesystem, SQL, command or unrestricted web tools. Use synthetic adversarial documents in tests to verify those boundaries.
- Configure the protocol separately from the free-text model and endpoint. Enforce production HTTPS, certificate checks, approved destinations and address checks at connection time. Block credentials in URLs, private or metadata destinations, and credential forwarding on redirects. Keep loopback simulation confined to injected test transport. Document provider retention terms before enabling a provider for an institution.
- Before IA2 lands, measure a representative title-page request and set documented caps for photos, encoded/decoded bytes, output tokens, wall time and concurrent calls per institution. Test the exact boundary and one over it. Discard temporary photos on completion, cancellation or error. A separately approved cover may go through the normal cover workflow. Avoid automatic retries after an ambiguous billable submission. Record provider-reported usage separately from estimates. No persistent prompt cache or provider call on ordinary startup, navigation or search.
- Write an audit event for authorized assistance and link an approved edit to the existing writer audit. Include actor, institution, operation, provider/model, outcome, time, bounded usage and approval evidence. Apply native retention and access controls. Protect bibliographic evidence and confidential source text from diagnostic capture. Model output cannot create rights or grant access to a record.
- For each code PR, start with the owning specification and a failing test. Use synthetic fixtures, bounded parsers with fuzz targets, a simulated server and offline integration tests. Check both the new path and all existing consumers. Keep the workspace gates for formatting, Clippy, nextest, dependency policy, xtask, browser and platform tests. Report the base and head, paths, new dependencies and reasons, test evidence, remaining limitations and any untested behavior.
- Record a new architectural decision only if a proposed change actually alters a settled boundary. Public draft compatibility, provenance persistence, provider secret handling and expansion of the analytical catalog each need evidence in the owning specification before code. Local inference, unattended mutations, a parallel reporting engine and training on institutional data are outside this roadmap.

### IA4 native approval boundary under review

On main at `654b66b2`, IA3d (#455) is integrated. Open work covers server/TUI
composition (#241), Reporting Studio (#456), backups (#457) and catalog
availability (#459). The [native approval contract](../specs/catalog/ai-proposals.md#native-capture-approval-ia4-contract-for-review)
is an independent review before changing the staff capture station. Once
accepted, implement deterministic field selection and its application tests
first. Writer confirmation and staff UI depend on that result.

### IA4 final ISBN match review

At `0f550452`, #462 supplies the validated native preview. Catalog
availability work (#459) touches the shared application catalog module.
The confirmation command and its consumers need a fresh compatibility
review when that work lands. Independent work on the
[final ISBN match read](../specs/catalog/ai-proposals.md#reviewing-matches-for-the-final-identifiers)
uses the existing SQLite match keys and read pool. The next writer change
must reread the snapshot inside the savepoint, check the staff grant and
distinct-edition decision, and commit creation, attribution, effects and
the retry receipt together.

### IA4 writer confirmation

At `2d5f57d4`, #463 was integrated with seven passing checks. Open changes
to the staff catalog toolbar, Reporting Studio, backups and TUI use other
paths. [Transactional confirmation](../specs/catalog/ai-proposals.md#transactional-confirmation)
uses the typed single writer and ordinary catalog creation. Its additive
migration stores an institution binding and immutable retry receipts.
The staff integration still owns the session-bound review, ticket issuance,
expiry and revision checks before dispatch. Recheck server composition and
the active staff UI work before introducing those entry points.

### IA4 staff session approval

At `4704c31b`, main includes the confirmation writer and the import digest
correction (`57657099`). Open work covers serials (#705), acquisitions
(#704), reporting (#703), external items (#692) and TUI composition (#241). The
[session approval](../specs/catalog/ai-proposals.md#session-bound-approval)
extends the current in-memory staff login session. It covers ticket issuance,
stale tabs, permission loss, preview and retry. The HTTP handlers still need
to obtain server-held evidence, render the revision and dispatch through the
institution's writer. Recheck the active staff and composition changes before
connecting those entry points.

### IA4 review page and writer dispatch

Main at `164209d9` includes #707. The
[staff revision page](../specs/catalog/ai-proposals.md#staff-revision-page)
connects a server-prepared revision to HTML review, explicit approval,
discard and the institution writer port. #241 edits the binary's composition
module. Wiring the writer on startup and supplying actual photographic
evidence from the staff capture station are pending. #692 works on import
and #729 on report subject assignments.

### IA4 photographic ISBN selection

Main at `533a472f` includes the review routes (#733) and matching of final
field choices (#768). The next independent step binds the original
photographic transcription to the selected ISBN lookup and to the edition
chosen from its results. The staff intake screen still needs a session-bound
transcription, a revision check on submitted positions and server composition.
At preflight, #241 and #770 edit the binary entry point, #767 and #770 edit
the web router, and other active staff features edit both Fluent packs.

### IA4 staff transcription

Main at `6c60c46d` includes photographic ISBN selection (#772). The
[staff transcription lifetime](../specs/catalog/ai-proposals.md#staff-transcription-lifetime)
binds the reading and ISBN lookup to the existing staff session. The upload
form, provider configuration and startup wiring remain pending. At preflight,
#241 edits the binary entry point and #692 edits both web Fluent packs.

### IA4 photographic intake

Main at `6f384904` includes the staff transcription session (#817). The
[photo station](../specs/catalog/ai-proposals.md#staff-photographic-intake)
uses a server-supplied reader and the existing session. At preflight #820
and #821 shared the translation files, and #821 shared the web state module.
The later subscription dialog (#824) adds a separate serial route, serial
messages and a subscription click action. Its changes share files with
capture but use independent handlers and keys. The binary entry point
overlaps #241. Provider configuration, activation
on startup and choosing an edition from the transcription remain pending.

### IA4 checking a photographed ISBN

Main at `da1b5ab2` includes photographic intake (#827). The
[staff ISBN check](../specs/catalog/ai-proposals.md#staff-isbn-check)
uses the existing session lookup and configured draft sources. The label
work in #833 registers a separate web module. Startup wiring still shares
the binary entry point with #241. Provider configuration, activation,
choosing a candidate and reviewing individual fields remain separate steps.

### IA4 edition comparison

Main at `705b5cef` includes the ISBN check (#835, required checks passed).
Main CI was queued at preflight. [Staff comparison](../specs/catalog/ai-proposals.md#staff-edition-comparison)
uses the existing photographic lookup, institution reader and field verdicts.
The work is independent of #859 and #860. Shared translations with #861
and #862 and styles with #862 touch separate messages and selectors.
#241 still touches the binary entry point. Provider activation, field decisions and handing
the operator's choices to the final preview remain pending.

### IA4 field choices and preview

Main at `658722ae` includes #864 with all required checks passing. Main CI
was running at preflight. [Field choices](../specs/catalog/ai-proposals.md#staff-field-choices-and-preview)
connect the exact comparison to the existing application selection, match
snapshot and staff approval page. The optional composition uses the same
institution store for lookup, matching and confirmation. The read-only
photo configurations keep their contracts. #866 and #868 use separate
Fluent messages. #867 and #869 work on backups and import. #241 still
shares the binary entry point. Provider setup, startup wiring and optional
gap suggestions remain separate.

Rechecked main at `1cb6258a` during validation. The intervening catalog
script changes affect item rows only. #891 uses separate messages and
styles for barcode settings and shares binary composition with #241.
Keep that wiring deferred. #892 works on serials migration.

### IA4 optional suggestions in staff review

Main at `60c25d0f` includes #894 with all required checks passing. Main CI
was running at preflight. #241 and #893 still touch binary startup. Keep
provider configuration and activation separate. #896 covers backup recovery
and #897 adds unrelated report messages to the two translation packs.
[Explicit requests for missing values](../specs/catalog/ai-proposals.md#staff-requests-for-missing-values)
reuse IA3d's typed input and IA4's existing selection and approval contracts.
The production adapter will have to validate each reply, authorize the call
and record usage without logging evidence.

### IA4 local provider configuration

Main at `83bff822` includes #901 with passing required checks and a green
main run. #241 still changes server startup. The binary's independent
[offline configuration check](../specs/catalog/ai-provider-formats.md#offline-institution-check)
uses the existing provider transport. Only the composition binary adds
an edge to the AI crate. The web, application, store and public capture
ports stay unchanged. Startup activation, provider usage audit and the
administrative UI remain separate. The local check cannot verify the
provider's terms, remote access or model capabilities.

### IA4 audit of authorized catalog assistance

Main at `a0d60caf` includes #909 with all required checks passing. The main
run was still in progress at preflight. Rechecked at `ea2b6ac1` after #908
landed its independent Reporting Studio changes. #241 still touches startup.
[Catalog usage events](../specs/catalog/ai-provider-formats.md#institution-audit-of-catalog-assistance)
use the existing writer, institution scope, staff grants and audit log.
The new application command is in-process only. The store dispatches it
without creating catalog entities or index effects. History still reads
legacy command payloads and treats unrecognized audit payloads as other
changes. There is no separate audit database or new crate dependency.

Production composition must wait for authorization before each exchange,
map provider counters even on rejected proposals, wait for the outcome
commit and recheck session access before disclosure. Linking the selected
values to those requests, server activation and administration remain open.

### IA4 attribution of approved values

Main at `c877dc7c` includes #910. The PR checks and main run passed.
#241 still owns changes to the binary entry point. The independent
[attribution step](../specs/catalog/ai-proposals.md#approved-fields-and-provider-usage)
binds approved origins to completed exchanges using the existing writer.
Existing capture callers, including manual and unaudited review, keep
their method signatures and original retry identity. The staff preview
continues to use the three property origins alone.

The next integration must keep each committed proposal in its owning
session, use the audited decision on both paths to preview, and discard
the evidence with the review. Provider dispatch, activation and the
administrative interface remain separate.

### IA4 audited staff sessions

Main at `7f086dc6` includes #911 with passing PR checks. The main run
was in progress at preflight. Rechecked at `03ee10a5` after #912 landed
its independent report filters. #913 affects card printing. #241 still
touches the binary entry point. None shares the edited paths.

[Session ownership](../specs/catalog/ai-proposals.md#session-ownership-of-audited-capture)
keeps committed proposals with the current reading and comparison through
direct and distinct-edition approval. Both existing plain configurations
and the new audited readers use the same session, HTTP and writer paths.
The institution adapter still has to authorize dispatch, validate actual
provider results and commit usage before returning them. Server activation
and administrative settings remain pending.

### IA4 institution capture adapter

Started at `b5f1a256` after #917 merged with passing required checks and
#916 reached main. Main CI was still running. Incorporated #919 at
`6fca29b2` and #918 (barcodes) at `fdeb4dca`. #241 still touches the server entry
point, so startup wiring remains a dependency for a later increment.

The [capture adapter](../specs/catalog/ai-provider-formats.md#institution-capture-adapter)
belongs to the existing executable package. A library target in that
package lets diagnostics construct the adapter and lets tests exercise
the actual writer independently of server startup. This keeps provider
dependencies out of the application, store and web layers. Both audited
readers use the same transport and institution. A proposal reaches review
only after the writer checks the operator again and commits the outcome.

Next, attach the resolved adapter at staff server startup, verify the
disabled and misconfigured paths, and exercise the resulting HTTP routes.
Administrative changes to institution settings remain separate.

### IA4 opt-in staff activation

Preflight at `5475d5ec` confirmed #921 merged with all required checks
passing. Main CI was in progress. A review of the cumulative diff of #241
showed that its remaining changes in the binary entry point are confined
to staff creation. They do not touch web composition. Keep that work and
the TUI independent. The card, backup, serials, reporting and search PRs
also have separate paths. Incorporated #922 and #923 at `f9e2670c` and #924 at
`c0137ff1`.

[Staff activation](../specs/catalog/ai-provider-formats.md#staff-activation)
uses the existing institution snapshot at server startup. The executable
binds the audited adapter before creating the router. Neither configuration
loading nor manual cataloging requires a provider. An unusable vision
profile leaves the station off and records a content-free warning.

The integration tests use the real executable, local staff sessions,
a temporary database and a deliberately truncated image. The transport
suite covers provider replies separately. Administrative configuration,
usage review and optional operator-authorized live trials remain pending.

### IA4 administrative selection of capture profiles

At `1193d671`, #929 was merged and its required checks had passed. Main
CI was running. The TUI changes in #241 and the card tests in #942 did
not share the proposed paths. Incorporated #942 at `6a1b76c3`.
Rechecked #943, #945 and #946. Waited for #944 at `7af826be` to keep
vendor purchasing at migration 184. Integrated #947 and #948 at `2167dbd7`
to preserve payment methods at 185. Integrated #954 at `c7b28dd3` to
keep vendor contracts at 186 and rewind all four steps in tests.

[Capture settings](../specs/catalog/ai-provider-formats.md#staff-administration-of-capture-profiles)
let an administrator choose an approved provider and model combination
or turn capture off for the next server start. The operator provisions
free-text names, protocol, endpoint, timeout and credential alias. The
browser lists public choices and never supplies a destination or key.
Changing the destination, model or other profile setting invalidates an
explicit selection. Rotating a key behind its existing host alias does
not change that selection.

The selection uses the existing writer, staff grants and audit log.
The new command is internal. Generic command input cannot select a
provider. Migration 187 adds an institution setting independent of the
catalog digest. Existing installations keep the file default until an
administrator saves. No external probe runs on the settings page.

Usage review, per-institution budgets and optional provider tests remain
separate. The service must restart before a changed selection takes effect.

### IA4 daily review and limits

Rechecked #952 on main and incorporated the vendor switch in #960 at
`203bb4d1`. The TUI in #241 uses separate paths. Label work in #961
uses different Fluent keys.

[Daily review](../specs/catalog/ai-provider-formats.md#daily-review-and-authorization-limit)
uses the existing institution audit and its kind and timestamp index.
A host setting bounds authorizations across both readers. The writer
checks the allowance before dispatch. The administration page distinguishes
reported token counts from exchanges without counters. No new event format,
schema migration, dependency or provider request is required.

Monetary estimates and live trials remain outside this increment. The next
independent area is contextual help from authorized documentation (IA5).

### IA5 local staff guidance

Rechecked the daily limit in #977 on main at `5bbe7044`. The TUI work
in #241 uses separate paths. The [staff help](../specs/interface/contextual-help.md)
button and Alt+I select a reviewed procedure by task or daily refusal.
The web layer supplies localized instructions and an existing destination.
The application checks both session and current account grants. No prompt,
provider, page contents, new data store or change to a shared port is needed.

Coverage starts with catalog search, photo review and profile administration.
Other screens report the gap explicitly. Reassess the analytical catalog
and discovery contracts on main before choosing the next independent slice.

### IA7a guided public discovery

Rechecked #994 on main at `6b9bfcf6`. Reporting Studio has released
editable patron counts and added the fixed order comparison in #995.
On resuming at `c56d9b7f`, #997 had added the fund editor. The import
changes in #998 and #999 use separate translation keys. The analytical
catalog is still expanding. Follow the IA7 priority for
this increment and revisit IA6 per supported question. #241 uses separate
paths. No competing change to the search contracts was open.

[Guided discovery](../specs/catalog/guided-discovery.md) starts with
explicitly delimited terms and publication years. It reuses the IA5
session check, advanced rows, year range, URL builder and public OPAC.
No change to the search port, visibility rules, index schema, provider
configuration or reporting contracts. The comparison for this slice is
the set of public Instance IDs found by a manual advanced search.

Keep unstructured descriptions, clarifying questions, ranked evidence
and conversational references for later review. The first slice offers
no interpretation of unavailable conditions or claims about individual
records.

### IA7b public candidates from remembered words

Rechecked IA7a (#1001) on main at `26c411eb`. The open TUI change (#241)
uses separate paths. [Remembered words](../specs/catalog/guided-discovery.md)
use the existing public index and current BIBFRAME records. The operator
sees the supporting fields and can refine ambiguous results in place.
The first pass covers literal clues in English and Brazilian Portuguese.
No automatic relaxation of filters, conversational memory, provider calls,
new search contracts or dependency on ongoing Reporting Studio work.

### IA6a guided circulation comparison

IA7b (#1002) passed the Main workflow at `d58a7772`. The open TUI work
(#241) has no overlapping paths. Studio now has a released, editable
`branch_circulation_v1` projection with assigned-branch checks and bounded
previews. Start [guided reports](../specs/operations/reports.md#guided-circulation-report-ia6a)
there. A local request picks measures and a period. Studio owns the editor,
authorization, calculations, truncation notices, save and download. No new
join, permission, SQL surface or provider exchange. Keep interpretation
of preview results and other analytical sources for separate reviews.

### IA6b interpreting a circulation preview

Rechecked IA6a (#1005) on main at `faf972c1`. #1006 changes import-specific
messages in the shared Fluent files. #1007 and #241 use separate paths.
The [explanation](../specs/operations/reports.md#reading-a-circulation-preview-ia6b)
uses the existing authorized HTML preview. No provider, new query or access
to event records. The only workspace constructor of the Studio page supplies
an initially empty list of localized notes. Other analytical sources and all
downloads keep their current behavior. Extending this to other measures
requires checking their own counting units and privacy constraints first.

### IA6c filtering a guided circulation comparison

IA6b (#1008) passed Main at `7ab836cc`. #1009 (import) and #241 (TUI)
use other paths. The released version 101 editor already accepts one
runtime integer. A [guided condition](../specs/operations/reports.md#one-count-condition-in-a-guided-request-ia6c)
uses that parameter and an existing comparison block on a selected count.
The Studio request and HTML preview use the same parameter. Updated the
guided parser fuzz target and checked both constructors of `Comparison`.
The saved definition format, branch grants, grouping, preview limits and
export checks remain unchanged. Multiple thresholds would require a
separate review of Studio's parameter contract.

### IA6d relative dates for circulation comparisons

IA6c (#1010) passed Main at `f470ec7a`. Rechecked main at `06ade848`
(#1011, site only, Main in progress at planning). #1009 touches catalog
editing and import identifier evidence. Recheck that work and the owner
of any proposed finding before integrating identifier review under IA8.
#241 uses other paths.

[Relative periods](../specs/operations/reports.md#relative-circulation-periods-ia6d)
use Studio's library date at submission. The new date-aware entry point
shares the original explicit-range parser. The web handler supplies
the civil date and the fuzz target compares both paths. Version 101
definitions, count filters, permissions and ordinary editor actions are
unchanged. Saved reports do not gain scheduled or rolling execution.

### IA5b circulation procedures in staff help

IA6d (#1012) passed Main at `53256ba1`. Rechecked main at `d7cd6d7b`
after #1009 (import identifiers) and #1013 (site), with separate paths
from #241. Revisited the application topic and its web consumer, including
the shared authorization path for search and remembered words.

The [local procedure](../specs/interface/contextual-help.md#circulation-studio-ia5b)
uses the current screen and focus to choose among request, editor and
preview. Reuse the guided form's account policy and Studio's assignment
check. A link opens a separately authorized page. No provider, stored
conversation, form text or row content is needed to choose a procedure.

During review, #1015 added import-specific messages to the same two
Fluent packs. Its keys are independent of the help messages. #1016
updates asset links on the public website only.

### IA8a check digit evidence in the Instance ISBN field

IA5b (#1014) passed Main at `ef3ea605`. At `9a5c61ec`, the identifier work
in #1009 and #1015 concerns import, ISSNs and DOIs. The only overlap with
#1015 is in the two language packs, under separate keys. #1020–#1023
cover import planning and CLI attribution. #241 concerns the TUI.

The [field review](../specs/catalog/editing.md#isbn-review-ia8a) uses the
catalog's checksum and the edit command's ISBN rule. The evidence belongs
to the current `Instance.identifiedBy` ISBN row. The existing error conveys
a conditional comparison. Its candidate cannot become a field value or a
duplicate lookup through that response. A valid field retains its normal
conversion. There is no model request, new permission or write.

Broader findings need their own deterministic evidence and stable field
references. A check digit alone cannot identify a wrong source digit or
justify a batch replacement.

### IA8b check digit evidence for serials

IA8a (#1024) passed Main at `fb43c49d`. Rechecked `c644a912` after the
import changes through #1047. #241 covers the TUI. #1049 concerns
contribution roles in Studio. Neither changes the ISSN field contract.

[ISSN review](../specs/catalog/editing.md#issn-review-ia8b) uses the same
Instance identifier row as ISBN review. One calculation now supplies both
the edit and import validator and the conditional comparison. The operator
checks the serial before editing. Empty and valid entries stay untouched.
An all-zero value passes the arithmetic check but provides no identity.
Explain it without changing save rules or the import detector's exclusion.

The bounded field check uses the existing catalog edit authorization.
It reads no record and invokes no model, matching service or writer.
A checksum is insufficient evidence to change an edition in a batch.

### IA9a review of selected families

IA8b (#1048) passed Main at `d2f94aea`. Rechecked `6efde187` and the
concurrent import, Studio and TUI changes. They leave the catalog readers
and selection contract intact.

[Review selected identifiers](../specs/catalog/batch.md#identifier-review-ia9a)
reuses the staff selection, current permissions and IA8 field evidence.
The family link, edition revision and row position let the operator check
a finding against the publication. The review neither persists proposals
nor sends records to a provider. Separate reader calls can detect a
revision mismatch but do not provide a snapshot of the entire selection.

A future write needs independently verified values, an explicit decision
bound to the exact changes, and permission and revision checks at commit.
Use the native writer with audit, recovery and duplicate prevention before
offering such a decision.

### IA9b verified identifier corrections

IA9a (#1074) passed all seven Main checks at `bd5fdb8c`. Rechecked
`ca1fe8be` and the concurrent import, Studio and acquisitions work.
Their translation keys are independent.

[Verified corrections](../specs/catalog/batch.md#verified-identifier-correction-ia9b)
start with one operator transcription for one flagged row. The login
session holds a ten-minute comparison. A single use releases the exact
command to the existing editor. The catalog writer checks the current
record and matching keys and preserves qualifiers. Recovery uses the
record history and a fresh review after an uncertain response.

The additive edit and command variants affect the SQLite editor, writer
dispatch, audit kind, history and staff test editor. Existing command
formats and the regular Instance edit endpoint remain unchanged. No new
model, permission, provider, schema or general batch approval path is needed.

### IA9c approval of selected corrections

Rechecked IA9b (#1087) on `e59458de` and concurrent Studio, import
and acquisitions work. Only unrelated translation keys overlapped.
[Selected corrections](../specs/catalog/batch.md#verified-subset-ia9c)
reuse the login session, staff editor and IA9b writer checks. The operator
chooses the subset before comparison and transcribes each full number
from the publication. Five editions fit the existing request budget.
One change per edition avoids competing edits against the same revision.

The additional edit, command and result variants cover the staff HTTP
adapter, SQLite editor, audit kind, Instance history and test editor.
Single-row command and response formats stay intact. A batch has one
decision, one transaction and one history event across all affected
editions. Any conflict requires another review. No model participates
in transcription, permission checks or execution.

### IA10a closure news from the branch calendar

IA9c (#1113) merged as `b7e7810e`. Its Windows x86-64 job was still
running at preflight. A later Main run at `4368db8b` passed all seven
jobs with IA9c included. Rechecked `21d4f2e2` and the concurrent work.
Use the existing new-news GET to leave the server wiring in #1148 alone.

[Closure news](../specs/interface/news-and-pages.md#calendar-closure-suggestion-ia10a)
uses the branch calendar as evidence and localized text for the suggestion.
A daily opening exception rules out the entire interval. The branch name
stays in the escaped title. Only dates enter the Markdown text. The staff
list and form have one constructor each in the contents adapter. Ordinary
editing, the preview endpoint, calendar reader and publisher keep their
existing contracts.

This first use is deterministic. The editor checks the proposed dates,
scope and wording and can discard the form. The ordinary news command
audits an explicit save. The suggestion has no stored copy or usage charge,
and a later calendar change does not rewrite news. Provider-assisted
rewriting remains separate and would need its own opt-in, text privacy
limits and usage audit before activation.

### IA11a review of authority source results

IA10a (#1151) merged as `f91fe0bd` after all four PR checks passed.
The Main run was queued at preflight. The concurrent import, acquisition
and report work shared only unrelated Fluent sections. Rechecked the
Report Studio merge at `9f4ca31c`.

[Authority review](../specs/catalog/authority-sources.md#reviewing-a-source-page-ia11a)
uses the existing configured source query, audit and page limit. Local
rules flag class, variant, date and control number evidence before the
operator fills the form. Each source page stands alone. An unflagged
record can still be a namesake. A live grant and session check protects
each side of the lookup. No model, additional query to the source, new
retention or usage charge is involved.

The only constructor of the authority approval view is the staff source
adapter. Its review text stays outside the approval payload. The shared
draft fragment still handles ordinary bibliographic drafts. CLI output,
source contracts, role constraints and audited linking stay unchanged.
Comparing with local authority records across sources would require
explicit identifier namespaces and separate evidence for local roles.

### IA12a circulation rule precedence

IA11a (#1161) merged as `fc6a81a0` after all four PR checks passed.
The subsequent Windows ARM64 Main job stopped at cache setup. At the
`a494deed` preflight, acquisition PRs #1165 and #1170 shared the Fluent
files in unrelated sections. The competing import, search and panel work
did not change the circulation rule contracts.

[Rule explanations](../specs/circulation/rules.md#explaining-precedence-ia12a)
use the existing administration table and its saved rules. A native
disclosure shows the deciding dimension and the next applicable value
with its scope. It works offline with no reader data, external model,
new endpoint, usage record or write. The only constructor and template
for the rule row carry one extra optional, escaped message.

The decision API keeps its signature and single scan. The explanation
alone can run the same selection over the snapshot without the winning
scope. Recorded Koha cases compare both paths. Checkout, due dates,
fines, renewals, holds and returns retain their ordinary inputs. A rule
comparison cannot predict the outcome of a specific transaction.

### IA13a catalog capture consolidation

IA12a (#1172) merged as `49527ec4`. The four required checks and all
seven subsequent Main jobs passed. Rechecked main at `11012d64` after
the staff header, import and performance merges. Main was queued. The
open acquisitions, import and panel work shared no selected paths.

The [staff guide](../ai-assistant.md) covers local use, optional services,
approval and recovery. The [capture checks](../specs/catalog/ai-provider-formats.md#recovery-checks-ia13a)
exercise isolated staff sessions on two installed servers, authorization
accounting and a simulated HTTPS outage. A delayed browser reply exposed
a keyboard problem when the focused button became disabled. Move focus
to Back during submission and leave the operator in the editor after Escape.

No live credentials or external inference were used. Production TLS,
application ports, provider limits and the writer remain unchanged.
The browser failure, server isolation and successful simulated reading
are separate tests. Live provider quality and costs remain unverified.

### IA13b staff help across session changes

IA13a (#1201) merged at `857d27f61` with all seven Main jobs passing.
Rechecked main at `8b97555b3` while Main was queued. Import, acquisitions,
panel, search facets and Studio work use separate paths.

The [staff dialog](../specs/interface/contextual-help.md#session-changes-in-an-open-dialog-ia13b)
now discards its request and links when either guided mode detects loss
of access. The existing Chromium staff smoke test opens a second tab,
exercises a mismatched token and signs out in the first tab. It also
checks keyboard recovery, simulated service failure and unexpected link
destinations. Server authorization, public search, report execution and
the catalog editor keep their existing contracts.

The dialog learns of a session change on the next server check. It does
not monitor other tabs or erase already opened public pages. No provider
or conversation storage is involved.

### IA13c proposal validation and diagnostics

IA13b (#1218) merged at `2f7d932fc` and passed all seven Main jobs.
Rechecked main at `cada29fb8` while Main was running. Acquisitions,
identifier import, Studio and panel work used separate paths.

Review of the [native proposal](../specs/catalog/ai-proposals.md#safe-review-text-and-diagnostics-ia13c)
found that debug output included accepted provider values. The two
proposal types now report structure without those values. This protection
applies to the AI types. Authorized accessors and conversion to native
capture fields still carry the evidence and must stay out of logs.

Both photographic readings and missing-field suggestions call the same
validator. They now reject explicit bidirectional formatting and line
separators before review, preserving ordinary multilingual text. The
validator uses the domain's existing raw ISBN length, alphabet and
check-digit rules. The change is confined to AI replies. The domain
function, import consumers, manual editor, public signatures, error
categories and approval path are unchanged. Tests exercise both wire
protocols on loopback and verify refusal accounting. A valid response
still requires human review against the publication.

### IA13d access changes during photo suggestions

IA13c (#1231) merged at `6cfbaefe8` and passed all seven Main jobs.
Rechecked main at `b5230c971` while Main was running. Studio identifiers,
acquisitions and panel work touched separate paths.

A rejected [suggestion request](../specs/catalog/ai-proposals.md#staff-requests-for-missing-values)
left the transcription and preview controls in the page. The station now
clears that review on 401 or 403 and focuses Back. The separate family
draft survives. Temporary failures and a consumed suggestion opportunity
preserve manual choices. The server still checks access and freshness
before preview. Closing the comparison cancels its pending request.

The optional Chromium check uses synthetic evidence and the real server
for the two access refusals. This change acts on the current response.
It does not monitor sign-out in other tabs, revoke a server session or
change the approval path. No provider credentials are needed for the test.

### IA13e discarding a photo review

IA13d (#1244) merged at `209362f9b` with seven successful Main jobs.
Rechecked main at `92472a475` while Main was running. Panel and Studio
work used separate paths.

[Discarding a transcription](../specs/catalog/ai-proposals.md#discarding-a-reviewed-transcription-ia13e)
could erase a manual replacement without asking. Discard now shares the
confirmation used when leaving a changed comparison. This includes text
retained behind an empty selector. While the request is pending, the
review is inert and Back remains available. Cancel keeps the edits on
screen. Escape after confirmation cannot recall the request.

The Chromium scenario uses synthetic comparisons and intercepted discard
responses to exercise cancellation, temporary failure, a delayed reply
and an untouched reading. Session lifetime, authorization, catalog
approval and the separate manual family draft keep their existing rules.

### IA7c one-sided publication years

IA13e (#1247) merged at `b2b6262dc` and passed all seven Main jobs.
Rechecked main at `aa036d506` while Main was running. Migration and panel
work changed separate paths.

The [guided filter preview](../specs/catalog/guided-discovery.md#one-sided-publication-years-ia7c)
can use the existing OPAC year range when the operator knows only one
publication year bound. The interpreter converts strict comparisons
to the included year displayed in the preview. An unrepresentable
condition invalidates the whole request. A quoted title remains literal.

The only production caller is the staff help preview. Its permission
check, encoded public link and explicit opening step stay in place.
The application types, manual search, index, remembered words and date
handling in reports keep their contracts. No model call or search history
is needed to interpret the request. The search test compares public
Instance IDs with manual filters, including hidden and undated controls.
The guided discovery fuzz target checks public row and year round trips.

### IA7d publisher, place and series

IA7c (#1250) merged at `ac81f61b4` with all seven Main jobs passing.
Rechecked main at `37af0df6a` while Main was running. Acquisitions and
panel work used separate paths.

The [guided filter preview](../specs/catalog/guided-discovery.md#publisher-place-and-series-ia7d)
now recognizes the public publisher, place and series rows. All six
supported fields can appear once each, within the same input budget.
The interpreter distinguishes a quoted place from an unquoted year.
A duplicate field or unsupported condition invalidates the request.

The staff preview uses the existing labels and encoded OPAC link.
The search test includes two editions of the same Work that satisfy
different parts of the request and one hidden match. Only a public
edition meeting the full request qualifies. Neither the index nor the
application interfaces change. The remembered-words mode keeps its
existing evidence fields and does not interpret these filters.

### IA7e person, organization and event

IA7d (#1258) merged at `4a4e2e55b` with all seven Main jobs passing.
Rechecked main at `e28d0dd13` while Main was running. Both panel PRs
use separate paths.

[Guided name filters](../specs/catalog/guided-discovery.md#names-in-the-public-catalog-ia7e)
use the public person or family, organization and meeting rows. The
catalog indexes these names as contributors or subjects. The preview
uses the existing localized field labels so the operator can distinguish
a person or family from a contributor. The interpreter accepts only
requests that fit the public row limit. A ninth condition would otherwise
disappear when the OPAC reads the link.

The public search test compares guided and manual results with names in
different roles, an excluded year and a hidden match. No changes to the
index, grants, public contracts or remembered words are needed.

### IA7f explicit title matching

IA7e (#1261) merged at `6659e5f1a` with all seven Main jobs passing.
Rechecked main at `6f01768d1` and incorporated the independent review
document in #1263 and #1264 at `4b2283bab`. The open panel work used separate paths.

[Guided title matching](../specs/catalog/guided-discovery.md#title-matching-ia7f)
lets staff distinguish a whole value, a beginning and an ordered phrase.
Only an explicit title marker selects a different mode. The ordinary
quoted title and other rows keep their all-words behavior. Duplicate
titles across modes invalidate the request.

The staff preview is the only production consumer of the interpreter.
It shares the advanced panel's localized mode keys inside the web crate.
The OPAC receives ordinary public rows. The index, shared public types,
remembered words, authorization and explicit opening step are unchanged.
The search test compares each mode against a manual query and distinct
expected public results, including a hidden control.

### IA7g refining ambiguous matches

IA7f (#1262) merged at `dffdb319f` with all seven Main jobs passing.
The open panel changes (#1265 and #241) use separate paths.

The [functional review](ai-assistant-functional-review.md) called for a
way to clarify a vague description. [Remembered words](../specs/catalog/guided-discovery.md#refining-ambiguous-remembered-words-ia7g)
now offer a distinguishing word from a verified public title. Compare
only the titles already displayed. Validate the proposed text with the
same bounded clue grammar. Keep the choice optional and editable.

The search port, candidate fields, record links and evidence retain
their contracts. Only the private staff response gains an optional
refinement. Selection edits the current textarea. Each explicit search
checks access and visibility again. No extra query, model call,
conversation store or new permission is needed to offer a word.

### IA13f waiting for guided discovery

IA7g (#1266) merged at `4c7067609` with all seven Main jobs passing.
The panel changes in #1265 and #241 use separate paths.

The [functional review](ai-assistant-functional-review.md) flagged
feedback during a search. The browser test reproduced three submissions
of one request before any reply arrived. [Guided search](../specs/interface/contextual-help.md#waiting-for-a-guided-search-ia13f)
now announces the current task and accepts one submission at a time.
Staff can stop waiting, edit the text or switch modes. Only the current
request can display results or enable the submit button again.

Only the authorized search and advanced help replies gain localized
messages. Stopping cancels the browser request. Server work may finish.
Retry is explicit and follows the same access checks. This requires no
new endpoint, provider call, persistent state or change to public search.

### IA7h explicit exclusions

IA13f (#1269) merged at `536de263d` with all seven Main checks passing.
Rechecked the panel changes in #1270 and open #241. Neither changes the
guided search interface.

The [functional review](ai-assistant-functional-review.md) called for
inspectable multi-condition searches. A required field can now precede
[explicit exclusions](../specs/catalog/guided-discovery.md#explicit-exclusions-ia7h).
Use the public advanced search operator for each excluded field. Keep
ordinary conjunctions, match modes, date bounds and visibility rules.
Leave alternatives and repeated fields to the manual search.

The only production caller of the interpreter is the staff preview.
It labels exclusions using the existing search messages. The public URL
keeps the row operator. Compare the plan and its hits with a manual
query, including two editions of one Work and a hidden record. The
fuzz target checks each operator against the words outside the quotes.
No new search port, index field, provider call or stored conversation.

### IA5c digital deposit procedures

IA7h (#1271) and the panel update (#1272) reached main with all checks
passing. Started at `44d7d1dac`. The open panel work in #241 uses other
paths. The [functional review](ai-assistant-functional-review.md) calls for
navigation to documented capabilities under the current staff grants.

[Deposit help](../specs/interface/contextual-help.md#digital-deposit-desk-ia5c)
uses the existing local procedure endpoint. Focus chooses publication,
file access, version history or collection membership. A fixed repository
link rechecks access and leads to the staff listing. No deposit metadata,
form input or file contents enter the request. The guidance cannot assess
a particular deposit or trigger a repository command.

The web help handler is the only production consumer of the application
topic enum. Extend its exhaustive match and permission checks together.
Require an enabled desk and cataloguing access in the current session and
directory. The repository ports, listing, templates and public access
rules retain their contracts. No new model call or saved conversation.

### IA7i distinguishing Works with the same title

IA5c (#1273) reached main with all checks passing. Started at `f6b52f4fb`.
The Koha pin (#1278) and panel work (#241) use separate paths. Defer
changes to the shared Fluent packs while #1279 edits them. Keep OPAC
visibility with the existing public search and catalog checks while
#1281 works on that boundary.

Two verified Works titled *Vento de inverno* showed different credits
but offered no distinguishing title word. For [matching titles](../specs/catalog/guided-discovery.md#distinguishing-works-with-the-same-title-ia7i),
consider a literal word from the first displayed credit. Compare it
against all displayed titles and other first credits. Skip unreliable
names. No authority inference, extra catalog read or provider call.

The staff help endpoint is the only production caller of
`Candidate::refinement`. It retains the existing optional word and
localized button. Selection edits the request. Only a new submission
rechecks permissions and searches the public catalog across fields.
A distinguishing word among these choices cannot guarantee a unique hit.

### IA13g recovering from a refused clue request

IA7i (#1280) reached main with all seven checks passing. Rechecked main
at `8b21a40ab`. The shared translation work in #1279 merged. The private
page changes in #1284 own the router and browser privacy policy. Keep
those untouched. #1285 and #241 use other paths.

Seven different refused requests produced one generic hint in each
language. [Explain the first failed rule](../specs/catalog/guided-discovery.md#correcting-remembered-words-ia13g)
where the operator edits the request. The application identifies the
reason in the existing parser. Only the web help handler matches
`ClueError::Unsupported` and now receives its typed reason. The two
public visibility test callers use successful candidate lists.

The staff script reads a fixed localized message from an authorized
422 reply. It discards delayed feedback after an edit. No rejected
input in the response, added persistence, provider call or change
to public visibility. The filter preview keeps its own error contract.

### IA7j finding parts by host title

IA13g (#1286) reached main with all seven checks passing. Rechecked at
`58855cbfe`. Leave staff navigation and shared translations with #1307
and #1306. Defer Studio changes while #1292 and #1296 are in progress.
The panel work in #241 uses other paths.

The [functional review](ai-assistant-functional-review.md) calls for
combining conditions and comparing the result with a manual search.
The public catalog already indexes the host title of a part. The staff
interpreter rejected a part title combined with a journal title.
[Accept an explicit host title](../specs/catalog/guided-discovery.md#finding-parts-by-host-title-ia7j)
as the existing public Host item row. The same filter works with a
linked host or a title described on the part.

The staff preview is the sole production caller of the interpreter.
Its labels, URL builder, OPAC permission checks and search index retain
their contracts. Never expose a host record number, resolve a title to
an identity or infer a material type. No new lookup, storage or model call.

### IA7k whole headings in guided search

IA7j (#1308) reached main with all seven checks passing. Rechecked at
`30a95e55a` with Main queued. Kept the shared translations and Studio
with #1311, then incorporated its grouping changes at `0e4eaf477`.
The screen registry in #1317 and panel in #241 use other paths.

The [functional review](ai-assistant-functional-review.md) calls for
preserving every condition and comparing the results with a manual
query. Searching for the words of a short name can also match a longer
name. [Explicit exact fields](../specs/catalog/guided-discovery.md#exact-names-subjects-and-publication-values-ia7k)
give the operator a way to select one whole heading per field. Names,
subjects and publication details use their existing public index keys.
A heading alone cannot prove an authority identity.

The staff preview is the only production consumer of the interpreter.
The existing mode label and URL apply to each row, including exclusions.
Keep the public field rules, scope and year bounds. Check the exact
markers in the parser fuzz target as well as the public form. No new
provider, query execution at preview time or saved context.

### IA7l alternative values in the first field

IA7k (#1316) merged at `2fc14fb79`. The two missing History entries
also failed on its first parent. Rechecked `adeed3633` after #1325
registered those screens. The registry check passes. Leave the OPAC
availability work in #1326, Studio in #1320 and #1323 and the panel
in #241 to their respective owners.

For [multiple conditions](ai-assistant-functional-review.md), an operator
may remember two possible subjects and know the author. The public
search combines each row with everything above it. Allowing an arbitrary
OR at the end could admit another author's work. Support
[alternative values in the first field](../specs/catalog/guided-discovery.md#alternative-values-in-the-first-field-ia7l)
so the same later constraints apply to either choice. Check this order
against a manual public query and a record that matches both choices.

The staff preview is the only production caller of the interpreter.
It already shows localized OR labels and the public form accepts the
same operators. Keep its eight rows, ordinary match modes and visibility
rules. The clues path and the provider boundary are unchanged.

### IA7m uncertain spelling in guided search

Rechecked main at `bb53dc749` after #1327. Its original Windows ARM64
job was still running, but three later Main runs passed with the same
guided search files. Leave Studio, the screen registry, shared language
packs and Item preview with #1338, #1343, #1342 and #1341. The panel in
#241 uses separate paths.

When an operator remembers a title, contributor or subject but doubts
the spelling, offer [explicit approximate comparisons](../specs/catalog/guided-discovery.md#uncertain-spelling-ia7m).
The [functional review](ai-assistant-functional-review.md) calls for
inspectable conditions and the same hits as a manual search. Keep the
typed value, including a suspected mistake. Only the operator chooses
which comparison to relax. A name match supplies no authority identity.

The existing staff preview is the interpreter's only production caller.
It renders the public mode and literal value. The catalog owns the
typing error allowance and visibility rules. Refuse words that its
analyzer would discard. Keep remembered words literal. No new index,
provider, persistence or automatic retry.

### IA13h title and credit checks for remembered words

Rechecked main at `38dc3b0d2` after #1344 passed all seven Main jobs.
Leave staff permissions, History, Studio and panel work with #1353,
#1352, #1351, #1354 and #241. No shared language pack changes.

The [functional review](ai-assistant-functional-review.md) treats catalog
text as untrusted. A title can contain an address. Splitting it into
words before checking the label offered fragments such as `contato`
as possible clues. [Check the whole source](../specs/catalog/guided-discovery.md#checking-suggested-words-against-displayed-labels-ia13h)
and compare potential words against other displayed credits too.
A conservative check may suppress a useful button. Keep the verified
candidate and link, and leave the operator free to edit the request.

The only production caller of the refinement method is the staff
clue handler. Its optional suggestion already supports absence.
Keep the three-candidate bound, the same evidence, the same authorization
checks and explicit resubmission. No extra reads, provider or storage.

### IA7n lists of remembered words

Rechecked main at `5e76afb1b` after #1355 passed all seven Main checks.
The catalog, test cleanup, reporting and panel work in #1366, #1365,
#1364, #1361 and #241 uses other paths.

The [functional review](ai-assistant-functional-review.md) asks for
verified evidence when a reader remembers only fragments. Staff can
now [list the clues](../specs/catalog/guided-discovery.md#lists-of-remembered-words-ia7n)
in the same input. Each comma separates required words. Reject missing
entries and keep the original budget, order and evidence checks.

Candidate search and refinement both use the same private parser.
Check that a list and the equivalent plain words give identical public
results and evidence. Keep the staff request editable, with no extra
calls, stored history or changes to the structured filters.

### IA7o publication decades in guided discovery

Rechecked main at `1d1dbb3a7` after #1367 passed all seven Main jobs.
The open backup, permissions, Studio, import, catalog and panel changes
use separate paths. Keep their contracts and shared language packs intact.

An operator may remember the decade of an edition without its year.
Translate an [explicit decade](../specs/catalog/guided-discovery.md#publication-decades-ia7o)
to both inclusive publication bounds. The staff preview is the only
production consumer of the interpreter. It already shows both years
and opens the public form. Compare the result with manual bounds,
including undated editions, hidden records and exclusions. No clock,
provider, new index or stored query is needed.

### IA7p compact publication intervals

After #1385 and the successful Main run on #1401, checked main at
`e4a906a31`. Reporting, checkout documentation and panel work touch
other paths. The only production consumer remains the staff preview.

A desk operator can type a [short interval](../specs/catalog/guided-discovery.md#compact-publication-intervals-ia7p)
after all quoted conditions. Reuse the explicit two-year check so
the catalog cannot silently swap or discard an endpoint. Compare
the preview with the long form and verify public hits with hidden
and undated records. No change to storage, permissions or providers.

### IA7q remembered details in summaries and notes

Rechecked main at `33ee4193b` after #1412 merged. The open authority,
renewal, reporting and panel changes use different paths.

A reader may remember a detail missing from titles and subjects.
[Guide the operator to Notes](../specs/catalog/guided-discovery.md#remembered-details-in-notes-ia7q)
through the existing public field. The staff preview already translates
the label and opens the ordinary catalog. Keep the same visibility
checks and refuse a summary-only search because it would silently
include notes. No provider, new index, storage or API changes.

### IA7r guided ISBN lookup

Rechecked main at `0569816b7` after #1432 merged. Renewal and panel
changes use separate paths. Reuse the strict domain capture ISBN
validator for [explicit ISBN requests](../specs/catalog/guided-discovery.md#looking-up-a-supplied-isbn-ia7r).
The validator can return a converted number. Keep the entered value
because the public identifier row searches the supplied form and
does not certify the type or uniqueness of a match.

Only the staff preview calls the interpreter in production. Preserve
the existing public field label, manual lookup rules and visibility
checks. No new provider, persistence, permissions or index fields.

### IA7s guided ISSN lookup

Rechecked main at `df155a13d` after #1435 merged. Work on the staff
header, reports and panel uses separate paths. Reuse the existing
catalog review rule for [explicit ISSN requests](../specs/catalog/guided-discovery.md#looking-up-a-supplied-issn-ia7s).
Limit separators to what the public identifier index normalizes.
Preserve the requested identifier type across bare alternatives
even though both ISBN and ISSN map to the same public field.

The staff preview is the only production caller. Keep the existing
public label, manual lookup, index, permissions and catalog review
contracts. No subscription access, provider or writes.

### IA7t guided classification lookup

Rechecked main at `b7bdce060` after #1440 merged. Privacy, circulation,
administration, Studio and panel work use separate paths.
The existing public advanced row can [search the main classification](../specs/catalog/guided-discovery.md#classification-numbers-and-prefixes-ia7t)
of a Work by whole number or explicit prefix. Keep the star visible
and let each alternative carry its own choice. Avoid inferring a
classification scheme or switching to Item call numbers.

The staff preview is the only production caller. Preserve the existing
index, public visibility, localized field label and manual lookup rules.
No provider, additional catalog reads or changes to shared contracts.

### IA7u guided Item call number lookup

Rechecked main at `ebf3c95e2` after #1449 and #1460 merged. Open
circulation, panel and documentation changes use separate paths.
The staff preview can [look up a whole shelf mark](../specs/catalog/guided-discovery.md#whole-item-call-numbers-ia7u)
using the public call number row. Tantivy already indexes each Item
call number for the Instance. Keep classification prefixes separate
and leave availability to the catalog. The interpreter still has one
production caller and needs no provider, new fields or permissions.

### IA7v guided publication intervals excluding both endpoints

Rechecked main at `5c462c618` after #1472 merged. The circulation,
staff permission, patron history and author table changes use separate
paths. Combine [two strict publication limits](../specs/catalog/guided-discovery.md#excluding-both-publication-endpoints-ia7v)
in one period. Reuse the single cutoff validation and reject an empty
interval before the public search can reorder bounds. The staff preview,
public search, index, permissions and provider boundary stay unchanged.

### IA5d local catalog conversation

After #1484 at `89a7bf8b6`, prioritize a multi-turn lookup. It left with
stage E4, replaced by the [assistant](../specs/interface/assistant.md).
Keep at most six operator messages in the dialog. Rust interprets a
new question, an additional clue or an ordinal selection. Ordered
references are untrusted comparison values. Only the current public
search supplies records. Session checks surround the lookup.

The separate staff grants and author table work does not own the
search help controller or its Fluent keys. Report Studio R0 is still
under review. Leave reporting, provider-backed conversation and
operations outside this read-only catalog slice. No provider profile
is implicitly authorized for staff conversation.
