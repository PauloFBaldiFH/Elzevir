# Elzevir: implementation decisions

> Status: approved by Paulo on 2026-11-12 along with the start of Phase 0. Supplements [04-decisions.md](04-decisions.md). This document takes precedence wherever it differs from docs 01 through 03.

Five decisions were still needed before writing code could begin without rework. A sixth section, on integration between domains, was added on 2026-12-20.

## 1. Writer thread interface: typed commands

The rest of the system sends **commands** to the writer in place of functions. Each area has an `enum` with data that has already been validated, and the caller gets the reply over a return channel.

```rust
pub enum WriteCommand {
    Circulation(CirculationCommand),
    Catalog(CatalogCommand),
    // ...
}

pub enum CirculationCommand {
    Checkout { patron: PatronId, item: ItemId, branch: BranchId, operator: StaffId, at: Timestamp },
    Checkin  { item: ItemId, branch: BranchId, operator: StaffId, at: Timestamp },
}

pub struct WriteRequest {
    pub command: WriteCommand,
    pub reply: oneshot::Sender<Result<WriteOutcome, WriteError>>,
}
```

Reasons:

- **Testable without a real database.** A test constructs a command and checks the decision. The same command runs against the Koha oracle in scenarios.
- **Auditing comes with the command.** The serialized command is the `audit_log` record of who requested what and when. Replaying the sequence of commands reproduces the state.
- **Everything goes through the queue.** A submitted function could capture anything (connections, `Arc`s, the clock). A command carries data only.

Rules:

- The current time (`at`) is included in the command and determined at the boundary. The writer never reads the clock.
- The queue is bounded. When it is full, the caller receives `WriteError::Busy` and replies with 503 and `Retry-After`. This never blocks the asynchronous runtime.
- The writer groups commands that arrive together into one transaction, subject to size and time limits. Each command gets its own reply.
- **A reply means the disk has it** (Paulo, 2026-12-31). The writer's connection uses `synchronous=FULL` and, for macOS, `fullfsync=ON`. With `NORMAL`, SQLite in WAL mode asks the disk to store the changes only at a checkpoint, so a power cut could undo work that the screen had already confirmed ([store](../specs/operations/store-shutdown.md#durability-of-a-commit)).

## 2. Multiple institutions: one writer per institution, with limits

Each institution has its own data directory, writer thread, and read pool. Running dozens of institutions on the same server requires limits:

| Resource | Default | Configured in |
|---|---|---|
| Institutions open at the same time | 64 | `[servidor] instituicoes_abertas` |
| Read connections per institution | 4 | `[banco] leitores` |
| Idle time before closing an institution | 15 minutes | `[banco] fechar_apos` |

- An institution is **opened on demand** on the first request to its address and **closed** after the idle timeout. The writer drains the queue, runs `PRAGMA optimize` and a WAL checkpoint, and releases the connections.
- If the open-institution limit is reached, close the least recently used institution (LRU).
- Scheduled tasks for a closed institution reopen it when due and let it close afterward.
- Tantivy follows the same rule. Each institution's index opens and closes with the institution.

## 3. Optimistic precomputation with `row_version`: deferred

In v1 the **writer does everything** in the same transaction. It reads, makes a decision (calling pure domain functions), and writes. Precomputation on read connections with a `row_version` check (doc 03, §1.2) **stays out** until a benchmark shows queueing at the writer.

- The `row_version` column stays in place from the first migration. It is inexpensive and supports fragment caching by version and detection of concurrent edits in forms.
- Revisit when p95 wait time in the writer queue exceeds 20 ms in the circulation benchmark, or when the writer causes import throughput to fall below the target of 2,000 records/s.

## 4. Working formats

### Specification

One specification per feature in `docs/specs/<area>/<nome>.md`, with these sections in this order:

1. **Behavior** in short, verifiable sentences.
2. **Source in Koha**, including consulted subs, screens, and `.t` tests with the path in `reference/koha/`.
3. **Parity**, either `exigida` or `livre` (see doc 04, §2). If required, include the scenarios that prove it.
4. **Edge cases** as a numbered list. Each becomes a test or scenario.
5. **Deviations**, with intentional differences also recorded in `docs/known-deviations.md`.
6. **Out of scope**.

### Differential scenario (YAML)

The file in `scenarios/<area>/<nome>.yaml` runs against Elzevir and the recorded Koha oracle:

```yaml
id: circ-due-date-default-loan
spec: docs/specs/circulation/due-date.md
parity: required
given:
  patron: { category: B }
  item: { policy: emprestimo-padrao, branch: biblioteca-central }
when:
  - checkout: { branch: biblioteca-central }
then:
  - loan: { due: recorded }
```

- The oracle is a real instance with a **real clock** (doc 04, §3). The date cannot be fixed, so the scenario carries no `now`. The person recording notes when the operation occurred, and the recording stores that instant.
- The recording also stores the **effective inputs** that Koha used: the circulation rule resolved for the context (`issuelength`, `lengthunit`, `daysmode`, `hardduedate`, and related fields), the library calendar (closed weekdays, fixed holidays, and individual dates), and the preferences the subroutine reads. Elzevir repeats the calculation from those inputs and must reach the same output.
- `then` says what to compare. The expected value comes from the recording (`recorded`). When the scenario fixes a value, such as a refusal, it must match the recording and Elzevir.
- Rule and field names follow Koha (`issuelength`, `categorycode`) so the runner can translate them without an alias table.
- Use only fictional data or the approved sample patron record. The recorder never reads other patrons.

### Oracle recording

- File `scenarios/<area>/<nome>.koha.json`, next to the scenario, containing the Koha version (matching `koha-lock.json`), scenario hash, operation instant with time zone, effective inputs, and outputs.
- The recorder (`elzevir-scenarios`, binary `oracle-record`) reads the URL and credentials from environment variables, performs the operation through the REST API and staff screens, and **undoes what it did** (returns the item or deletes a rule it created).
- Regular CI never accesses the instance. It checks that each recording matches the current scenario by hash and that Elzevir reproduces its outputs.
- A changed scenario requires a fresh recording. Without access to the oracle, the runner reports a stale recording rather than passing.

### Scenario converted from a Koha test (`.t.yaml`)

Koha's `.t` tests fix all inputs and assert the output with `is()`, so they already serve as an oracle and need no recording. Each becomes `scenarios/<area>/<nome>.t.yaml`, with one case per assertion:

```yaml
id: calcfine-t
spec: docs/specs/circulation/fines.md
parity: required
source: t/db_dependent/Circulation/CalcFine.t   # relativo a reference/koha/
defaults:                                        # contexto comum a todos os casos
  CalculateFinesOnReturn: 1
  rule: { fine: "1.00", lengthunit: days, chargeperiod: 1 }
cases:
  - name: Test basic functionality               # a descrição do is() no Koha
    context: { rule: { overduefinescap: "0" } }  # mesclado por cima de defaults
    state: !on_loan { due: "2000-01-01T00:00" }  # ou: available
    event: !checkin { at: "2000-01-30T00:00" }   # !checkout, !renew, !checkin
    expect: { fine: "29.00" }                    # e/ou due: "AAAA-MM-DDTHH:MM"
```

- The case runs against the domain's pure `transition()`. Dates are civil dates in the context's `timezone` (UTC by default).
- The context uses Koha names for rules (`issuelength`, `renewalperiod`, `daysmode`, `fine`, `firstremind`...), preferences (`useDaysMode`, `ReturnBeforeExpiry`, `finesCalendar`...), `calendar` (`weekly_closed`, `annual`, `closed`, `open`), and `library_hours`.
- The Koha test changes preferences and holidays in sequence. Each case records the state in effect at the assertion, and a comment explains when the `.t` depends on a side effect, such as a mutated date.
- YAML anchors and `<<` repeat context. CI runs all cases (`crates/elzevir-scenarios/tests/koha_tests.rs`).

### Logs (`tracing`)

- Use structured events rather than assembled text: `info!(item = %item_id, branch = %branch, "checkout accepted")`.
- Keep messages short, in English, and in the past tense or describing a state. Put data in fields.
- Use spans for each HTTP request, writer command, and scheduled task, with `institution` always present.
- Levels: `error` requires action, `warn` is a handled anomaly, `info` is a business event, and `debug` and `trace` are for diagnostics only.
- **Never** log a patron's name, ID document, email, telephone, or address, or any passwords or tokens. Patrons are identified exclusively by internal ID.
- JSON output in production and readable terminal output in development.

## 5. Toolchain and lints

- **Rust is pinned** in `rust-toolchain.toml` (1.97.0), with **edition 2024** and the same `rust-version` in the workspace. Updating the version gets its own PR.
- **Workspace lints** in `Cargo.toml`, inherited by every crate through `[lints] workspace = true`:
  - `unsafe_code = "forbid"` in all crates. If `elzevir-marc` ever needs `unsafe` (only with a benchmark), it changes its own lints in a PR explaining why.
  - Forbidden in production code: `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, `indexing_slicing`, `string_slice`, `exit`, `dbg_macro`, `print_stderr`, `float_arithmetic`.
  - `allow_attributes` and `allow_attributes_without_reason`: exceptions only with `#[expect(lint, reason = "...")]`, which also fails once no longer needed.
  - `clippy::pedantic` as a warning, with CI running under `-D warnings`.
  - Tests may use `unwrap`, `expect`, `panic`, and indexing freely (`clippy.toml`).
- **CI** (`.github/workflows/ci.yml`, pull requests, Ubuntu only): `fmt`, `clippy`, `cargo xtask ci` (layers and file size), `cargo-deny`, and `nextest` on Linux x86_64, linked with `mold`. After the merge, `main.yml` runs the same jobs again and `nextest` on Linux ARM64 and Windows x86_64 and ARM64 (2026-12-11, to cut pull request CI time). Runs of `main` go one at a time and only the newest commit waits, so merges that arrive close together share the run of the last one (2026-12-21, to leave runners for pull requests). The last job keeps an issue open while the full run fails, instead of requiring Windows on pull requests (Paulo, 2026-12-21). macOS left the matrix on 2026-11-12 because its runners are slow. It returns when the project needs to validate that platform.

## 6. Integration between domains

> Added on 2026-12-20 (item `T-DOC-13` of the [evolution roadmap](03-reconstruction-strategy.md#evolution-roadmap-v75-audit), approved by Paulo on 2026-12-19). The first five decisions date from 2026-11-12.

The domains are Circulation, Patrons, Catalog, Authorities, Repository, Serials, Acquisitions, Reports, Portal, and Administration, with the audit trail and the settings serving all of them. Five rules say how one domain uses what belongs to another. The first three already describe the code and are now stated. The last two bind every new item from the first reading port between domains (`W1-5b`) on; code that predates them moves to the rule when its roadmap item touches it.

1. **One owner per datum.** Each entity has one domain that writes it. The others read it through a port of the owner, declared in `elzevir-app` and implemented by the store or the search, as the layers already require (`tools/layers.json`). A reading port between domains has a name, states the permission it applies, and returns what the consumer shows and nothing else: a count, a badge, a status. `PendingReader` (pending counts for the home) and `HistoryReader` (who changed an entity) are ports of this kind. A consumer never queries the owner's tables and never keeps its own copy of the owner's data.

2. **Description carries no transaction.** The BIBFRAME core gets no field for circulation, acquisitions, or subscriptions. What a catalog block shows from another domain (items on loan, holds, orders, subscriptions) is read at the moment of display, through the owner's port and under the owner's permission. MARC stays at the boundary, as in doc 04.

3. **The patron only by the patron's route.** Only Patrons and Circulation receive patron data. Acquisitions keeps who made a suggestion and Serials keeps who is on a routing list; in both, the module's screen shows the patron only to staff who hold the patrons permission, and the link goes to the patron record's own route, which writes to the audit trail. Everywhere else a domain gets counts, with no names. This extends the catalog and patrons boundary of the interaction specification, §18, to every domain.

4. **A reaction between modules is an effect, not a call.** When a fact in one domain must cause something in another, the first writes the fact and the second reacts to it. The effect queue (`effect_outbox`) already does this for the indexes, in the same transaction as the command. Business reactions use the same queue: an item received from an order, an item that becomes available for the first time, an issue received, a hold that is ready, an authority renamed, a policy choice changed. A reaction is then visible (the queue can be read), repeatable after a failure, and testable by itself. A command of one domain does not call the application service of another to make it react. Direct calls were considered and set aside: they are simpler for two reactions and couple the domains when there are twenty, and the queue already exists and is transactional.

5. **A bridge has a way there, a way back, and a permission.** Every link from a screen of one module to a screen of another declares where the return leads and applies the permission of the destination. A bridge is not shown to someone who lacks the destination's permission. The screen registry (`W1-5a`) is where a bridge is declared.

**Checks.** `cargo xtask check-layers` already enforces the layer half of rule 1. Three further checks are proposed here and are not built by this document; each belongs to the item named:

- Rule 2: a check that the BIBFRAME core modules of `elzevir-domain` import no circulation, acquisitions, or serials type. It fits in `check-layers`, with a module-level table beside `tools/layers.json`, in the item that first shows a badge from another domain on an Instance.
- Rule 3: a test that renders every staff page outside Patrons and Circulation for an account without the patrons permission, and fails when a fixture patron's name, card number, or ID number appears. It extends the boundary tests of §18 and fits in `W2-09`.
- Rule 5: `cargo xtask check-entries` (`W1-5a`) refuses a bridge whose destination has no entry or whose permission differs from the one the destination's route applies.

Rule 4 has no mechanical check proposed: whether a call between services is a reaction is a judgment for review.
