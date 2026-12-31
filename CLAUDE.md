# CLAUDE.md

Instructions for people and agents who write code in Elzevir. Read this entire document before making changes.

## The project in one sentence

Elzevir is a Rust library system that reconstructs Koha's **behavior** from specifications and tests against real Koha without translating Perl, and improves areas where Koha falls short (interface, configuration, and search).

## Current state

- **Phases 0 through 4 are complete** (through PR #259, 2026-11-26). The Phase 3 items once listed here as pending exist: the full catalog mode (the `Alt+Z` zoom toggle, `zoom_toggle.html`) and "Show ID number" (`POST /equipe/leitores/{id}/cpf` in `crates/elzevir-web/src/circulation.rs`). The plan and completion criteria for each task are in [doc 03](docs/architecture/03-reconstruction-strategy.md), §4. **Phase 5** (Koha migration and library operations) ended with task 5.3 (PR #274). **Phase 6** (a rehearsal of the actual cutover on a copy of Castro Alves) and the roadmap for Phases 7 through 12 were approved on 2026-11-27 (doc 03, §4). **Phase 7** (everyday circulation) closed with task 7.9 (PR #433, 2026-12-04) and **Phase 8** (patrons and staff) with task 8.6c (PR #488, 2026-12-05). **Phase 9** (catalog and OPAC) closed with task 9.14, part f (PR #964, 2026-12-15), with the patron photo on cards left for its own decision. **Phase 10** (serials) was approved on 2026-12-06 (PR #536). **Phase 11** (acquisitions) closed with task 11.7 (PR #1254, 2026-12-18), with the production count of task 11.0 still to run on Paulo's machine. **Real patron data:** the production dump stays exclusively on Paulo's machine and the oracle VM, and is kept out of the cloud and repository. Only aggregate reports without personal data reach this repository. Each new phase starts after Paulo approves its plan in doc 03.
- What is available in each area (each has a specification in `docs/specs/`):
  - **Catalog:** complete BIBFRAME core, MARC21 and UNIMARC at the boundary only (UNIMARC through projection to MARC21, [unimarc.md](docs/specs/catalog/unimarc.md)), universal import, matching, listings with an 80/20 focus, block editing, batch operations, authorities, draft and authority sources (SRU and Z39.50), MARC and RDF export, and citation formats.
  - **Circulation:** patrons behind the access boundary, checkout, check-in, renewal (also automatic), holds (to pull, with cancellation reasons), fines, lost and damaged items with refunds, suspensions, notices (e-mail, WhatsApp, SMS and Telegram, per patron preference), on-site checkout, transfers, and the calendar, with scenarios against the oracle.
  - **Patrons and staff:** additional patron fields, staff profiles with fine-grained permissions, guarantors, spreadsheet import, enrolment renewal, card replacement, merging, and the Koha switch for each.
  - **OPAC and interoperability:** search and record display, patron accounts (with password recovery, self-registration and changing one's details under staff approval), SIP2, SRU, Z39.50, and OAI-PMH servers, and the REST API at `/api/v1` with an OpenAPI contract ([api.md](docs/specs/opac/api.md)).
  - **Operations:** TUI panel, background server, tray, backup, scheduler, updates, and tunneling (`docs/specs/operations/`).
- The oracle is Paulo's test instance (doc 04, §3). Credentials stay exclusively in the environment variables of the person recording the oracle. Paulo authorized SSH access to the oracle VM for project contributors (2026-11-26), with credentials kept out of the entire repository.
- The REST API has its own design and uses JSON from the model. It does not copy Koha's `api/v1` (Paulo, 2026-11-26). English interface text uses "ID number" for the CPF, and pt-BR uses "CPF" (Paulo, 2026-11-26).
- Sources of truth, in order: [`docs/architecture/04-decisions.md`](docs/architecture/04-decisions.md) and [`05-implementation-decisions.md`](docs/architecture/05-implementation-decisions.md) > 03 > 02 > 01. If the code contradicts doc 04, either the code is wrong or doc 04 needs a PR first.
- **Name: Elzevir** (Paulo, 2026-11-12). The project was called Atrium. Older documents and commits still use the former name.
- **Before changing the BIBFRAME core (Hub, Work, Instance, Item), the MARC21/Koha mapping, or the frontend, read [`docs/ARCHITECTURE_VISION.md`](docs/ARCHITECTURE_VISION.md)**. It contains Paulo's specification (the golden rule is to keep MARC tags out of the core, use MARC only at the boundary, and preserve round-trip fidelity) and the plan for integrating it into the code in the specified order.
- **Before changing the catalog interface (listings, search, cataloging, the item grid, or merging), read [`docs/UI_BIBFRAME_INTERACTION_SPEC.md`](docs/UI_BIBFRAME_INTERACTION_SPEC.md)**. It defines the frontend interaction contract for **Waves 1 and 2** (80/20 focus, connecting lines, profiles by category, and commands by action). Interaction changes start in this document. Paulo approved the decisions from draft v9 on 2026-11-13 (spec §§16–19). They apply to all interface code:
  - The **Authorities** column is on the left. Only the command validates authority links **by role** (contribution, subject, or place of publication). Series are relationships between Works, and a local collection is an Item attribute.
  - Renaming an authority warns about the scope and **increments the `row_version` of every linked Instance** in the same transaction (the OPAC cache is keyed by version).
  - Z39.50/SRU and AI are server-side **draft sources** behind a single port, within the focused block. Saving requires approval, which goes through `marc_to_bibframe` and matching. For AI, validate CIP and ISBN first, use a fixed schema, mark each field as "read from the photo" or "suggested", and keep the model as free text. The key stays on the server only (environment variable, secret file, or the administration screen that writes that file), never in the database and never returned to the browser (Paulo, 2026-11-16, amended 2026-12-21). Use the API exclusively and keep the model off the local machine (Paulo, 2026-11-16).
  - **Server-side boundary between Catalog and Patrons.** The patron record has its own route, requires circulation permission, and uses `audit_log`. Catalog HTML contains no patron data. Inline checkout uses the server's circulation rules. Mask the CPF and provide no reading profile.
  - `Esc` closes transient elements, then returns directly to the overview. Pending edits are never discarded silently.
- **Complete BIBFRAME coverage (mandatory directive from Paulo, 2026-11-14).** Read [`docs/specs/catalog/complete-bibframe.md`](docs/specs/catalog/complete-bibframe.md) and [ADR 0003](docs/adr/0003-complete-bibframe.md) before changing the model, forms, items, or exports. Include every class and property of the LC ontology in the model, in the form (complete, with no "expand" option or profiles by category written in the program), and in RDF. Material types come exclusively from official lists, in a `<select>` with an SVG icon. Do not invent item types or abbreviations. Koha codes belong exclusively at the MARC boundary. A library may make [record templates](docs/specs/catalog/record-templates.md) that choose what its form shows ([ADR 0050](docs/adr/0050-record-templates.md), Paulo, 2026-12-31): "Show all fields" stays on the screen, nothing hidden is lost or silent, and the MARC and RDF modules never depend on them.
- **Architectural boundary (mandatory, Paulo, 2026-11-15):**
  - Elzevir's core is 100% pure BIBFRAME 2.0 and is institution-agnostic.
  - Never include local codes from the Koha test instance in the core, migrations, enums, seed data, or domain specifications. This applies to item types, locations, collections, and any other institutional abbreviations.
  - Branches, locations, collections, and circulation policies are generic records that users create freely.
  - Data from the local instance exists exclusively as test fixtures in the MARC import/export adapter at the boundary.
- **Before changing anything of AI (the capture station, AI settings, guided search, contextual help, or the assistant), read [ADR 0028](docs/adr/0028-one-assistant-with-typed-tools.md) and [`docs/specs/interface/assistant.md`](docs/specs/interface/assistant.md)** (Paulo, 2026-12-21):
  - The line of fixed-phrase increments (IA5 to IA13) is closed. Add no new phrase family or grammar rule to guided search or to the catalog chat.
  - There is one assistant. The model chooses among a closed list of typed tools; Elzevir runs them with the operator's session, checks permission again, and draws the answer. The model never decides a permission, never writes, and never produces HTML.
  - Patron data never goes to a provider. Only the button of a proposal confirms an operation. The conversation is not stored.
  - Tests use a simulated provider and fictional fixtures. A real key or a paid API needs Paulo's authorization each time.
- `reference/koha/` is a **read-only reference** (GPLv3, submodule pinned to Koha 26.05.06). It is outside the Cargo workspace. Fetch it with `git submodule update --init --depth 1 reference/koha`.

## How to work on a task

1. **Understand the behavior before writing.** Read the Koha source, its `.t` tests, and the recorded oracle when available. Write one sentence describing what the function does, for which inputs, and with which edge cases.
2. **Specification first.** If behavior changes, update or create the specification in `docs/specs/` before changing the code.
3. **Start with a failing test.** Write a differential scenario for parity areas or a unit test elsewhere. Then implement the change.
4. **Implement the minimum** that makes the test pass with the right design. Avoid incidental changes.
5. **Record the source.** A function that ports Koha behavior gets `/// Koha: <Modulo::sub>` in its doc comment. Record intentional differences in parity areas in `docs/known-deviations.md`.
6. **Run the checks** ("Before opening a PR") and only say something works after seeing the checks pass.

If a task is ambiguous, choose the most likely interpretation, state that choice, and proceed. Ask if the choice changes the objective.

## Handoff between agents

Any agent may run out of quota in the middle of a task, and another agent (another tool, or a later session) must be able to finish it without asking Paulo to explain it again.

1. **Keep a handoff file from the first step.** Create `docs/handoff/<branch-name>.md` on the task's branch before writing code, and update it after every step, not only at the end.
2. **Push early and often.** Commit and push the branch after each step, with the handoff file, and open the pull request as a draft. Unpushed work is lost when a session ends.
3. **What the file holds:**
   - **Goal:** the task and what counts as done.
   - **Done:** what is committed, with the commit hashes.
   - **Next:** the remaining steps, in order.
   - **Decisions:** what you chose and why, so the next agent does not undo it.
   - **Dead ends:** what you tried that did not work, and why.
   - **How to check:** the exact commands and scenarios that prove the work.
4. **Picking up a task.** Check out the branch, read its handoff file and the code, run the checks, and continue from **Next**. Keep updating the same file.
5. **Finishing.** Delete the handoff file in the last commit, before marking the pull request ready, so `main` never carries it.

## Koha parity

- **Parity required:** due dates and the calendar, fines, the hold queue, MARC export, SIP2, and Z39.50. Koha is the oracle in these areas. Every difference is either a bug or a documented deviation.
- **Room for improvement:** interface, configuration (typed `elzevir.toml` in place of individual preferences), and search.
- Never translate Perl line by line. Port the rule. If Koha has an observable bug in a parity area, reproduce it and document the deviation we want to make later.
- **The oracle must be on (Paulo, 2026-12-10).** When a step needs the Koha oracle (recording a scenario, a proof, a parity check, or revalidating one after a conflict) and the oracle is unavailable, stop. Report that the oracle is unavailable and must be turned on, and pause the work. Do not work around it, replace it with assumptions, or skip the proof step.

## Rust rules

### Design

- **Pure domain.** `elzevir-domain` performs no I/O, including reads of the clock, databases, the network, disks, or environment variables. Pass "now", the calendar, and rules as parameters.
- **Impossible states do not compile.** Use an `enum` with data in place of combined `bool`s and `Option`s. Use *newtypes* for IDs (`ItemId(i64)`, never a bare `i64`) and values with rules (`Barcode`, `Money`).
- **Money is an integer** in cents (`Money(i64)`), never `f64`.
- **Dates** use `jiff` and the library's explicit time zone. Keep `Local::now()` at the boundary.
- **One rule, one place.** Resolve circulation rules in a single pure function. Keep business decisions out of handlers, templates, and SQL.
- **Layers** (`tools/layers.json`, checked in CI): web → app → domain. Store and search implement app ports. The web never accesses the database.
- **Only the writer thread writes to SQLite.** Reads go through the pool. No other write connection is allowed.

### Errors

- Use typed errors per module with `thiserror`. Business refusals are variants with data (`CheckoutRefusal::DebtOverLimit { owed, limit }`).
- Use `anyhow` exclusively in the binary and in `xtask` or other tools.
- Production code forbids `unwrap()`, `expect()` without a documented invariant, `panic!`, `todo!`, `unimplemented!`, and indexing that can panic (`v[i]` without proof). Tests may use `unwrap` freely.
- To ignore an error (`let _ =`, `.ok()`), explain the reason in a comment.

### Security and dependencies

- Use `#![forbid(unsafe_code)]` in domain, app, web, and templates. Use `unsafe` only in `elzevir-marc`, in a documented block, and only when a benchmark demonstrates a gain.
- Always parameterize SQL. Never build SQL from external data with `format!`.
- All external input (MARC, MARCXML, forms, SIP2, Z39.50) has explicit size and depth limits.
- Explain any new dependency in the PR, ensure its license is GPLv3-compatible, and check it with `cargo-deny`. Prefer the standard library.

### Style

- Write code, identifiers, comments, and log messages **in English**. All interface text goes through Fluent (English first, then pt-BR). Keep fixed strings out of templates.
- Write short functions with one purpose. CI fails for files with more than 3,000 lines.
- Use descriptive names without invented abbreviations (use `due_date` in place of `dd`). Use library vocabulary (BIBFRAME, MARC, circulation) consistently.
- Comments explain **why**. Document every public item with a doc comment.
- Keep out dead code, debugging `println!`, `#[allow]` without justification, and TODOs without issues.
- Run `clippy` with `-D warnings` and the `pedantic` lints enabled by the workspace.

### Performance

- Prefer correctness and simplicity. Optimization (arena, mmap, cache, SIMD) requires a `criterion` benchmark demonstrating a gain in the same PR.
- Avoid copying and allocation in hot loops (MARC parsing, import, indexing). Borrow (`&str`, `Cow`) in place of cloning.

## Tests

- Domain: unit tests and `proptest` for invariants (for example, a due date never falls on a holiday).
- Parity: YAML scenarios against the recorded Koha oracle. Regular CI uses the recording and does not require starting Koha.
- Snapshots with `insta` for MARC → model mappings and HTML.
- Parsers have a fuzzing target.
- Tests never depend on a real clock, the network, or execution order. Never disable, ignore, or relax a test to make it pass.

## Before opening a PR

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace
cargo deny check
cargo xtask check-layers
cargo xtask codegen --check
```

(`cargo xtask ci` runs the three `xtask` checks together. When changing `reference/koha` or `koha-lock.json`, also run `perl tools/koha-extractor/extract.pl --check`.)

Definition of Done: update the spec if behavior changed, add tests at the right level, pass every check above, add an ADR in `docs/adr/` for architectural decisions, and avoid performance regressions. Starting in Phase 6, every item also follows the **seven implementation rules** (Paulo, 2026-11-27):

1. **Specification before code.** Read Koha's business rules in its source and `.t` tests, and cover edge cases and what is out of scope.
2. **Real persistence.** Use a SQLite migration and write only through the writer thread. Do not keep data solely in memory or in a standalone file.
3. **Real search.** What users search for goes into the Tantivy index, with a search test.
4. **Native BIBFRAME.** Express each requirement as a class or property of the LC ontology, or as a separate entity when the ontology has no equivalent (lists, subscriptions, funds). Use MARC21 and UNIMARC only at the boundary, with tested round trips. Do not copy legacy Koha frameworks or concepts.
5. **Proof against the oracle.** Circulation, fines, holds, protocols, and migration have recorded Koha scenarios. Differences require an approved deviation.
6. **Cover failure cases.** Test refusals, limits, concurrency, and invalid data. No placeholders, mocks in place of behavior, or TODOs without issues.
7. **Vertical slice.** Deliver the specification, model, command, screen, index, Koha migration, and proof in the same item. Finish each item before opening the next.

Starting with the first item of the [evolution roadmap](docs/architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), the vertical slice of rule 7 also delivers what follows, whenever it applies (Paulo, 2026-12-19, decision F-02 of the v7.5 audit). This adds to the seven rules and removes nothing from them:

- **a. Entry through a hub.** Every new or changed screen is in the screen registry with a home, a permission, a name in both languages, and a way back, and can be reached by keyboard from its hub. No entry without a destination and no "coming soon" marker.
- **b. History.** What the item writes shows in the History of the entity, through the audit reader.
- **c. A configuration surface when there is a choice.** When the item introduces or touches an institutional choice, the choice goes into the choice registry with its declared effect, appears under Administration with an impact preview and history, and has the same effect at the desk, in the OPAC, and in the protocols. Installation and operation keys stay in `elzevir.toml`.
- **d. Refusals explained with their source.** Every refusal states the fact, the value, the source (which rule or choice, at which scope), and the next step.
- **e. Glossary terms.** New interface text uses the glossary terms in both languages.
- **f. A declared exit class.** The pull request states the class at which the item closes: **N2** (behavior proven by execution), **N3** (parity shown against the Koha oracle), or "N2, awaiting N4" for interface not yet validated with people. No item closes at N1.
- **g. The inverted probe.** Where an audit probe proved the failure, the acceptance proof is the same probe with its assertions inverted, added to the suite.
- **h. The ten interaction questions**, answered in the pull request by every item that touches the interface.

"Not applicable" is a valid answer to any line, with the reason stated. Without a reason, the line is open.

**The four proof classes** are never mixed. **N1:** capability identified in code, by reading; it closes no item. **N2:** behavior proven by execution, with an automated test or a browser script that passes. **N3:** parity shown against Koha, with a scenario recorded on the oracle. **N4:** a complete journey validated by a person who really uses the system, in a validation session. An item can be at N3 and still await N4: parity of a rule does not say the screen serves the person at the desk.

**The ten interaction questions.** Each answer is "yes, and here is the proof", "not applicable, because…", or "no". A "no" keeps the item open.

1. Is the screen in the registry, with a home, a permission, a name in both languages, and a way back?
2. Can it be reached by keyboard from its hub?
3. Are the initial focus and the focus after each response in the right place?
4. If it receives barcodes, does it follow the "operate by barcode" field pattern: no lost scan, the field empty and ready after each one, and the result stated in the result strip?
5. Do lists follow the list pattern: total, page, sorting, and no silent cut?
6. Do refusals state the fact, the value, the source, and the next step?
7. Without permission, is the answer the refusal page that explains, and not a dead link or a raw error?
8. Does the form warn before losing what was typed, and handle the edit conflict?
9. Does what was done show in the History of the entity?
10. Does the text pass `check-terms`?

`cargo xtask check-entries` (item `W1-5a`) compares the registry of staff screens, `data/elzevir/staff-screens.json`, with the router, so a new staff screen is declared there in the pull request that adds it. It also asks that every screen has its line in `data/elzevir/screen-conformance.tsv`, the report of these ten answers, which `node e2e/screen-conformance.mjs <elzevir binary> --write` writes, and that the number of "no" never grows ([screen conformance](docs/specs/interface/screen-conformance.md)). Until the registry draws the hubs, answer question 1 also by showing where the screen is reached and with which permission. `cargo xtask check-terms` checks interface text against the glossary, `data/elzevir/glossary.json` ([glossary](docs/specs/interface/glossary.md)): new text uses its terms, and a word it lists under `avoid` needs an exception with its reason. The interaction patterns the questions name enter the interaction specification with item `T-DOC-03`.

Keep PRs small (up to ~500 lines) and focused on one subject. Write Conventional Commits in English, for example `feat(circ): ...` and `fix(marc): ...`. Source files start with `// SPDX-License-Identifier: GPL-3.0-or-later`.

## Concurrent work and integration

Several agents and people work on `main` at the same time. Integration has two layers, kept apart on purpose ([pr-integration.md](docs/development/pr-integration.md)):

- **Deterministic (GitHub Actions, [`pr-integration.yml`](.github/workflows/pr-integration.yml)).** Turns auto-merge on for every ready pull request from this repository to `main`, keeps one branch at a time up to date with `main` when the ruleset requires it, and leaves one status comment on each pull request that is blocked by a conflict or failing checks. It never resolves conflicts, changes code, runs pull request code, or bypasses the rulesets (four required Ubuntu checks, no force push). There is no need to turn auto-merge on by hand, and agents do not copy this logic into their own steps. To keep a pull request from merging, mark it as a draft or add the `hold` label.
- **Semantic (coding agents).** Everything below. Only an agent or a person can judge intent.

### Preventing conflicts

1. **Start from the latest `main`.** Fetch and branch from `origin/main` right before implementing, and merge `origin/main` again before each push when it moved.
2. **Look for concurrent work first.** List the paths you expect to change and run `python3 -I tools/pr-integration.py overlaps <path>...` (a path ending in `/` covers its folder). Check the open pull requests it names for the same modules, interfaces, migrations, Fluent messages, specifications, and contracts in doc 04/05. When one changes what you depend on, build on its branch or wait for it, and say so in your pull request; do not reimplement or reshape its work.
3. **Touch shared files as little as possible.** The hot spots are the `MIGRATIONS` list and the `*_VERSION` constants in `schema.rs`, `digest.rs`, `tests/data/rewind_*.sql`, `lib.rs` module lists, the Fluent `main.ftl` files, `elzevir.css`, and generated files. Add Fluent messages next to the messages of the same feature, not at the end of the file. Never hand-edit generated files; run the generator.
4. **No unrelated changes.** No drive-by refactors, renames, reformatting, or reordering in shared files. Keep pull requests small (~500 lines), cohesive, and independently mergeable; split dependent work into a chain and name the order in each description.

### Resolving conflicts

When a branch is behind or conflicts, merge `origin/main` into it (never rebase or force-push a branch that others may have built on, and never push to `main`). Then:

1. **Read both intents first.** For each conflicted hunk, read the commit or pull request that introduced the other side and state, in one sentence each, what both sides do. Resolve only when the result keeps both behaviors.
2. **Never take a side blindly.** `git checkout --ours/--theirs`, `-X ours/theirs`, and deleting the other side's code to make the conflict go away are forbidden unless that side is provably obsolete; say why in the merge commit.
3. **Reconcile, do not just concatenate.** Shared interfaces and signatures, callers on both sides, dependencies in `Cargo.toml` and `Cargo.lock` (regenerate the lock file with `cargo`), Fluent keys in both languages, tests, specifications, and contracts. Generated files are regenerated (`cargo xtask codegen`), never merged by hand.
4. **Migrations.** Migrations already on `main` keep their numbers. Move your migrations after them: update your `*_VERSION` constants, the numbers in comments and in the rewind files' "Undo migrations" headers, your `DROP` statements in rewind order, `PRAGMA user_version` in tests, and keep both sides' entries in the digest exclusion list. Never edit or reorder a migration that is on `main`.
5. **Look for semantic conflicts too.** A clean textual merge can still break: a renamed function used by new code, a changed rule or default, a duplicate Fluent key or route, two migrations creating the same table, an index field added on one side only. Search for uses of everything the other side changed.
6. **Revalidate.** Run every check in "Before opening a PR" after the merge, plus the scenarios of the parity areas either side touched. If that needs the oracle and it is unavailable, follow the oracle rule above.
7. **Escalate instead of guessing.** When intents contradict, a resolution would drop or change behavior, the conflict touches a ruleset or workflow, data or a released migration, a security boundary, or an architectural contract, or you are not sure: do not push a resolution. Add the `hold` label, explain both sides and the options in the pull request, and ask Paulo.

## Evidence without images

Never save or commit PNG files (or other raster images) as proof: screenshots, screen captures, visual references or comparisons, before and after pictures, or evidence of a test, benchmark, milestone, or browser run (Paulo, 2026-12-21). This applies to `docs/evidence/`, specifications, handoff files, pull request branches, and every other folder.

- Record evidence as text: the command and its output in a log, a short JSON or TSV summary, CLI output in a code block, a snapshot (`insta`), or an assertion in a test or browser script that passes.
- A script that takes screenshots (for example `tools/panel/capture_dashboard.py`) writes them to a temporary folder outside the repository. Describe what they showed in text.
- `.gitignore` ignores `*.png`. The only exception is the desktop icons in `desktop/icons/`, which the Tauri build lists in `desktop/tauri.conf.json`. A new product asset that truly needs a PNG gets its own explicit exception in `.gitignore`, with the file that references it, in the pull request that adds it. Never use `git add -f` to commit an evidence image.

## Data, privacy, and secrets

- Keep Koha backups, patron data, passwords, tokens, and instance addresses that contain credentials out of the repository.
- Koha test instances are disposable and separate from production. Do not read patron data beyond the sample patron record. If real data appears, stop and report it.
- Test fixtures use fictional patrons.

## How to write (code, docs, and responses)

- Be objective and verifiable. State what you did, what you tested, and the result. Say when you did not test something.
- Do not invent APIs, crates, Koha functions, or numbers. Check the code or documentation before citing them.
- Write repository documentation and code in English. Portuguese interface text belongs exclusively in the pt-BR Fluent language pack.

Run `cargo xtask check-english` to check Markdown prose and Rust comments.
`cargo xtask ci` runs the same check. It uses a small Portuguese vocabulary
and accent clues, so it flags likely regressions. Keep prose in English and
put exact commands and identifiers in code spans or blocks. The documented
exceptions are in `tools/i18n/english-allowlist.tsv`.
