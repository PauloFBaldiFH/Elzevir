# Elzevir: implementation approach and proposed improvements

> Status: proposal for discussion. Supplements [01-architecture-assessment.md](01-architecture-assessment.md).
> Date: 2026-11-12. Project license: GPL-3.0-or-later.

Document 01 says **what** to build and **which components** to use. This document explains **how** to build it: coding rules, data modeling, transactions, tests, the concrete sequence of initial tasks, and the improvements I propose beyond the original plan.

---

## 1. Coding principles

1. **The domain is pure.** `elzevir-domain` performs no I/O and reads no clock, database, network, or disk. It receives everything as parameters (including "now" and the calendar) and returns decisions. This makes rules such as due dates, fines, and the hold queue testable in microseconds without mocks.
2. **Impossible states do not compile.** Use `enum`s and *newtypes* in place of loose strings and `bool`s. Use `ItemStatus::OnLoan { loan_id, due }` in place of `onloan: Option<Date>` + `itemlost: i32` + `withdrawn: i32`, as in Koha.
3. **Errors are typed and part of the rule.** A refused checkout returns `Err(CheckoutRefusal::PatronDebtOverLimit { owed, limit })`, which the interface translates into a message. Keep `panic!` out of request paths.
4. **One rule, one place.** A single rule resolution function (§4) resolves each policy (how many loans, how many renewals, how much to charge in fines). Koha spreads that logic across dozens of places.
5. **Small, typed configuration.** Each new option requires a written justification in the spec. Target: fewer than 100 preferences in v1, compared with ~935 in Koha.
6. **No magic numbers in the database.** Status codes, types, and categories are `TEXT` with `CHECK` constraints or reference tables. Avoid integers with implicit meanings.

## 2. Layers and dependency rules

```mermaid
flowchart LR
    BIN["elzevir"] --> AI["elzevir-ai"]
    BIN --> IDENTITY["elzevir-identity"]
    IDENTITY -. implementa .-> PORTS
    AI --> DOM
    WEB["elzevir-web / api / protocols"] --> APP["elzevir-app"]
    APP --> DOM["elzevir-domain"]
    APP --> PORTS["traits: repositórios, índice, relógio, e-mail"]
    STORE["elzevir-store"] -. implementa .-> PORTS
    SEARCH["elzevir-search"] -. implementa .-> PORTS
    STORE --> DOM
    SEARCH --> DOM
```

- `elzevir-domain` depends on no other Elzevir crate.
- `elzevir-app` knows only the traits (ports). The concrete implementations (SQLite, Tantivy, SMTP) are injected into the binary.
- The web never accesses the database directly. It always goes through a use case.
- CI checks these rules (for example, with `cargo-deny` bans or a simple test against `cargo metadata`).

Expected shape of a use case:

```rust
// elzevir-app: emprestar um item
pub fn checkout(
    tx: &mut WriteTx,           // transação de escrita (SQLite)
    clock: &dyn Clock,
    req: CheckoutRequest,       // leitor, código de barras, biblioteca, operador
) -> Result<Loan, CheckoutError> {
    let patron = tx.patrons().get(req.patron_id)?;
    let item = tx.items().by_barcode(&req.barcode)?;
    let rules = tx.circ_rules().resolve(&RuleKey::for_checkout(&patron, &item, req.branch))?;
    let calendar = tx.calendars().for_branch(req.branch)?;

    // decisão pura, sem I/O
    let decision = domain::circulation::decide_checkout(&patron, &item, &rules, &calendar, clock.now())?;

    let loan = tx.loans().insert(decision.loan)?;
    tx.items().set_status(item.id, ItemStatus::OnLoan { loan_id: loan.id, due: loan.due })?;
    tx.audit().record(AuditEvent::checkout(&loan, req.operator))?;
    tx.outbox().availability_changed(item.instance_id)?;
    Ok(loan)
}
```

## 3. Data modeling

### 3.1 Identifiers

- Internal primary key: `INTEGER PRIMARY KEY` (fast in SQLite).
- Stable public identifier: **UUIDv7** (sortable by time) for bibliographic records, patrons, and items. It appears in URLs, in the API, and in exports. This simplifies migrations, database merges, and linked-data URIs (`https://biblioteca.exemplo/work/<uuid>`).
- Business identifiers (barcode, patron number, ISBN) have their own columns with a unique index where appropriate. They never serve as primary keys.

### 3.2 Multiple libraries from day one

Even with a single library as the first customer, `branch_id` is part of the item, patron, rule, calendar, and permission models from Phase 0. Adding it later is one of the most expensive migrations.

### 3.3 Auditing and history

- Append-only `audit_log` table: who, when, what, and before and after values (JSON). This is equivalent to Koha's `action_logs`, with the audit always written in the same transaction as the change.
- Bibliographic records have **versions**. Each edit saves the previous version. This makes it possible to undo cataloging edits and show "who changed what."
- Deletion of bibliographic records and items is logical (`deleted_at`), with scheduled purging. Koha uses duplicate `deleted*` tables for this. One column is simpler.

### 3.4 Migrations

- Numbered, forward-only SQL migrations (`rusqlite_migration` or a minimal implementation of our own), embedded in the binary.
- On startup, back up the database automatically (`VACUUM INTO`) before applying migrations.
- CI test: create an empty database, apply every migration, and compare against the expected schema (snapshot).

### 3.5 SQLite types

- `STRICT` tables (SQLite 3.37+) so the database rejects incorrect types.
- Dates as ISO 8601 `TEXT` (with time zone for instants), money as `INTEGER` cents, and booleans as `INTEGER` with `CHECK (x IN (0,1))`.
- JSON (`TEXT` with `json_valid`) only for rare bibliographic properties. Keep frequently queried fields out of JSON.

## 4. Rule engines: circulation and calendar

These are Koha's functional core and the source of most of its bugs. Proposal:

**Circulation rule resolution.** Rules are defined over the combination library × patron category × item type, with wildcards (`*`). In Koha 26.06, each of the 57 rule types (`$RULE_KINDS` in `Koha/CirculationRules.pm`) declares its own scope. `max_holds` uses only library × category, and `holdallowed` only library × type. This inventory will be extracted automatically (see [03-reconstruction-strategy.md](03-reconstruction-strategy.md), §3.2). Resolution follows an explicit, documented order of precedence (most specific to most general), implemented in **one pure function**:

```text
(biblioteca, categoria, tipo)  >  (biblioteca, categoria, *)  >  (biblioteca, *, tipo)  >  (biblioteca, *, *)
  > (*, categoria, tipo)  >  (*, categoria, *)  >  (*, *, tipo)  >  (*, *, *)
```

Resolution returns the complete rules struct (`ResolvedCircRules`) in one call. The administration screen shows "which rule applies and where it came from" for any combination.

**Calendar.** Pure functions `next_open_day(calendar, date)` and `due_date(rules, calendar, now)`. Fixed holidays, one-off holidays, closed weekdays, and exceptions per library. Property tests (`proptest`): "the due date never falls on a closed day" and "the due date is never before now."

**Fines.** Pure function `fine_for(loan, rules, calendar, returned_at)`, in cents, with a cap and grace period. The overnight calculation job only calls the function and writes the differences.

**Hold queue.** A pure function takes pending holds and available items and returns allocations. This is an ideal point for differential testing against Koha.

## 5. Concurrency and transactions

```mermaid
flowchart LR
    H1["Handler HTTP 1"] -->|"comando"| Q[["Fila mpsc"]]
    H2["Handler HTTP 2"] -->|"comando"| Q
    J["Job"] -->|"comando"| Q
    Q --> W["Thread escritora: 1 conexão, BEGIN IMMEDIATE"]
    W --> DB[("SQLite WAL")]
    H1 -->|"consultas"| R["Pool de leitura: N conexões"]
    H2 -->|"consultas"| R
    R --> DB
```

- **Writes:** a dedicated thread with the only write connection. Handlers send a transaction closure over a channel and wait for the response (`oneshot`). This eliminates `SQLITE_BUSY` between writers and naturally serializes writes.
- **Batching:** at peak times the writer thread can combine several small transactions into one `COMMIT` (group commit). This is optional and depends on measured need.
- **Reads:** a pool of read-only connections (`r2d2`/`deadpool` or a simple pool), used through `spawn_blocking`.
- **Golden rule:** no network or slow disk calls (SMTP, Tantivy, external HTTP) inside a write transaction. Those effects go to the outbox or the job queue.

## 6. Test strategy

| Level | Tool | Coverage | When it runs |
|---|---|---|---|
| Unit and property | `cargo nextest`, `proptest` | Pure domain rules, parsers | Every push |
| Snapshot | `insta` | MARC ↔ model conversions, RDF output, HTML fragments | Every push |
| Repository | In-memory SQLite or a temporary file | SQL, migrations, transactions | Every push |
| Acceptance | Spec scenarios (given/when/then) run against `elzevir-app` | Each module's behavior | Every push |
| Differential | Containerized Koha + recorded oracle data | Equivalence with Koha | Nightly and when the module changes |
| End to end | Playwright | Critical HTMX screens: circulation desk, cataloging, OPAC search | Before merging into main |
| Fuzzing | `cargo-fuzz` | MARC and MARCXML parsers, search queries | Nightly |
| Performance | `criterion`, `oha` | Targets in §4.5 of document 01 | Nightly, with regression alerts |

**Test data:** a small versioned dataset (a few hundred hand-picked MARC records, including pathological cases) and a large dataset downloaded on demand (open Library of Congress records) for performance testing.

## 7. Daily workflow

- **Short-lived branches and small PRs** (ideally < 400 lines). One PR equals one spec or part of one.
- A PR's **Definition of Done**:
  1. updated spec (if behavior changed);
  2. passing tests at the appropriate level;
  3. `clippy`, `fmt`, `deny`, and `nextest` green;
  4. ADR written for architectural decisions;
  5. interface text in Fluent, with no fixed strings in templates;
  6. no regression in performance targets.
- **Tools:** `just` (task recipes), `bacon` (continuous rebuilds), `cargo nextest`, a devcontainer with pinned stable Rust, and a reference Koha through `koha-testing-docker`.
- **Commits:** Conventional Commits in Portuguese (`feat(circ): ...`, `fix(marc): ...`), which simplifies changelog generation.

## 8. First concrete tasks

### Phase 0: foundations (estimated 2 to 3 weeks for one person)

1. Cargo workspace with the `elzevir-domain`, `elzevir-marc`, `elzevir-store`, `elzevir-app`, and `elzevir-web` crates and the `elzevir` binary.
2. CI in GitHub Actions: `fmt`, `clippy -D warnings`, `nextest`, `cargo-deny`, and dependency rule verification.
3. ADRs 0001 through 0007 based on the decisions in §7 of document 01.
4. `elzevir-store`: open the database with the PRAGMAs, writer thread, read pool, migrations, and a pre-migration backup.
5. `elzevir-web`: axum with a base Askama layout, HTMX, Fluent (English first, then pt-BR), sessions, CSRF, login with Argon2id, and a "hello" page.
6. Typed TOML configuration, structured logs with `tracing`, and a `/health` endpoint.
7. Screen inventory: list captures in `Data/` by module and mark what belongs in v1 (this becomes the spec index).

### Phase 1: MARC and bibliographic model (estimated 4 to 6 weeks)

1. Spec `marc-21-leitura-escrita` → `elzevir-marc`: tolerant ISO 2709, streaming MARCXML, MARC-8 → UTF-8, byte-for-byte round trips for valid cases, and fuzzing.
2. Spec `modelo-bibliografico` → domain `Work`, `Instance`, `Item`, `Agent`, `Subject`, `Identifier`, plus tables and versions.
3. Spec `mapeamento-marc21` → MARC21 ↔ model mapping tables, with snapshots.
4. Lossless export (preserve the source record), with a property test: "importing and exporting without edits returns the same MARC."
5. CLI `elzevir import` and `elzevir export`, with error reporting and a throughput target.
6. BIBFRAME serialization (JSON-LD and Turtle) from the model.

## 9. Additional proposed improvements

In addition to document 01:

1. **LGPD from the start.** Configurable loan history anonymization (after N days or at check-in), patron data export on request, recording the lawful basis and consent, and scheduled purging of inactive patrons. Brazilian libraries require this, and Koha spreads it across the system.
2. **Typst for printed documents.** Receipts, spine labels, patron cards, and PDF reports generated with Typst (an embeddable typesetting engine written in Rust). It replaces Koha's label and card creators with much less code and better typography.
3. **SQL reports with enforceable security.** In place of Koha's unrestricted SQL (which has caused security flaws), run reports on a read-only connection with SQLite's authorizer. Allow only `SELECT` on public views and hide sensitive columns (passwords and identity documents). Predefined reports first, free-form SQL later.
4. **Real-time OPAC availability.** Read item status (available, on loan, on hold) from SQLite when rendering the page. This keeps it correct while avoiding reindexing on every checkout.
5. **Offline circulation (later phase).** A PWA for the desk, with a local queue of checkouts and check-ins synchronized when the network returns. It replaces Koha's "offline circulation" and stays outside v1.
6. **WebAssembly extensions (later phase).** If plugins are needed, use WASM components (`wasmtime`) with a small, isolated API. This avoids loading arbitrary code into the process as Koha does with Perl.
7. **OpenTelemetry.** Traces from each request to the SQLite transaction and Tantivy query, exportable to any tool. This helps demonstrate that performance targets are met.
8. **Incremental, idempotent import.** Each import has a batch identifier. It can run again without duplicating records and can be reversed as a whole (Koha has "undo batch," and here it is native).
9. **One-command installer.** A static binary (musl) + `elzevir init` creates the configuration, database, first administrator, and a systemd service. Provide a `.deb` package and a container image as well. Easy installation is the biggest possible advantage over Koha.
10. **OPAC accessibility and mobile support.** Automated accessibility tests (axe-core through Playwright) in CI. The OPAC must work well on phones, which most patrons use to access it.

## 10. Implementation risks and mitigations

| Risk | Mitigation |
|---|---|
| Specs become bureaucratic and stall progress | A short spec (1 to 3 pages), written with the scenarios, and reviewed within 24 h |
| Endless MARC ↔ model mapping | Map only what search, display, and circulation use. Preserve the rest in the source record |
| Brittle differential tests (Koha changes between versions) | Pin the reference Koha version (26.05.06, the release the oracle runs, see doc 04) and record oracle data in versioned files |
| SQLite is insufficient for a large customer | Measure load targets from Phase 0. Keep repositories behind traits to allow PostgreSQL in the future |
| Scope grows through Koha parity requests | Changes to the "out of v1" list (document 01, §5.1) require an ADR |
