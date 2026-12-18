# Elzevir: Horizon-inspired reconstruction strategy

> Status: proposal for discussion. Supplements [01](01-architecture-assessment.md) and [02](02-implementation-approach.md).
> Date: 2026-11-12. Functional reference: Koha 26.06.00.052 (then in `koha/`, now Koha 26.05.05 in `reference/koha/`). Elzevir license: GPL-3.0-or-later.
>
> **Update (2026-11-12):** the target version is now the latest stable release, **Koha 26.05.05** (the same as the test instance), and the reference code moves to `reference/` outside the Cargo workspace. The file references below were verified against 26.06 and will be checked again during the switch. MARC reading switched to buffered streaming (§2.2 item 1), Phase 0 became leaner (§4), and English is the primary language. Decisions consolidated in [04-decisions.md](04-decisions.md).

**Horizon** ([horizon-rust/horizon](https://github.com/horizon-rust/horizon)) is a Rust reimplementation of Minecraft: Java Edition 26.3, with no Java in the final program, published under the MIT license by Ludovic Marie and collaborators. It is the closest case to Elzevir today: a large legacy system rebuilt in Rust **from its behavior**, with parity **measured** against the original. In November 2026, the project reports 326 parity harnesses, each running the original game and Horizon with the same inputs and comparing outputs, and 0 open player-visible gaps out of 833 found.

This study draws on the repository's own engineering documentation (sources at the end). For each technique, it gives **what Horizon does** with a reference and **how Elzevir applies it**. I identify my inferences explicitly.

## Contents

- [0. Horizon on one page](#0-horizon-on-one-page)
- [1. Architecture and concurrency](#1-architecture-and-concurrency)
- [2. Memory, compact structures, and zero-copy](#2-memory-compact-structures-and-zero-copy)
- [3. Functional reconstruction: Koha 26.06 → Elzevir](#3-functional-reconstruction-koha-2606--elzevir)
- [4. Actionable plan: Phases 0 and 1](#4-actionable-plan-phases-0-and-1)
- [5. What **to avoid** copying from Horizon](#5-what-to-avoid-copying-from-horizon)
- [Sources](#sources)

---

## 0. Horizon on one page

| Horizon principle | Where it is documented | Elzevir equivalent |
|---|---|---|
| **Pinned target version.** The target behavior is Minecraft 26.3, pinned in `research-lock.json` (jar SHA-1 hashes) and a generated `version.rs`. | `docs/rust-parity.md`, `docs/version-ports.md` | Koha **26.05.05** (latest stable) pinned in `koha-lock.json` and a generated `koha_version.rs` |
| **The original is the oracle.** Each harness runs a Java oracle on the actual jars and a Rust probe on the same inputs and compares them. "A harness is the specification for its area. Never delete one." | `docs/rust-parity.md`, `docs/parity-workflow.md` | Real containerized Koha serves as oracle. Each differential scenario specifies behavior |
| **Parity concerns what users observe.** Performance work may change internal order as long as users cannot notice. Any observable change goes behind a setting and is documented. | `CONTRIBUTING.md`, "When it doesn't have to be 1:1" | Dates, amounts, queues, and messages match Koha. Internal structure is free to differ |
| **Port ledger.** `tools/port_ledger.py` lists each method of the original beside the Rust function that ports it, in both directions, and shows gaps. | `docs/port-ledger.md` | Koha → Elzevir ledger for the ~6,000 Perl subs in `C4/` and `Koha/` |
| **Generated data, rewritten logic.** Generators produce versioned Rust tables (packet IDs, version constants) from reports from the original. The logic is handwritten and checked by harnesses. | `docs/version-ports.md` | Koha extractor + code generation. Circulation, holds, and fines rules are rewritten |
| **Layers with a dependency rule checked in CI.** Engine (only the original behavior), platform (extension points), and product (extras). | `docs/layers.md` | Core with Koha parity, platform, and Elzevir extras |
| **One codebase for every role.** The integrated and dedicated server run the same code, selected by an `ExecutionRole`. | `docs/server-levels.md` | One binary: web server, import, jobs, and SIP2 on the same core |
| **Measure before making claims.** Benchmarks against the original and the competitor (Pumpkin), with published methodology, built-in allocation counters, and heap census. | `docs/benchmark.md`, `docs/memory.md`, `docs/server-next.md` | Benchmarks against Koha, with memory and allocation targets in CI |

---

## 1. Architecture and concurrency

### 1.1 What Horizon does

**One state owner and one fixed order.** Game state lives in a `Game` structure, advanced by the tick in the same fixed order as the original: time and weather, scheduled ticks, raids, chunks, block events, entities in list order, and block entities in list order (`docs/server-next.md` §4). A single owner avoids locks throughout the state.

**Parallelism only where it preserves the result** (`docs/server-next.md` §4.2, default mode `tick = "vanilla"`):

1. **Pure work done ahead in parallel and confirmed in order.** Pathfinding and sensors run on all cores against a *read-only snapshot* of the world. The serial loop uses each result if none of the data it read has changed, by checking a **per-section change counter**. Otherwise it recalculates immediately.
2. **Network work after the tick.** Entity tracking, chunk sending, and packet encoding read the advanced state and run in parallel per player while the next tick begins.
3. **Cross-level effects in an ordered log.** In parallel-level mode (§4.1), each level records effects that cross boundaries in an **ordered log** applied at a barrier in the original order.

**Networking off the main thread** (`docs/server-next.md` §5): a fixed pool of I/O threads (`mio`, `epoll`/`kqueue`), **a bounded queue per player** (disconnect when it exceeds the limit), and the main thread just pushes packet bodies. Chunk packets are **compressed once and shared by all players** (`SharedFrames`, with an XXH3-128 hash). A prepared chunk packet stays cached **until a block in that chunk changes**. Entity tracking becomes a **change log (deltas)** in place of rebuilding the entire state every tick.

**Saving off the main thread** (§5.5): the main thread takes a cheap snapshot of a chunk and workers serialize, compress, and write it.

**Exactness is checked** (§4.3): every parallel phase has a switch to run it serially (`HORIZON_SERIAL_TICK=entities,hub,...`). A harness runs the same scenario both ways and compares a **state digest** at every tick. A phase enters the default mode only after passing this comparison. The faster, non-identical mode (`tick = "regions"`) exists as a documented **opt-in**.

**One codebase, multiple roles** (`docs/server-levels.md`): integrated and dedicated servers execute the same code. An `ExecutionRole` chosen before construction decides which features are enabled.

**Protocol and rules are separate:** `horizon-protocol` contains only codecs, framing, encryption, and packets. Rules live in `horizon-world` (behavior without a game loop) and in `Game`. Packet IDs are **generated** (`crates/horizon-protocol/src/ids.rs`, from the original's `packets.json`).

### 1.2 How Elzevir applies it

The parallel is direct: Horizon's **tick** is Elzevir's **single writer thread**, and `Game` is the SQLite database with its write connection.

```mermaid
flowchart LR
    subgraph Borda["Borda: pool tokio, sem regra de negócio"]
        WEB["axum: web HTMX e REST"]
        SIP["SIP2: codec"]
        SRU["SRU / Z39.50: codec"]
    end
    subgraph Pre["Pré-cálculo puro em paralelo<br/>conexões de leitura"]
        PC["resolve regras, conta limites,<br/>calcula vencimento e multa<br/>+ registra versões lidas"]
    end
    Q[["Fila limitada de comandos<br/>ordem FIFO"]]
    subgraph W["Thread escritora: dona do estado"]
        V{"versões lidas<br/>ainda valem?"}
        RC["recalcula na hora"]
        C["aplica + audit_log<br/>+ log de efeitos"]
    end
    subgraph Pos["Depois do COMMIT: workers"]
        IDX["indexador Tantivy"]
        NOT["avisos e e-mail"]
        CACHE["invalida caches de fragmentos"]
        PUSH["deltas de disponibilidade<br/>para telas abertas"]
    end
    WEB --> PC
    SIP --> PC
    SRU --> PC
    PC --> Q --> V
    V -- sim --> C
    V -- não --> RC --> C
    C --> IDX
    C --> NOT
    C --> CACHE
    C --> PUSH
```

1. **One owner of mutable state.** Only the writer thread writes. It handles **messages** (`Checkout`, `Checkin`, `PlaceHold`, ...) in arrival order from a bounded `mpsc` queue, without a `Mutex` around domain entities. Arrival order is recorded in `audit_log`, and replaying the log into another database produces the same state. This is our "fixed tick order."
2. **Pure precomputation confirmed in order** (Horizon’s pathfinding pattern). In the HTTP handler on a **read connection**, Elzevir resolves circulation rules, counts loans, calculates the due date and fine, and notes **the versions of the rows it read** (`patron.row_version`, `item.row_version`, and rule and calendar versions). The writer checks those versions (an integer comparison) and recalculates in place if they changed. The time the writer spends per checkout drops to "check + write." This is lock-free optimistic concurrency.
3. **Effect log applied after COMMIT** (Horizon's barrier). Indexing, notices, email, protocol replies, and cache invalidation are recorded as `effect_outbox` rows **in the same transaction** and performed by workers after commit. Keep network and slow disk operations outside the transaction.
4. **Shared frames → shared fragments.** The OPAC HTML for a record, item list, and MARC/BIBFRAME export for a record are generated **once per record version**, cached under `(registro, versão)`, and invalidated when the record changes, like a chunk packet. A thousand users viewing the same book cost one render.
5. **Delta tracking → availability deltas.** Each change in item status produces a delta (`item 123: Disponível → Emprestado`). Open screens (desk, OPAC) receive deltas over SSE and HTMX swaps only that fragment. The full page is never queried again.
6. **Bounded queue per client.** SIP2 and SSE connections have a bounded output queue. A stuck terminal cannot hold up the writer or fill memory (Horizon disconnects clients over the limit, and Elzevir does the same).
7. **Snapshot-based saving.** Back up with `VACUUM INTO` (a consistent snapshot) or Litestream, always in a worker and never in the writer.
8. **Verified exactness.** Batch import and indexing have an `ELZEVIR_SERIAL=import,index` switch. A test runs the same batch serially and in parallel, then compares a **database digest** (hash of normalized tables) and a digest of the indexed document set. Parallelism is enabled only if the digests match.
9. **Exact by default, faster by choice.** Where Elzevir can work faster with an observable result that differs from Koha (for example, a fairer hold queue algorithm), it goes behind a setting disabled by default and gets an entry in `docs/known-deviations.md`.
10. **One binary, multiple roles.** `elzevir serve`, `elzevir import`, `elzevir worker`, and the SIP2 server use the same `elzevir-app`. A `Role` decides which features to enable (for example, `import` does not start HTTP). CLI and screen imports use the same code.
11. **The protocol is only a codec.** `elzevir-sip2` and `elzevir-sru` only translate messages to commands and domain errors to replies. SIP2 field tables are generated (§3.2), like Horizon's packet IDs.

---

## 2. Memory, compact structures, and zero-copy

### 2.1 What Horizon does

- **Global mimalloc allocator** and **per-thread allocation counters without atomic operations** behind an optional `alloc-count` feature (each thread writes only to its own slot). Measured cost is 0.9 to 2.3 ns per allocation, indistinguishable from noise in the game. Another feature, `alloc-census`, marks each allocation with a **tag** and shows live heap usage by tag (`docs/memory.md`).
- **Memory introspection in JSON** (`horizon-ctl memory`): each large structure accounts for its own bytes (chunks, entities, per-player queues, caches, send queue), and the remainder appears as "unattributed."
- **Numeric identities in place of names.** The block-state registry imports the original's **identities and defaults** (35,723 states). Resident sections keep **numeric IDs** through a shared, borrowed registry (`docs/world-data.md`).
- **Palettes and uniform sections.** A section with one value **has no array**. Changes reuse palette slots without repacking everything, and width only changes when needed (`docs/world-data.md`). Identical sections are **shared** between client and server (`docs/memory.md`, `shared_with_server`).
- **Explicit parser limits.** NBT defaults to a cap of 64 MiB, 1 million nodes, and 512 nesting levels (`docs/world-data.md`). Hostile input cannot bring down the process.
- **Mapped data file, decoded on first use** (`docs/server-next.md` §7.3): a versioned binary `server.pack` is memory-mapped, and entries are decoded only when first used. Unread pages do not count toward memory use. Stated target: less than 32 MB idle and startup under 0.1 s.
- **Load on use and release memory afterward** (§7.1, §7.5, §7.6): pools start with the first player and shrink after the last. The benchmark checks that memory returns below the target 60 s after departure.
- **Atomic export writes:** temporary file, `fsync`, and publication by a hard link that fails if the destination exists (`docs/world-data.md`).

### 2.2 How Elzevir applies it in `elzevir-marc` and import

```mermaid
flowchart LR
    F["arquivo .mrc<br/>buffer em fluxo"] --> S["divide por 0x1D<br/>memchr"]
    S --> P["RecordRef zero-copy<br/>rayon, com limites"]
    P --> M["mapeamento<br/>IDs numéricos + arena por lote"]
    M --> Q[["fila limitada"]]
    Q --> W["escritora única<br/>lotes de 2 a 5 mil"]
    W --> O["effect_outbox"] --> I["indexador Tantivy"]
```

1. **Records are borrowed, never copied.** The file is streamed through a reusable buffer. `memchr` separates records at terminator `0x1D`, and each becomes a `RecordRef<'a>` holding slices of the buffer (borrowed until the next record). Mapping with `memmap2` is used only if a benchmark shows a gain, in a single documented `unsafe` block inside `elzevir-marc`. Domain, application, and web crates retain `#![forbid(unsafe_code)]`:

   ```rust
   pub struct RecordRef<'a> { raw: &'a [u8], leader: &'a [u8; 24], dir: &'a [u8] }
   pub struct FieldRef<'a>  { tag: Tag, data: &'a [u8] }      // Tag = [u8; 3], nunca String
   impl<'a> FieldRef<'a> {
       pub fn subfields(&self) -> impl Iterator<Item = (u8, &'a [u8])> + 'a { /* divide por 0x1F */ }
       pub fn text(&self) -> Cow<'a, str> { /* emprestado se já for UTF-8 válido; aloca só para MARC-8/ISO 5426 */ }
   }
   ```

2. **Explicit limits, as in Horizon's NBT.** Records up to 99,999 bytes (the ISO 2709 limit), maximum fields and subfields per record, and maximum depth and size in MARCXML. Records outside the limits go to the batch error report so import continues.
3. **Numeric identities.** As Horizon imports the 35,723 block states as identities, Elzevir imports Koha vocabulary **identities** (language codes, material types, item types, relator terms, categories, branches) into generated records (§3.2) and stores **`u16`/`u32` IDs** in the model. Free values that recur often (subjects, names, publishers) are interned per batch and resolved to entity IDs in one query per batch.
4. **"Uniform section without an array" → store only differences from defaults.** Per-branch and per-category configuration keeps **overrides only**, with the rest inherited from defaults (as `horizon-server import` does with `server.properties`, dropping keys set to their defaults). Items keep only fields that differ from the defaults for their type.
5. **Per-batch arena and reuse.** A batch's intermediate mapping structures live in an arena (`bumpalo`) that is cleared at the batch's end and reused for the next. **My inference:** Horizon does not document arenas in its public repository. The technique follows the same goal (eliminate allocation churn measured by `alloc-count`) and is adopted only if the counter shows a problem.
6. **Short strings outside the heap.** Call number, barcode, and ISBN in `compact_str`. Small lists (repeated subfields) in `smallvec`.
7. **Allocator and measurement from day one.** Global mimalloc allocator, an `alloc-count` feature with per-thread counters, and CI metrics for **allocations per record** in the read and mapping path (initial target < 5) and **constant peak memory** when importing 1 million records.
8. **Introspection.** `GET /admin/memory` (and `elzevir ctl memory`) returns JSON with the size of each cache (fragments, resolved rules, calendar, Tantivy reader), queues, and pools, plus the "unattributed" remainder, in the same format as `horizon-ctl memory`.
9. **Generated data with no startup cost.** Tables extracted from Koha (MARC frameworks, MARC-8, ISO 5426, search fields) are compiled as `static` into the binary, with zero load time and only the pages used entering memory. Target: **startup < 100 ms** and **idle memory < 50 MB** with the database open.
10. **Genuine idle mode.** The import pool, indexer, and SIP2 connections start on demand and shrink afterward.
11. **Atomic export.** Export files (MARC, BIBFRAME, backups) are written to temporary files, synchronized, and published with a rename or hard link. A file is never overwritten halfway.

### 2.3 In collection searches

- **One shared `IndexReader`**, reloaded after each commit, like Horizon's borrowed registry. It is never opened per request.
- **Fast and stored fields** (title, author, year, cover) build the results list **without a SQLite trip per result**.
- **Availability in one query per page** (`WHERE instance_id IN (...)`), updated by deltas on open screens (§1.2, item 5).
- **Result fragment cached by version** (§1.2, item 4): repeating the same popular search costs one index query and no rendering.
- **Generate the schema and field extraction** from Koha's `admin/searchengine/elasticsearch/mappings.yaml` (156 bibliographic fields). Compile code rather than interpreting configuration for each document.

---

## 3. Functional reconstruction: Koha 26.06 → Elzevir

### 3.1 Pin the target, as with `research-lock.json`

- **`koha-lock.json`**: version `26.05.05`, source commit/tag, and SHA-256 of extracted files.
- **Generate `koha_version.rs`** with the target version constants and check it in CI (`--check`), as with Horizon's `version.rs`.
- **Version updates follow a process**, like Horizon's `version_port.py`: run the extractor on the new Koha version, generate the data diff, run all scenarios against the new oracle, and turn differences into an ordered task list. It is not a rewrite.

### 3.2 Extractor and generators: Koha data, our own logic

In Horizon, generators in `tools/` produce versioned Rust files (`ids.rs`, `version.rs`, command order) from reports from the original and Java exporters that run against the jar. Elzevir does the same with Koha. Because Koha and Elzevir are GPL-3.0-or-later, the extracted data **can** be versioned (Horizon cannot version Mojang data, but we can version ours).

| Source in Koha 26.06 (verified in this repository) | Generated in Elzevir |
|---|---|
| `installer/data/mysql/en/marcflavour/marc21/mandatory/*.yml` (~120 thousand lines) and `.../unimarc/mandatory/*.yml` (~69 thousand lines) | `static` tables of MARC21 and UNIMARC tags and subfields (bibliographic and authority) |
| `C4/Charset.pm`, `%chars` table (360 entries) | ISO 5426 → Unicode conversion |
| Library of Congress `codetables.xml` (MARC-8, for which Koha uses the CPAN module `MARC::Charset`, absent from the repository) | MARC-8 → Unicode conversion |
| `admin/searchengine/elasticsearch/mappings.yaml` | Tantivy schema and search field extraction |
| `Koha/CirculationRules.pm`, `$RULE_KINDS` (57 types, each declaring its own scope, monetary flag, and whether an empty value is allowed) | Typed catalog of circulation rules |
| `installer/data/mysql/mandatory/sysprefs.sql` (~935 defaults) + `koha-tmpl/.../admin/preferences/*.pref` (933 with type, options, and description) | **Inventory** for triage and the migrator, never automatic configuration (§3.4) |
| `installer/data/mysql/mandatory/userpermissions.sql`, `userflags.sql` | Permission inventory for RBAC |
| `installer/data/mysql/en/mandatory/*.yml` (debit/credit types, restrictions, authorized values) | Initial vocabularies (numeric identities, §2.2 item 3) |
| `.../marc21/optional/marc21_default_matching_rules.yml` | Default deduplication rules |

Mechanism: an extractor in `tools/koha-extractor` reads YAML and SQL directly. For structures that exist only in Perl (`$RULE_KINDS`, `%chars`), it **runs Perl itself** to emit JSON (equivalent to Horizon's Java exporters against the jar). The JSON goes to `data/koha-26.06/` with a SHA-256 manifest. `cargo xtask codegen` generates the Rust in `crates/elzevir-data/src/generated/`, which is versioned and checked in CI with `--check`.

### 3.3 Koha → Elzevir ledger (Horizon's `port_ledger`)

Horizon matches each method from the original to the Rust function that ports it, first by a **comment convention** (`/// \`Classe.metodo\`: o que faz`) and then by heuristics (same name, same rare constants, same IDs). It shows coverage and gaps by package.

In Elzevir:

- **Convention:** any function that reconstructs Koha behavior begins its comment with the source.

  ```rust
  /// Koha: `C4::Circulation::CalcDateDue`. Calcula o vencimento a partir das regras e do calendário da unidade.
  pub fn due_date(rules: &LoanRules, cal: &Calendar, now: Zoned) -> Result<Zoned, DueDateError> { ... }
  ```

- **`tools/koha_ledger`** indexes the ~6,000 subs in `C4/` and `Koha/` (package and name are straightforward to extract from Perl) and the Rust functions carrying the comment. It answers `where C4::Circulation::AddIssue`, `what crates/elzevir-domain/src/circ.rs:120`, `coverage --module Circulation`, and `gaps`.
- Categories as in Horizon: **ported**, **mapped** (solved another way, with justification), **discarded** (absent from Elzevir, with justification), **trivial** (accessor without behavior), **pending**.
- The coverage report by module becomes the README's **parity panel**, on Horizon's scale of 0, 0.25, 0.5, 0.75, and 1 per subsystem.

### 3.4 Koha mechanisms replaced by modern equivalents

| Koha 26.06 | Problem | Elzevir | Horizon technique that inspired it |
|---|---|---|---|
| ~935 global `systempreferences`, text keys and values | Untyped, almost all global | **Typed `elzevir.toml`** + per-branch and per-category overrides in the database, preserving only differences from defaults. `elzevir import-koha-prefs` reads the Koha table: keys with a field go to the appropriate section, non-default keys without a field go to `[koha_legado]` for review, and keys set to default are discarded. Page "For Koha administrators: each syspref beside its field" | `server.toml` × `server.properties` and the `owners.md` page |
| `circulation_rules`: 57 types, text values | Repeated resolution in many places | Generated catalog + typed structs by scope + **one** resolution function explaining where each value came from | Generated data, rewritten logic |
| States encoded as letters and flags (`reserves.found`: `W`, `T`, `P`, plus `items.onloan`, `itemlost`, `withdrawn`, `damaged`, `notforloan`) | Impossible states are representable | **Deterministic state machines** in Rust (`enum` + pure transition function). Every transition tested against the oracle (§3.5) | "Return typed errors where Java throws an exception" |
| Zebra / Elasticsearch | External service | **Embedded Tantivy**, schema generated from `mappings.yaml` | Generators from original data |
| Template Toolkit + jQuery + DataTables | Heavy screens | **Askama + HTMX**, fragments cached by version (§1.2), and deltas over SSE | `SharedFrames` and delta tracking |
| Notices editable by the library (TT and `<<campo>>` syntax) | Must support runtime editing | **Sandboxed MiniJinja**, with an explicit variable list. Askama compiles templates and is unsuitable for editable text | — |
| PDFs with `PDF::Reuse`/`PDF::API2` (labels, patron cards) | Fixed, manual coordinates | Embedded **Typst**, `.typ` templates | — |
| `background_jobs` + RabbitMQ (STOMP) and ~56 scripts in `misc/cronjobs` | External services and scheduling | **SQLite queue + internal scheduler**, with a status screen | One binary, multiple roles |
| `userflags` (bitmask) + `user_permissions` | Hard to audit | **RBAC** (roles × permissions × branch) | — |
| Plack/Starman + Memcached | Multiple processes and external cache | **axum** in one process, internal caches measured by introspection (§2.2 item 8) | `horizon-ctl memory` |
| `C4/SIP` with its own logic | Rules duplicated outside circulation | **SIP2 codec** over the same commands (§1.2 item 11) | `horizon-protocol` separate from rules |
| Koha database updates (`installer/data/mysql/db_revs`, 662 files from 21.06 to 26.06) | — | The migrator accepts **Koha 26.06**. Older databases are upgraded first **by Koha's own updater** (in the oracle container) and then migrated. Porting 662 revisions is not worthwhile | Horizon ported *DataFixers* because old worlds are the common case. Here the official tool already handles it |

### 3.5 Deterministic state machine tested against the oracle

The circulation core becomes a small set of pure state machines:

```rust
pub enum ItemState {
    Available,
    OnLoan   { loan: LoanId, due: Zoned },
    OnHold   { hold: HoldId, pickup: BranchId, expires: Date },   // Koha: reserves.found = 'W'
    InTransit{ from: BranchId, to: BranchId, reason: TransferReason }, // Koha: 'T' / branchtransfers
    Processing { hold: HoldId },                                  // Koha: 'P'
    Lost { since: Date, kind: LostKind },
    Withdrawn,
    NotForLoan(NotForLoanReason),
}

pub enum CircEvent { Checkout{..}, Checkin{..}, Renew{..}, HoldPlaced{..}, HoldFilled{..}, MarkLost{..}, ... }

/// Pura: sem I/O, sem relógio, sem aleatoriedade. Mesmo estado + mesmo evento = mesmo resultado.
pub fn transition(state: &ItemState, event: &CircEvent, ctx: &CircContext) -> Result<Transition, Refusal>;
```

Porting rules in the spirit of Horizon's "rules every port keeps" (it imitates Java `Math`'s exact arithmetic and `Random`'s draw order):

- **Date arithmetic matching Koha:** installation time zone, loan units in both days **and** hours, Koha calendar modes (`useDaysMode`, default `Calendar`), end-of-day rounding.
- **Money matching Koha:** integer cents, with the same rounding and caps as Koha's fines.
- **Identical observable ordering:** hold queue order and order of displayed lists (Koha sorting depends on MySQL collation, and Elzevir reproduces the same ordering wherever visible).
- **Typed errors where Koha only refuses:** each refusal has a variant (`Refusal::TooMany`, `Refusal::DebtOverLimit`, ...), mapped to the same message and SIP2 code as Koha.

Verification, as with Horizon's harnesses:

```mermaid
flowchart LR
    SC["cenário YAML<br/>estado inicial + eventos + data fixa"] --> KO["oráculo: Koha 26.06 em container<br/>libfaketime + fixtures SQL + API REST/SIP2"]
    SC --> AT["sonda: transition() do Elzevir"]
    KO --> NK["traço normalizado<br/>estado a cada passo, datas, valores, mensagens"]
    AT --> NA["traço normalizado"]
    NK --> D{"traços iguais?"}
    NA --> D
    D -- sim --> OK["passa"]
    D -- "não, mas listado em desvios conhecidos" --> OK
    D -- não --> BUG["falha"]
```

Applied techniques from `docs/parity-workflow.md`:

- **Record and reuse the oracle.** Horizon has a shim that records each Java oracle run and reuses it while inputs remain unchanged. After a Rust-only change, a harness drops from 53 s to 5 s. In Elzevir, Koha outputs are recorded by scenario hash in `conformance/koha-26.06/`. Regular CI compares against recordings without starting Koha. A nightly job, or `--fresh`, records them again.
- **Run only what a change affects.** Horizon records each harness's file dependencies and reruns only affected harnesses. Each Elzevir scenario declares its module (`circ`, `holds`, `fines`, `calendar`) and CI matches that against changed files.
- **Detect instability.** New or changed scenarios must pass 3 times in a row before merge, as in Horizon's gate.
- **Koha tests as a source.** `t/db_dependent/Circulation/*.t` (for example `CalcDateDue.t`, `CalcFine.t`, `TooMany.t`, `Returns.t`), `Holds*.t`, and `HoldsQueue*.t` become YAML scenarios.
- **Record real protocol traffic.** An SIP2 proxy between a self-checkout terminal and Koha records real sessions, which are replayed against Elzevir and compared field by field.
- **Never delete a scenario.** As in Horizon, the scenario is the specification. It changes only with an entry in `docs/known-deviations.md`.

### 3.6 Layers checked in CI

Horizon separates **engine** (only original behavior), **platform** (extension points), and **Horizon** (product extras). A script reads `cargo metadata` and fails CI if a crate depends on a layer it is forbidden to use.

| Elzevir layer | Contents | Can depend on |
|---|---|---|
| **Core** | Koha parity: catalog, circulation, holds, fines, calendar, MARC, search | core |
| **Platform** | Typed configuration, RBAC, i18n, themes, hooks and extension registries, introspection | core, platform |
| **Elzevir** | Features absent from Koha: LGPD tools, Typst, panels, migration wizard, real-time deltas, future plugins | platform, Elzevir |
| **Tools** | Extractor, codegen, ledger, scenario runner | any layer. Production code never depends on them |

Extras that change something observable compared with Koha start **disabled**, as in Horizon. Another Horizon practice is the file size limit (a Rust file over 3,000 lines cannot grow. Their `game.rs` reached ~21,700 lines and slows incremental builds).

---

## 4. Actionable plan: Phases 0 and 1

Supersedes the lists in doc 02, §8. Each task names its applicable Horizon technique and completion criteria.

Phase 0 priorities: workspace, CI, `elzevir-store`, and `elzevir-marc` first. The method's tools (extractor, ledger, runner) start small to avoid consuming the phase. The scenario runner opens Phase 1.

### Phase 0: foundations

| # | Task | Technique (section) | Done when |
|---|---|---|---|
| 0.1 | Workspace: `elzevir-domain`, `elzevir-data`, `elzevir-marc`, `elzevir-store`, `elzevir-app`, `elzevir-web`, `elzevir-sip2` (empty), `elzevir` (bin), and `xtask`, plus `tools/layers.json` | Layers (3.6) | `cargo build` passes and `xtask check-layers` fails on a forbidden test dependency |
| 0.2 | CI: `fmt`, `clippy -D warnings`, `nextest`, `cargo-deny`, `check-layers`, file size limit, `codegen --check` | Layers and generators (3.2, 3.6) | CI green on main |
| 0.3 | `koha-lock.json` + generated `koha_version.rs` | Pinned target (3.1) | `--check` fails if the lock changes without regeneration |
| 0.4 | `tools/koha-extractor` v0: only `$RULE_KINDS` (via Perl) | Extractor (3.2) | Reproducible JSON + manifest (two runs, same result) |
| 0.5 | `cargo xtask codegen` → `elzevir-data` with features by group | Generators (3.2) | Circulation rule types accessible in Rust with their scopes. Remaining tables arrive with the complete extractor (1.1) |
| 0.6 | `elzevir-store`: PRAGMAs, **writer thread that owns state**, bounded queue, read pool, `row_version` in tables, `audit_log`, `effect_outbox` | Single owner, verified precomputation, effect log (1.2) | Test with 50 concurrent writers: zero `SQLITE_BUSY`, order of `audit_log` reproduces state |
| 0.7 | mimalloc + `alloc-count` feature + `GET /admin/memory` | Measurement (2.2 items 7 and 8) | JSON with caches and remainder, measured counter cost |
| 0.8 | `elzevir-web` + `elzevir-web-templates` (Askama templates in their own crate, incremental rebuild time measured in CI): axum, HTMX, Fluent (English first), design tokens, Argon2id login, initial RBAC | Layers (3.6) | Playwright tests for login and home page |
| 0.9 | *(moved to 1.0)* | | |
| 0.10 | `tools/koha_ledger` v0: a small script listing Koha subs and `/// Koha:` comments | Ledger (3.3) | Coverage report generated |
| 0.11 | Syspref triage from the inventory + `elzevir.toml` design | Typed configuration (3.4) | Every preference has a destination, with a v1 list in an ADR |
| 0.12 | `docs/known-deviations.md` in a format the runner reads | Exact by default (1.2 item 9) | Format defined. The runner (1.0) accepts a listed deviation and rejects an unlisted one |

### Phase 1: MARC, bibliographic model, and search

| # | Task | Technique (section) | Done when |
|---|---|---|---|
| 1.0 | Scenario runner v0: containerized Koha 26.05.05 with `libfaketime`, YAML format, oracle recording by hash, trace comparison | Oracle (3.5) | A simple due date scenario passes on both sides and CI uses the recording |
| 1.1 | Full extractor: MARC21 frameworks, `mappings.yaml`, syspref inventory, permissions, vocabularies, MARC-8 (LC `codetables.xml`), ISO 5426 (`%chars`), UNIMARC frameworks | Extractor (3.2) | Character-by-character round trip across all tables |
| 1.2 | `elzevir-marc`: `RecordRef`/`FieldRef` over a streaming buffer (mmap only when justified by benchmark), `memchr`, `simdutf8`, **explicit limits** | Zero-copy and limits (2.2 items 1 and 2) | 1 million records read in constant memory and 1 h of fuzzing without failures |
| 1.3 | ISO 2709 and MARCXML writing with atomic publication | Atomic export (2.2 item 11) | Byte-for-byte round trip on valid records |
| 1.4 | MARC-8 / ISO 5426 → UTF-8 conversion with `Cow` | Zero-copy (2.2 item 1) | Same result as Koha on a corpus of legacy records (differential scenario) |
| 1.5 | BIBFRAME-inspired model with **numeric identities** for vocabularies | Identities (2.2 item 3) | Repositories and migrations tested |
| 1.6 | MARC21 → model mapping, per-batch arena and interning | Arena and interning (2.2 items 3 and 5) | `insta` snapshots for 200 records. Export without edits returns original MARC |
| 1.7 | Import pipeline: `rayon` → bounded queue → writer → `effect_outbox`, with `ELZEVIR_SERIAL=import` | Parallel precomputation, serial confirmation, digest (1.2 items 2, 3, and 8) | Same digest serially and in parallel, > 2,000 records/s, < 5 allocations per record |
| 1.8 | Tantivy: generated schema and extraction, shared `IndexReader`, indexer that reads the outbox, `ELZEVIR_SERIAL=index` | Generators, single owner, digest (2.3, 1.2) | Same document set serially and in parallel, with 50 reference queries compared against Koha |
| 1.9 | Minimal OPAC: search and record view with **fragments cached by version** and availability in one query per page | Shared frames (1.2 item 4, 2.3) | p95 < 50 ms for search and < 30 ms for the record, over 1 million records |
| 1.10 | Default Koha matching rules | Extractor (3.2) | Reimporting the same file produces no duplicates |
| 1.11 | CLI `elzevir import` / `export` as a role of the same binary | One binary, multiple roles (1.2 item 10) | Import the LC corpus and a database exported from Koha |
| 1.12 | First circulation scenarios converted from `CalcDateDue.t` and `CalcFine.t`, running against pure `transition()` (no screen yet) | State machine + oracle (3.5) | Scenarios pass and ledger shows `CalcDateDue` and `CalcFine` as ported |

Task 1.12 intentionally brings part of Phase 3 forward. It validates the scenario → oracle → probe → ledger cycle early and end to end, which is central to the method.

### Phase 2: catalog and search (Wave 1)

> Status: **approved** by Paulo on 2026-11-13, starting with 2.1. Scope from doc 01, §5.2 (Tantivy, outbox, OPAC, cataloging editor, basic authorities), with the Wave 1 interface in [`UI_BIBFRAME_INTERACTION_SPEC.md`](../UI_BIBFRAME_INTERACTION_SPEC.md), §14. Tantivy, outbox, and minimal OPAC arrived in Phase 1 (1.7 through 1.9). Phase 2 is primarily staff cataloging.

| # | Task | Basis | Done when |
|---|---|---|---|
| 2.0 | Round-trip fixture with repeated `952`, `082`/`090`, and accents, exported from oracle staff with a fictional patron | Vision B.4 | Import → export is byte-for-byte identical. Editing one mapped field changes only that field |
| 2.1 | Model gaps for book and serial profiles: notes (500, 505, 590) and audience (521). `instance_contributions` moved to 2.5 and `quarantined_at` to Wave 2 merging (Paulo, 2026-11-14) | UI spec §10 | Migration 6, MARC mapping both ways, and a round-trip test for each field |
| 2.2 | `catalog.update_work` and `catalog.update_instance` commands with `row_version` (`CatalogRefusal::Stale`), `audit_log`, `effect_outbox`, and cataloging permission | UI spec §9 | Edit and export changes only edited MARC fields. Concurrent edits are refused |
| 2.3 | Wave 1a: staff listing (read-only family row, status indicator, search and results on one screen) | UI spec §2, §8, 1.8, 1.9 | 1 million records: server p95 < 50 ms per page |
| 2.4 | Wave 1a: 80/20 focus, connecting lines, trail, `Esc`, and keyboard shortcuts | UI spec §3, §13 | Complete keyboard-only navigation. Transition with no dropped frames in Chrome and Firefox |
| 2.5 | Wave 1b: in-place editing with book and serial profiles (one typed file per profile) | UI spec §4, 2.1, 2.2 | Editing in the interface and exporting changes only edited fields. Pending edits are never discarded silently |
| 2.6 | Wave 1b: "+ New" and continuous cataloging (`catalog.add_instance`, `Ctrl+N`) | UI spec §6.1, §6.2 | A record created in the interface exports valid MARC and enters the index |
| 2.7 | Wave 1c: `<elz-item-grid>` item grid and batch `catalog.save_items` | UI spec §5 | 50 items scanned in succession without dropping a scan, with per-cell refusal |
| 2.8 | Wave 1d: ISBN draft from the local database | UI spec §6.3, 1.10 | Scanning the ISBN of an existing book opens its grid |
| 2.9 | Wave 1e: basic authorities (`agent_identifiers`, `catalog.update_agent`, Authorities column, linking by role, and scope warning on rename) | UI spec §16 | Renaming an agent increases linked Instances' `row_version` and appears in the OPAC and exported MARC |
| 2.10 | Work lists and facets: saved filters ("my recent," "incomplete," "imported today," "quarantined") and refinement by branch, content and carrier (`bf:content`, `bf:carrier`), genre, audience, language, subject, and year. Item type is removed, so it has no facet (Paulo, 2026-11-15) | UI spec §20 item 8 | Each list and facet counts families instead of records and stays at p95 < 50 ms for 1 million records |
| 2.11 | Record export in BIBFRAME RDF/XML and Turtle (Library of Congress vocabulary), by record and selection. This is step 8 of [complete BIBFRAME](../specs/catalog/complete-bibframe.md) | UI spec §20 item 11 | RDF/XML for 200 oracle records validates against the BIBFRAME 2.0 ontology and retains every field in exported MARC |

#### Progress and additions (2026-11-15)

- **Done:** 2.0 through 2.8 (PRs #37 through #53), 2.11 (step 8, PRs #99 through #102), 2.12 (#103), 2.13 (#104), 2.14 (#105), 2.15 (#106), 2.16 (#107), 2.9a (rename agent, #114), 2.9b (link authority by role, #115), 2.9c (subjects in the Authorities column, #116), 2.9d (place of publication and external identifiers, #117), 2.9e (LCGFT genre labels, #118), and 2.10a (facets and filters in the index, counting families).
- **Complete BIBFRAME directive** (Paulo, 2026-11-14, [ADR 0003](../adr/0003-complete-bibframe.md)): steps 1 through 8 of [`complete-bibframe.md`](../specs/catalog/complete-bibframe.md) now come before 2.9. They redo the forms (without category profiles or "expand") and remove item type. Anything in 2.5 and 2.7 that depended on a profile or item type applies in the new form.
- **Koha features approved by Paulo on 2026-11-15.** The tasks where the proposal placed them (2.5 through 2.7) had already shipped. They become their own tasks after the complete forms (step 6) so they are written only once:

| # | Task | Basis | Done when |
|---|---|---|---|
| 2.12 | ISBN in the field: validate the check digit on exit and convert 10 ↔ 13 with the same server rule (`isbn13`) | Koha: ISBN plugin, [barcode scan](../specs/catalog/barcode-scan.md) | An invalid ISBN is refused in the field before saving. Entered ISBN-10 saves and matches as ISBN-13 |
| 2.13 | "New Instance like this one": the Instance block creates another already linked to the same Work, copying fields except identifiers and items | Koha: duplicate record, [creation](../specs/catalog/record-creation.md) | New Instance exports valid MARC and does not repeat the original ISBN or items |
| 2.14 | "History" tab in the focused block: who changed what and when, read from `audit_log` | Koha: modification log | Every edit to Work, Instance, or item shows author and time. Only catalogers see it |
| 2.15 | Hide from OPAC: flag on the Instance (at the boundary, `942 $n`) | Koha: `OpacSuppression` | Hidden Instance stays out of OPAC search and page, remains in staff, and exports `942 $n` |
| 2.16 | Suggested call number: CDD + Cutter from the library's table. Choose the table (PHA in Palotina) in `elzevir.toml` | Koha: 082/090 builders | Field suggests the author's Cutter from the configured table. Cataloger confirms or changes it |
| 2.17 | Batch actions: select families in the listing and send them to a work list, export MARC, or change items in one command | Koha: cart, lists, and batch modification, 2.10 | Changing 500 items is one transaction with per-item refusal and an `audit_log` entry |

- **Closed lists on the item** (branch, location, collection, and reason for not lending): approved, with no "item type" (Paulo, 2026-11-15). In steps 4 and 7 of complete BIBFRAME as select boxes.
- **Descriptive standard:** RDA is the default. Each library can switch to AACR2 in `elzevir.toml` ([doc 04](04-decisions.md), decision 8).
- **Facets:** remain in 2.10 after 80/20 focus (2.4), as recommended.
- **Spine label:** approved for after Phase 2.

Order from here: complete BIBFRAME steps 1 through 8 (2.11 is step 8), with 2.12 through 2.16 right after step 6, then 2.9, 2.10, and 2.17.

After Phase 2: spine labels, Z39.50/SRU (Phase 4), the AI station, circulation across the boundary (Phase 3), and Wave 2 (merge and quarantine through the interface).

Phase 2 closed on 2026-11-19 (PR #161). The performance criteria for 2.3 and 2.10 pass with 1 million records ([facets](../specs/catalog/facets.md), §3).

### Phase 3: patrons and circulation

> Status: **in progress**, authorized by Paulo on 2026-11-19, starting with 3.1. Scope from doc 01, §5.2 (patrons, circulation rules, calendar, checkout, check-in, renewal, holds, fines, notices), with the Catalog ↔ Patrons boundary in the [interface](../UI_BIBFRAME_INTERACTION_SPEC.md), §18. Milestone: a small library can operate.

| # | Task | Basis | Done when |
|---|---|---|---|
| 3.1 | Patrons: patron categories (generic registry with name and enrollment period), patron record (card, name, full CPF stored and masked in display, date of birth, contacts, branch, category, expiry, history consent), patron search and a record at `/equipe/leitores/{id}`, with dedicated permission and each opening in `audit_log` | Koha: `categories`, `borrowers`, `Koha::Patron`, interface §18.4 | Patron created in the interface appears in search. Catalog HTML has no patron data. Every opening of a patron record goes into `audit_log` |
| 3.2 | Circulation rules by branch × patron category × policy, with the generated `$RULE_KINDS` types, **one** function that resolves and explains the source of each value, and a grid screen | Koha: `Koha::CirculationRules::get_effective_rule`, `smart-rules.pl` | Resolution matches Koha for every combination of oracle rules |
| 3.3 | Calendar: per-branch holidays (single, recurring by weekday and date, exceptions) and screen. `calendar.rs` reads from the database | Koha: `Koha::Calendar`, `special_holidays`, `repeatable_holidays` | `CalcDateDue` scenarios run with the calendar saved by the screen |
| 3.4 | Checkout: loans table and `circ.checkout` command with Koha's refusals (rule limit, expired or blocked patron, unavailable item, debt over the limit, another patron's hold) | Koha: `CanBookBeIssued`, `AddIssue`, `TooMany.t` | Checkout and limit scenarios pass against the recorded oracle |
| 3.5 | Check-in and renewal: `circ.checkin` (fine and suspension on return, return to home branch) and `circ.renew` (renewal limits, "not before," refusal due to hold) | Koha: `AddReturn`, `CanBookBeRenewed`, `AddRenewal`, `Returns.t` | Check-in and renewal scenarios pass against the oracle |
| 3.6 | On-screen boundary: "⇄ Check out" on the pill, small form, patron side with orange connecting lines, renew and return, yellow pill, and barcode check-in | Interface §18 | Flows 1 and 2 work by keyboard alone, due date matches Koha, and catalog HTML has no patron data |
| 3.7 | Fines and accounts: patron debits and credits, daily overdue fine via the scheduler (with cap), items lost after long overdue, payments and waivers | Koha: `accountlines`, `fines.pl`, `longoverdue.pl`, `Koha::Account::pay`, `CalcFine.t` | Daily fines match the oracle. Partial payment settles in the same order as Koha |
| 3.8 | Holds: request by record or item, queue, fulfillment on check-in (waiting for pickup), wait expiry, cancellation. OPAC shows availability | Koha: `C4::Reserves`, `HoldsQueue`, `Holds.t` | Queue order and item selection match the oracle |
| 3.9 | Email notices: overdue, hold available, and receipt, with editable templates and delivery queue through the scheduler. WhatsApp, Telegram, and SMS later, with the study of Koha notices | Koha: `overdue_notices.pl`, `letter`, `message_queue` | Overdue notice generated on the same days as Koha and sent through SMTP configured in `elzevir.toml` |
| 3.10 | Patron OPAC: sign in with card and password, view loans and debts, renew, request and cancel holds, opt in to history | Koha: `opac-user.pl`, `opac-reserve.pl` | Patron renews and places holds through OPAC with the same refusals as at the desk |

Order: 3.1 through 3.5 in sequence (each uses the previous one), 3.6 right after 3.5, then 3.7 through 3.10.

### Phase 4: interoperability

Plan recorded on 2026-11-21 after Phase 3. Full catalog mode (interface §24.5) and "Show ID number" with an `audit_log` entry (§18.4) remain pending from Phase 3.

| # | Task | Reference | Done when |
|---|---|---|---|
| 4.1 | Draft sources: `DraftSource` port in the application and SRU (MARCXML) client in a boundary crate, with per-institution servers in `elzevir.toml`, timeout, and parallel queries | Interface §17.1, SRU 1.2/2.0 (LC), Koha: `C4::Breeding`, `z3950servers` | ISBN, title, and author search returns drafts from each configured server with their source. An offline server shows "no response" |
| 4.2 | Capture station in the Instance block: results by source, record preview, and approval through `marc_to_bibframe` and matching from 1.10. Source record with `origin = sru:<servidor>` | Interface §17.1 and §10, Koha: `cataloguing/z3950_search.pl` | Approving a draft creates the Instance under the correct Work (or opens the duplicate). Nothing saves without approval |
| 4.3 | Z39.50 client (Init, Search, Present, with its own BER, limits, and fuzzing) behind the same port, with MARC-8 and UTF-8 character sets | Z39.50-2003 (ANSI/NISO), Koha: `C4::Breeding::Z3950Search` | The same drafts as in 4.1 come from Z39.50 servers and are recorded as fixtures. The decoder has a fuzz target |
| 4.4 | Authority sources in the Authority block (VIAF, LCNAF, BN), with `agent_identifiers` | Interface §17.1 | Authorized name and identifier arrive in the block without automatic saving |
| 4.5 | SIP2 server (login, item and patron status, checkout, check-in, renewal) over the same desk rules | Koha: `C4::SIP`, 3M SIP2 | SIP2 scenarios produce the oracle's responses with SIP enabled |
| 4.6 | SRU and Z39.50 servers and OAI-PMH harvesting of the public catalog | Koha: `Koha::OAI::Server`, Zebra | An external client finds and harvests the records visible in OPAC. Hidden records remain excluded |
| 4.7 | REST API for public catalog and patron account, with tokens | Koha: `api/v1` | OpenAPI contract published and tested |
| 4.8 | UNIMARC import and export | Decision 4 from doc 04 | Lossless round trip for test records |
| 4.9 | Citation and interchange formats (RIS, BibTeX, MODS, Dublin Core) | Interface §11 | Instance exports in all four formats |

Order: 4.1 through 4.3 in sequence, 4.4 after 4.2, then 4.5 through 4.9 in the order Paulo chooses.

### Phase 5: Koha migration and library operations

> Status: **approved** by Paulo on 2026-11-26, starting with migration (5.1 and 5.2). Phases 0 through 4 are complete, with the Phase 3 items still pending (PRs #258 and #259).

With catalog, circulation, and interoperability ready, switching a library from Koha to Elzevir still requires **bringing over live data** (patrons, loans, holds, and debits) and providing the everyday tools Koha has that Elzevir lacks. Serials and acquisitions stay out of this phase while Paulo decides whether to include them in Phase 6 (section below the table).

| # | Task | Reference | Done when |
|---|---|---|---|
| 5.1 | Koha → Elzevir migrator, part 1: branches, categories, patrons (with OPAC password, history consent, and restrictions) from a Koha 26.05 dump | Koha: `borrowers`, `categories`, `branches`, `borrower_debarments`, doc 03 §3.4 (Koha 26.05 only. Older versions first use the Koha updater) | Oracle dump migrates losslessly for fields Elzevir stores, with a report of exclusions. Tests use fictional patrons |
| 5.2 | Migrator, part 2: open loans, holds (queued and set aside), debits and credits, and reading history only for patrons who consented | Koha: `issues`, `reserves`, `accountlines`, `old_issues`, `privacy` | After migration, due date, fine, and queue scenarios give the same results in Elzevir and the oracle for the same patrons and items |
| 5.3 | Koha preferences to `elzevir.toml` (`elzevir import-koha-prefs`), with `[koha_legado]` for review and the page "each syspref beside its field" | doc 03 §3.4, `tools/sysprefs-triage.json` | Oracle preferences produce a valid `elzevir.toml`, with the remainder listed for review |
| 5.4 | LGPD tools: anonymize a patron (including `audit_log`), export patron data, and specify retention for history and inactive patrons | Koha: `batch_anonymise.pl`, `cleanup_database.pl`, `GDPR_Policy`, interface §18.4 | Anonymization removes the patron from all tables and logs while preserving statistics. Export includes everything Elzevir stores about the patron |
| 5.5 | Inventory by barcode scanning: list by branch, location, and call-number range, mark "seen at," and identify missing and misplaced items | Koha: `tools/inventory.pl` | A shelf scan reports unseen, misplaced, and on-loan items, and records the seen marker on the item |
| 5.6 | Spine labels and patron cards in Typst (as planned in doc 03 §3.4), from the catalog selection and patron list | Koha: `labels/`, `patroncards/` | Selection prints labels with the PHA call number and patron cards with barcodes, in editable templates |
| 5.7 | Fixed reports and statistics: circulation by period, branch, and category, collection by class and material, active patrons, and CSV export | Koha: `reports/` (predefined reports, without free-form SQL) | Each report matches a direct count in the test database and exports CSV |

Order: 5.1 and 5.2 first because they unblock the Koha cutover at Paulo's library, then 5.4 (LGPD, before real data enters), 5.5, 5.6, 5.7, and 5.3.

Serials and acquisitions entered the roadmap for Phases 10 and 11 (below).

### Phase 6: rehearsal for the actual cutover

> Status: **approved** by Paulo on 2026-11-27, with the parity inventory (Blocks A, B, and C), the target of 70% to 80% of Koha's useful functional base, and the seven method rules in `CLAUDE.md`.

Switch Koha to Elzevir on a copy of Biblioteca Pública Municipal Castro Alves and prove that no data is lost and the desk works. Production Koha stays untouched, and Elzevir never writes back to Koha. **LGPD:** the production dump stays only on Paulo's machine and the isolated oracle VM, outside the cloud and repository. Contributors receive only aggregate reports without personal data, and the copy is deleted at the end of the rehearsal.

| # | Task | Reference | Done when |
|---|---|---|---|
| 6.1 | Cutover runbook: from the `koha-dump` dump to the running server (catalog, patrons, circulation, preferences, and index), in one timed, documented command | [koha-cutover.md](../specs/migration/koha-cutover.md) | The runbook runs from dump to running server with no manual step outside it |
| 6.2 | Migration verifier (`elzevir verify-koha`): compare the dump with the Elzevir database and list each difference by Koha number | [koha-verification.md](../specs/migration/koha-verification.md), Koha tables migrated in 5.1 through 5.3 | Zero unexplained differences, with no personal data in the report |
| 6.3 | Parity on migrated data: due date, fine, renewal, and queue for a real sample against staging Koha with the same copy. Three parts: 6.3a, circulation rules in the cutover and verifier, 6.3b, calendar, 6.3c, recorder on the copy (`tools/koha-parity/record.pl` and `elzevir parity-koha`: due date and fine in part 1, renewal and hold in part 2) | Recorders in `tools/`, [koha-cutover.md](../specs/migration/koha-cutover.md), items 7a and 7b, [koha-parity.md](../specs/migration/koha-parity.md) | Every divergence is a fixed bug or approved deviation |
| 6.4 | A scripted day at the desk in both systems (checkout, check-in, renewal, hold, payment, SIP2, OPAC, Z39.50, SRU). Two parts: 6.4a, circulation desk (`tools/koha-parity/desk_day.pl` and `elzevir desk-day`), 6.4b, protocols and OPAC | Existing scenarios, [desk-day.md](../specs/migration/desk-day.md) | Same results or a listed difference with its cause |
| 6.5 | Performance with the real collection: import, migration, search, index, backup, and restore | doc 02, [performance.md](../specs/migration/performance.md) | Numbers measured and recorded, with a target for slow operations |
| 6.6 | List the gaps that would block cutover and cross-reference the inventory | Parity inventory, [gaps.md](../specs/migration/gaps.md) | Review the order of Phases 7 through 12 before Phase 7 |

### Phase 7: everyday circulation

> Status: **approved** by Paulo on 2026-11-27. Basis: [cutover gaps](../specs/migration/gaps.md) (G1 through G4 and G9) and parity inventory items A1 through A8 and A11, in the order approved on 2026-11-27.

Blockers to the Castro Alves cutover come first, and the actual cutover can take place after 7.4. Each task is a vertical slice with the seven method rules. Evidence comes from a purpose-built scenario recorded on the oracle, with the database restored afterward.

| # | Task | Koha reference | Done when |
|---|---|---|---|
| 7.0 | Production usage count on Paulo's machine, with aggregate figures only: patron attributes, lost items, holds, notices, staff. Also measure desk performance with real volume (G11) | `tools/koha-parity/perf.py`, a versioned count query in `tools/koha-parity/` | Report confirms or changes the order of tasks 7.1 through 7.9 without personal data |
| 7.1 | Extra patron fields: library-defined types (text, date, or list, repeatable, required, visible in OPAC), values in patron record and search, and migration. Cutover also imports active currency for SIP2 `BH` (G9) | `borrower_attribute_types`, `borrower_attributes`, `Koha::Patron::Attribute(::Type)`, `currency`, spec [patron-attributes.md](../specs/circulation/patron-attributes.md) | `verify-koha` checks types and values by Koha number. Search finds the patron by an attribute marked searchable |
| 7.2 | Lost, damaged, and withdrawn at the desk. Marking lost charges replacement cost and processing fee. Finding the item reverses the charge according to the lost-item return rule. Damaged and withdrawn change what checkout accepts | `C4::Circulation::LostItem`, `WhenLostChargeReplacementFee`, rules `lostreturn` and `processingreturn` (`Koha::CirculationRules`), `BlockReturnOfLostItems`, spec [lost-items.md](../specs/circulation/lost-items.md) | "Lose, pay, find" and "lose, find without paying" scenarios match Koha balances |
| 7.3 | Holds to pull: printable list by branch of shelf items that fulfill a hold. The list reads holds and items without adding a table | `circ/pendingreserves.pl` | Same list as Koha for the same state |
| 7.4 | Notice before and on the due date, with each patron's preference and migration of those preferences | `misc/cronjobs/advance_notices.pl`, `borrower_message_preferences`, notices `PREDUE` and `DUE` | Same set of notices Koha generates for the same day |
| 7.5 | Automatic renewal by circulation rule in a scheduler run, with a result notice | `misc/cronjobs/automatic_renewals.pl`, rules `auto_renew`, `no_auto_renewal_after`, and `no_auto_renewal_after_hard_limit` | Renewed, refused due to hold, refused due to debt, and refused due to time limit scenarios match Koha |
| 7.6 | Payment reversal, settlement by replacing material or by compensation (a typed credit, which does not count as received money), and a Typst printed receipt | `Koha::Account::Line::void`, `members/printfeercpt.pl` | Balances match Koha after reversal. Receipt reflects the account |
| 7.7 | Cancel hold with a reason from a generic reason registry, retained in history | `Koha::Hold::cancel` (`cancellation_reason`) | Reason appears in history and in migration of canceled holds |
| 7.8 | On-site checkout (due the same day) and in-house use, recorded as an event without a patron | `OnSiteCheckouts`, `issues.onsite_checkout`, `RecordLocalUseOnReturn`, `statistics` `localuse` | Same-day due scenario matches Koha, and in-house use appears in the circulation report |
| 7.9 | Interbranch transfers: send, receive, cancel, return at another branch with automatic return, and interbranch limits | `branchtransfers`, `AutomaticItemReturn`, `UseBranchTransferLimits`, `C4::Circulation::AddReturn` | Return scenarios at another branch match Koha with and without a hold |

Task 7.0 depends on Paulo running the count on his machine. Task 7.1 starts while awaiting the report because the copy already shows 4 attribute types.

### Phase 8: patrons and staff

> Status: **complete** on 2026-12-05 with task 8.6c (PR #488). Approved by Paulo on 2026-12-04 (PR #434), after Phase 7 closed with task 7.9 (PR #433). Task 8.1 is specified in [staff profiles](../specs/operations/staff-profiles.md). Basis: [cutover gaps](../specs/migration/gaps.md), §3 (G5; inventory items A9, A15, A10, A12, A13 and A14, in that order).

None of these tasks blocks the switch: the library can move after Phase 7 and work with the fixed permissions until 8.1. On the oracle copy, 1 account has staff flags, `user_permissions` is empty, `borrower_relationships` is empty, e-mail is the only message transport in use, and `PatronSelfRegistration` and `OpacResetPassword` are off; `borrowerRelationship` lists `father|mother`. So the counts on Paulo's machine (8.0) decide how much each migration must carry. Each task follows the seven method rules, with evidence from a scenario on the oracle and the database restored afterward.

| # | Task | Koha reference | Done when |
|---|---|---|---|
| 8.0 | Production count on Paulo's machine, aggregate figures only: staff accounts by Koha flag and sub-permission, guarantor relationships by type, message preferences by message and transport, patrons whose enrolment expires in the next year | A versioned count query in `tools/koha-parity/` | Report confirms or changes the order of tasks 8.1 to 8.6 without personal data |
| 8.1 | Staff profiles (G5, A9): named profiles the library edits, each a set of permissions finer than today's four (for example, circulation without fines, or cataloguing without deleting), given to staff accounts. Every staff route and writer command checks the profile. The switch maps Koha's `flags` and `user_permissions` to profiles | `borrowers.flags`, `user_permissions`, `permissions`, `userflags`, `C4::Auth::haspermission` | A staff member without a permission is refused on every route and command that needs it (a test per permission). After the switch, each migrated staff account can do what Koha allowed it to, by flag and sub-permission |
| 8.2 | Message preferences (A15): each patron chooses, per message (hold filled, checkout and check-in receipts, overdue and the notices of 7.4) and per transport, in the patron record and the OPAC; the category gives the defaults. E-mail is sent; SMS goes through a configurable sender port, off by default | `borrower_message_preferences`, `message_attributes`, `C4::Members::Messaging`, `SMSSendDriver`, `opac-messaging.pl` | The switch brings every patron's preferences, and the notices queued for the same day match Koha's set |
| 8.3 | Guarantor of a minor (A10): a patron may have guarantors from the library's list of relationships; a category may require one. The guarantees' debt counts at the guarantor's checkout when the library says so, and the guarantor sees the guarantees' loans in the OPAC when the guarantee allows | `borrower_relationships`, `borrowerRelationship`, `NoIssuesChargeGuarantees`, `NoIssuesChargeGuarantorsWithGuarantees`, `categories.can_be_guarantee`, `ChildNeedsGuarantor` | A checkout refused for the guarantees' debt matches Koha, and the switch brings the relationships |
| 8.4 | Patron import by spreadsheet (A12): a CSV with Koha's columns and the additional fields of 7.1, matched by card number or user name, adding or overwriting, with a report by line; personal data stays in the store and the audit log | `tools/import_borrowers.pl`, `Koha::Patrons::Import` | The same file gives the same patrons, counts and refusals as Koha's import |
| 8.5 | Self-registration and password recovery in the OPAC (A13): off by default; a self-registered patron waits for staff approval or verifies the e-mail, in the library's default category; a forgotten password is reset by an e-mailed link that expires | `opac-memberentry.pl`, `PatronSelfRegistration`, `PatronSelfRegistrationVerifyByEmail`, `opac-password-recovery.pl`, `OpacResetPassword` | Registration, verification and reset scenarios work end to end in the OPAC; with both off, nothing new is reachable |
| 8.6 | Renew enrolment, replace the card and merge patrons (A14), and the patron editing their own details and additional fields in the OPAC with staff approval | `Koha::Patron::renew_account` (`BorrowerRenewalPeriodBase`), `Koha::Patron::merge_with`, `OPACPatronDetails`, `borrower_modifications` | The new expiry date matches Koha for each renewal base; a merge moves loans, holds, accounts and history as Koha does; a change made in the OPAC waits for approval |

Out of this phase: housebound patrons, patron cards in bulk (done in 5.6b), patron clubs, discharges, and two-factor authentication for staff.

### Phase 9: catalog and OPAC

> Status: **complete** on 2026-12-15 with task 9.14, part f (PR #964), except the patron photo on cards, which Paulo left on 2026-12-15 for a later item with its own decision (consent under the LGPD). Approved by Paulo on 2026-12-05 (PR #490), after Phase 8 closed with task 8.6c (PR #488). Basis: [cutover gaps](../specs/migration/gaps.md), §2 and §3 (G6, G7, G8 and G10; inventory items A25, A17, A18, A19, A20, A27 and A16, in the order approved on 2026-11-27).

None of these tasks blocks the switch, but this is the phase the public sees: the OPAC home page, covers, subjects that a search finds, lists. On the oracle copy the catalog is the library's real one (18,919 records, 30,034 Items), while patrons were removed. The copy has 16 rows in `additional_contents`, `OPACUserCSS` in use with a carousel of new titles (drawn by Koha Nexus, Paulo's own installer, not by Koha), `OpenLibraryCovers` on and 2 local covers (`cover_images`), and 3, 115 and 21 records with `773`, `690` and `653`. It has no lists, but lists belong to patrons, and the copy lost them with the patrons, so the count must come from production (9.0). The switch reports standalone authorities (`auth_header`) as outside its migration ([koha-cutover.md](../specs/migration/koha-cutover.md), item 8), so task 9.4 also decides how they move.

Each task follows the seven method rules, with evidence from a scenario on the oracle and the database restored afterward. Every task that touches a screen is checked in the real binary with realistic data, on desktop and phone, in light and dark, with screenshots in the PR. The catalog UX review (PRs #465 to #487) already delivered unlinking an authority from Works, series as `bf:Series`, duplicate candidates when a record is created, and one authority component in the record form. Its remaining parts (subject subdivisions as typed pieces, searching an external authority source from that component, the structured form, and "References" in the record toolbar) stay with the review and are not repeated here.

| # | Task | Koha reference | Done when |
|---|---|---|---|
| 9.0 | Production count on Paulo's machine, aggregate figures only: `additional_contents` by category, location, language and branch (and how many carry scripts, frames or images); `cover_images`; lists by kind (public or private), entries and shares; authorities by type, how many are linked from records by `$9`, and how many headings repeat; records with `773` and `774` | [`tools/koha-parity/catalog-opac-count.sql`](../../tools/koha-parity/catalog-opac-count.sql), run with `koha-mysql` | Report confirms or changes the order of tasks 9.1 to 9.9 without personal data |
| 9.1 | News, pages and appearance without code (G6, A25), in [news and pages](../specs/interface/news-and-pages.md). Part a: news (title, Markdown text, publication and expiry days, branch, order) and pages, with their own permission and the staff editor. Part b: news on the OPAC and staff homes, and pages at their own addresses. Part c: images kept by the server, since the page security policy loads no outside image. Part d: the switch brings `additional_contents`, turning its HTML into Markdown and listing what it drops. Part e: appearance, with the library's logo and colors chosen among checked design tokens, and the home page blocks that Koha's HTML customizations fill (the strip of new titles moved to 9.12 on 2026-12-06). `OPACUserCSS` is not carried over: the switch lists it for review | `Koha::AdditionalContents`, `tools/additional-contents.pl`, `opac/opac-main.pl`, `opac/opac-page.pl`, `t/db_dependent/Koha/AdditionalContents.t`, [noticeboard](../specs/interface/noticeboard.md) | The 16 rows of the copy arrive as news, pages and home page blocks, or are listed with the reason; expired and future news are hidden as in Koha for the same day |
| 9.2 | Covers (G7, A17) as the Instance's `bf:coverArt`. Part a: local covers, uploaded in the staff record with size and dimension limits and kept in the store, with the switch bringing `cover_images`. Part b: covers by ISBN from outside sources in a scheduler run, on by default as on the copy and switchable in `elzevir.toml`: Open Library's are fetched and stored by the server; for Google Books and Amazon (Paulo, 2026-12-06) the server keeps only the address and the reader's browser loads the image, without a referrer. The OPAC results, record page and staff card show the cover, or the current placeholder | `Koha::CoverImages`, `tools/upload-cover-image.pl`, `LocalCoverImages`, `OPACLocalCoverImages`, `OpenLibraryCovers` (`opac-detail.tt`, `openlibrary.js`), `GoogleJackets` (`google-jackets.js`), `OPACAmazonCoverImages`, `t/db_dependent/Koha/CoverImages.t` | The 2 local covers arrive with the switch; records of the copy with an ISBN that an outside source knows show the same cover as Koha; an oversized or invalid image is refused with its reason |
| 9.3 | Local subjects (`690`) and uncontrolled index terms (`653`) become subjects of the Work (G8), with the source that tells them apart (local, uncontrolled), in the subject index, facets and OPAC display, and written back to the same tags on export | Zebra `biblio-koha-indexdefs.xml` (`653`, `690` in Subject), `MARC21slim2OPACDetail.xsl` | A subject search finds the 115 and 21 records of the copy as Koha's subject search does; each of them exports back to its original `690` or `653` byte for byte |
| 9.4 | Authorities (A18), beyond the review. Part a: merge two agents or two subjects of the same class, with links moved to the one kept, the other heading kept as a variant, and every linked Instance's version incremented in one transaction. Part b: likely duplicates (same normalized heading, or same external identifier) in a staff worklist, from which a merge starts. Part c: link typed headings to authorities in a batch with a report, show each authority's usage count, delete unused authorities, and decide with Paulo whether the switch brings standalone `auth_header` rows | `C4::AuthoritiesMarc::merge`, `authorities/merge.pl`, `Koha::Authority::MergeRequest`, `AuthorityMergeLimit`, `C4::AuthoritiesMarc::FindDuplicateAuthority`, `C4::Linker::Default`, `misc/link_bibs_to_authorities.pl`, `Koha::Authority::get_usage_count`, `t/db_dependent/Authority/Merge.t`, `t/db_dependent/Koha/Authorities.t` | A merge leaves no record pointing at the removed authority, and the OPAC and search show the kept heading after reindexing; a merge on the oracle gives the same linked records as Koha's; the duplicate list finds every repeated heading the 9.0 count reports |
| 9.5 | Parts and host (A19), in [parts and host](../specs/catalog/parts-and-host.md): an Instance is `bf:partOf` a host Instance with its place in the host (`773 $g`), and the host lists its parts. Import links `773 $w` and `774` to records already in the catalog or keeps the description of an unknown host; the OPAC record shows "In:" for a part and the list of parts for a host. Part a: the spec. Part b: the model, MARC21 import and export of `773` and `774`, and RDF. Part c: the staff screens and the `Hosts` change of the Instance edit. Part d: the OPAC, search and the API. Part e: the proof against Koha | `Koha::Biblio::get_marc_host`, `get_marc_components`, `get_components_query`, `generate_marc_host_field`, `UseControlNumber`, `ShowComponentRecords`, `MaxComponentRecords`, `t/db_dependent/Koha/Biblio.t` | The 3 records of the copy with `773` link to their hosts and export back byte for byte; a host shows the same parts as Koha's component list |
| 9.6 | Item batches (A20) ([item batches](../specs/catalog/item-batches.md)), beyond the selection change of 2.17b. Part a: change items from a pasted or uploaded list of barcodes, with more fields (status, notes, prices, call number), and a report per barcode. Part b: delete items in a batch with Koha's refusals (on loan, waiting hold, last item of a record with holds), optionally deleting records left without items. Part c: add several copies at once with incremented barcodes | `tools/batchMod.pl`, `Koha::Items::batch_update`, `Koha::Item::safe_to_delete`, `cataloguing/additem.pl` ("Add multiple copies", `C4::Barcodes`), `t/db_dependent/Koha/Items/BatchUpdate.t` | The same barcode file changes and refuses the same items as Koha's batch modification on the oracle; a deletion refused in Koha is refused here with the same reason |
| 9.7 | Printed catalog card (A27), the Brazilian cataloging-in-publication record printed on the back of the title page: call number and author mark, main entry, title and statement of responsibility, edition, imprint, description, series, notes, ISBN, numbered tracings, classification, and the cataloguer's name and registration number from `elzevir.toml`. A Typst PDF from the staff record, through the toolbar's "Catalog card" entry | No Koha equivalent; closest is the ISBD view (`C4::Biblio::GetISBDView`, `ISBD`). Layout and required content are checked against the ABNT and Federal Librarianship Council texts in the spec | The card of a set of copy records matches cards prepared by a librarian for the same records, for books with one author, several authors, a corporate body and a series |
| 9.8 | Lists in the OPAC (A16), beyond the staff lists of 2.17c. Part a: public lists that staff publish, at their own OPAC address, with export in the existing formats. Part b: each patron's private lists in the OPAC account, added from results and the record page, shared by link when the library allows, with the switch bringing `virtualshelves`, and the lists included in LGPD anonymization and data export | `Koha::Virtualshelf` (`can_be_viewed`, `can_be_managed`, `share`, `transfer_ownership`), `opac/opac-shelves.pl`, `opac/opac-addbybiblionumber.pl`, `opac/opac-shareshelf.pl`, `OpacAllowPublicListCreation`, `OpacAllowSharingPrivateLists`, `t/db_dependent/Virtualshelves.t` | Viewing, managing and sharing rules match Koha's for owner, other patron and visitor; the switch brings every list the 9.0 count reports, and anonymizing a patron removes their private lists |
| 9.9 | MARC import speed (G10): first a `criterion` benchmark of the whole import with the index on the copy, then a profile, then the change. Revisit the precomputation that doc 05, §3, deferred if the writer is the limit | [performance.md](../specs/migration/performance.md), §3; `crates/elzevir-store/benches/import.rs` | Import of the 18,919-record copy reaches 2,000 records/s with the index on the reference machine, recorded in performance.md, with no change in round-trip and matching tests |
| 9.10 | Advanced catalog search ([study](advanced-search-study.md), approved by Paulo on 2026-12-06 with PR #494). Part a: rows of field, match mode and text joined by and, or and not, read top to bottom, over the existing field query tree; the header bar as the catalog's only search box and the panel's first row; the panel below it and from the filter icon; one panel state from which chips, the expression preview and the family counts are drawn; URL state; OR inside a filter group and AND between groups, in the panel and in the strip; material type, language, branch and a year range; sort by relevance, title, author and date. Part b: series, person, organization and event; coded audience; literary form, biography and supplementary content; language of the original; location and collection; "available now" kept in the index by a reindex effect on each circulation change; the OPAC panel. Part c: item status and acquisition date; call number and acquisition sort; browse headings; saved searches; spelling suggestion on zero results; old Koha OPAC search links redirected; the same request in `/api/v1` | `catalogue/search.pl`, `advsearch.tt`, `search_indexes.inc`, `subtype_limits.inc`, `resort_form.inc`, `Koha::SearchEngine::Elasticsearch::QueryBuilder::build_query_compat`, `_join_queries`, `_fix_limit_special_cases`, `C4::Search::buildQuery` | Each part: advanced queries recorded from the oracle's search (30 for part a, then each new index and filter) find the same records as Koha or a recorded deviation; p95 under 50 ms per page on 1 million records with OR groups and ranges; a chip's remove button and every panel change keep panel, chips, preview and count equal in a browser test; the OPAC refuses staff-only fields |
| 9.11 | The digital repository joined to the catalog ([deposit](../specs/repository/deposit.md), stage 5; audit approved by Paulo on 2026-12-06). The repository stops being a separate system: it is a scope and a filter of the catalog search, and a deposit's files belong to its Instance's record. Part a: download slots apart from page slots, and the staff bar registry cleaned (tone, duplicate module). Part b: the index treats the repository as a filter of the catalog query, with the deposit state for staff, the file format, and a digital collection facet. Part c: Catalog and Repository scopes in the OPAC bar; `/repository` redirects to the OPAC search. Part d: a digital files block in the OPAC record, a badge in the results, and the stable deposit page showing the record. Part e: PDF and images viewed in the browser in a sandbox, and `Range` requests. Part f: the staff Repository scope, the "Digital files" card joined to the Instance in the cataloging canvas (Paulo, 2026-12-06), and a "New" entry for it. Part g: the staff deposit screen as cards, with a version history table. Part h: the deposit projected at the boundary as a `bf:Item` in RDF, `856` in MARC, and identifiers in OAI-PMH, with digital collections as `bf:Collection`. Part i: the Repository group of the advanced search panel. Part j: the switch brings Koha's public uploaded files linked by `856 $u` | `Koha::UploadedFiles`, `Koha::UploadedFile::httpheaders`, `opac/opac-retrieve-file.pl`, `tools/upload.pl`, `cataloguing/value_builder/upload.pl`, `t/db_dependent/Upload.t` | The Repository scope in the OPAC and staff bars finds the same published deposits as `/repository` did, with a browser test that no second search box is drawn; a hidden Instance, draft, restricted file or older version never reaches a visitor through search, facets, record page, RDF, MARC or OAI-PMH; a deposit's RDF and MARC export round-trip without duplicating its `856`; two long downloads never make a search answer 503; each public uploaded file of the oracle copy linked from a record arrives as a deposit file with the same bytes (SHA-256) or is listed with its reason |
| 9.12 | Cover carousel on the OPAC home (moved from 9.1, part e, by Paulo on 2026-12-06), replacing the strip of new titles. Koha has none: the copy's carousel is drawn by Koha Nexus, Paulo's own installer, which is a reference for behavior only, with no code copied. Part a: the carousel shows only titles with a cover from a source (9.2): one the server keeps, or a Google Books or Amazon address the reader's browser loads, with the server's sketch under it (Paulo, 2026-12-12), in models the library picks in the appearance page, with the source set there: the newest titles visible on the OPAC with a copy that is not lost or withdrawn, or a public list (9.8) in its own order. Part b (the carousel placed in a page or a site area) moved to task 9.13, part g, on 2026-12-06, as the page builder's Showcase block | None in Koha; [cover carousel](../specs/opac/cover-carousel.md), [appearance](../specs/interface/appearance.md); Koha Nexus's carousel settings as a reference for behavior | A title without a cover from a source, hidden from the OPAC or with no usable copy never shows; the newest source follows creation order and the list source the list's order; each model works by keyboard and with reduced motion in a browser test; no image comes from a host other than the server and the cover sources turned on |
| 9.13 | Page builder ([page builder](../specs/interface/page-builder.md), [ADR 0011](../adr/0011-page-block-documents.md); study and its seven decisions approved by Paulo on 2026-12-06). Pages and site area entries may be written as an ordered list of typed blocks, stored as one validated JSON document per content beside the 9.1 Markdown, which stays as it is. Part a: friendly page addresses with redirects from page numbers and former names, draft and published pages with an optional window, the home list and footer links as the places a page is linked, and the staff list in tabs (News, Pages, Site areas) with addresses, statuses and "Show expired". Part b: the block document with the Text and Hero blocks, "Convert to blocks" and the editor without scripts. Part c: the editor with scripts (moves by buttons, `Alt+↑`/`Alt+↓` and drag, undo) and the live preview on phone and desktop widths, light and dark. Part d: the Links and Cards blocks, with typed destinations and branch contact cards. Part e: the Columns block and notices in Markdown. Part f: blocks in the OPAC and staff home areas and, with Text and Links, the OPAC footer. Part g: the Showcase block, which absorbs 9.12, part b, with new titles, public lists, digital collections and saved searches as sources. Part h: published OPAC pages in an index of their own, shown in a "Library pages" box above the OPAC results. Part i: the history of a page. The switch gives each Koha page an address and redirects Koha's `opac-page.pl?page_id=` and `opac-main.pl?news_id=` | `tools/additional-contents.pl` and `additional-contents.tt` (list, page URL column, "Show expired", preview), `opac/opac-page.pl`, `tools/page.pl`, `opac/opac-main.pl`; Koha has no block builder | Every 9.1 content shows as before; a page is built from every block type by mouse, touch and keyboard alone in a browser test; no page drawn from blocks carries a `style` attribute or a `script` element from the content; a hand-made request with an unknown field, an unsafe address or a block over its limits is refused; old page numbers, former names and Koha page addresses answer 301 to the current address, and a draft, expired or other branch's page gives 404; an OPAC search finds a published page by a word of its text without changing the catalog's count |
| 9.14 | Labels and patron cards ([study](labels-and-cards-study.md), approved by Paulo on 2026-12-11 with its six recommendations, PR #728), replacing the fixed Typst designs of 5.6 with records staff edit: sheets, printer adjustments, label designs, card designs, library images and batches, printed as PDF by Typst from a pure page plan, with a live preview. Part a: sheets and printer adjustments, with a new permission and factory rows. Part b: label designs with a closed list of elements, five arrangements, Liberation fonts, and Code 39 (plain, modulo 43, modulo 10), Code 128 and EAN-13. Part c: label batches and printing, with the starting position on a picture of the sheet, CSV, and the quick spine label. Part d: library images and card designs, front and back. Part e: card batches and printing, with order, duplex and an audit entry. Part f (Paulo started it on 2026-12-14): barcode range, the two 2 of 5 types, QR on cards, dragging card elements and LCC split; the patron photo waits for its own decision. The switch brings every `creator_*` table and `printers_profile`, all batches included, listing each row it cannot bring | `labels/`, `patroncards/`, `C4::Labels`, `C4::Patroncards`, `C4::Creators`, `C4::ClassSplitRoutine` | For every label template and layout of the copy, Elzevir's PDF of fictional Items carries the same text per label as Koha's, each label's first line within 1 mm of Koha's, and every barcode scans to the same value; every `creator_*` row of the copy arrives or is listed with its reason |

**Task 9.0 result** (production count run by Paulo on 2026-12-14 with `catalog-opac-count.sql`; aggregate figures only, no row names a person, a record or a list). Production has 18,995 records, all MARC21, and 30,222 Items, close to the copy's 18,919 and 30,034. Every figure matches the copy or a case that a finished task already covers, so the order of tasks 9.1 to 9.9 stands:

- `additional_contents`: the same 16 rows as the copy, all in the `default` language, none limited to a branch and none scheduled; 2 HTML blocks have expired. Their HTML has a script in 1 HTML block, a frame in 1 page, images in 7 rows (outside images in 5), styles in 13 and links to Koha's page addresses in 2. The switch of task 9.1 drops scripts, frames and styles and counts them, turns outside images into links, and task 9.13 answers Koha's page and news addresses with redirects.
- `cover_images`: 2 images on 1 record, with local covers off (`LocalCoverImages` and `OPACLocalCoverImages` 0), as on the copy (task 9.2).
- Lists: 1 private list with 1 entry and 1 owner, no public list and no shares; `OpacAllowSharingPrivateLists` is 0. The switch of task 9.8 brings that list to its owner's account with sharing off, as its oracle proof shows. The copy had none because its patrons were removed.
- Authorities: 1 (`PERSO_NAME`), named by `$9` in 1 record. Another 22 `$9` values in 10 records name no authority row; the switch keeps their headings and counts them ([authority merge](../specs/catalog/authority-merge.md), item 40). No record reaches the 400-value cap.
- `773` in 3 records (2 with `$w`), `774` in none (task 9.5); `690` in 130 records and `653` in 22 (task 9.3).
- `OPACUserCSS` (50,983 characters), `OPACUserJS` (35,296) and `IntranetUserJS` (8,022) are in use. The switch names them in its report and brings neither ([appearance](../specs/interface/appearance.md), item 9); ad hoc CSS and JavaScript are out of this phase.

Order: 9.0 runs first on Paulo's machine, and 9.1 starts while awaiting the report because the copy already shows its 16 rows. Then 9.2 to 9.9 in the order of the table, each finished before the next. Task 9.10 was added on 2026-12-06, and Paulo moved it ahead the same day: it runs alongside 9.1 and before 9.2, each of its parts finished before the next. Task 9.11 was added on 2026-12-06 and runs right after parts a and b of 9.10, each of its parts finished before the next. Task 9.12 was added on 2026-12-06 and runs after 9.8, since it needs covers and lists. Task 9.13 was added on 2026-12-06 and Paulo placed it right after 9.2: parts a to f run there in order, except that part d runs right after part b and before part c (Paulo, 2026-12-06), then h and i, since none of them needs a task still open; part g runs after 9.12, part a, and 9.8, and offers saved searches once 9.10, part c, is done. Each part is finished before the next. Task 9.14 was added on 2026-12-11 and runs alongside the open tasks, since it shares no module with them; its parts run from a to e in order, each finished before the next.

Out of this phase: OPAC tags and comments, ad hoc CSS or JavaScript, and editable MARC frameworks (Block B of the inventory); covers from paid services (Syndetics and others with paid keys; Google Books and Amazon join task 9.2 by Paulo's decision of 2026-12-06, shown from the reader's browser); Koha's easy analytical records (an Item attached to a host record) and item groups; and the parts of the catalog UX review named above.

### Phase 10: serials

> Status: **approved** by Paulo on 2026-12-06 (PR #536), with season names from Fluent, a plain-text replacement for `published_on_template`, and retiring in place of deleting a frequency or pattern in use. Basis: the roadmap row below ([cutover gaps](../specs/migration/gaps.md), §2, items A21 and A22 of the inventory) and a reading of Koha 26.05.05: `C4/Serials.pm`, `C4/Serials/Frequency.pm`, `C4/Serials/Numberpattern.pm`, `Koha/Subscription.pm` and `Koha/Subscription/*`, the `serials/` screens, `opac/opac-serial-issues.pl`, `misc/cronjobs/serialsUpdate.pl`, and the tests `t/Serials/*.t`, `t/db_dependent/Serials.t`, `t/db_dependent/Serials_2.t` and `t/db_dependent/Serials/*.t`.

None of these tasks blocks the switch: the copy has nothing to carry. On the oracle copy (read on 2026-12-06) `subscription`, `serial`, `subscriptionhistory`, `subscriptionroutinglist`, `alert` and `aqbooksellers` are empty. `subscription_frequencies` holds Koha's 13 factory rows and `subscription_numberpatterns` its 4, both translated by the installer with errors (the "Number" pattern reads `Não. {X}`, and the frequency every 3 months reads "4 meses"). The only serials notice is `SERIAL_ALERT`; there is no `claimissues` notice. No record has `biblio.serial` set, 26 records have Leader/07 `s`, and no item has `enumchron`. Preferences: `RoutingSerials` on, `RoutingListAddReserves` off, `SubscriptionHistory` simplified, `PreserveSerialNotes` on, `makePreviousSerialAvailable` off, `SubscriptionLog` on, `OPACSerialIssueDisplayCount` and `StaffSerialIssueDisplayCount` 3, `SerialsDefaultEmailAddress` empty. So the count on Paulo's machine (10.0) decides how much each migration must carry, and every proof against the oracle comes from fictional subscriptions created by a script in `tools/koha-parity/` inside a transaction rolled back at the end (`txn_begin` and `txn_rollback`), with `/tmp/pp` cleared, memcached restarted, and a check that nothing was written.

How Koha works, in short. A subscription ties a record to a frequency (a unit of day, week, month or year, with issues per unit or units per issue, or none for irregular), a numbering pattern (up to three counters X, Y and Z, each with an increment, an "every" step, a reset value and a ceiling, shown as a number, a day, month or season name), a first issue date, irregular issue positions, and a length in issues, weeks or months that gives its end date. Each subscription has exactly one expected issue (`serial` with status 1). Changing that issue to arrived, late, missing, not issued or claimed creates the next expected issue with the next number (`GetNextSeq`) and date (`GetNextDate`), skipping irregular positions (`GetFictiveIssueNumber`). Receiving can create Items with the issue's numbering in `enumchron`. A nightly job marks expected issues past their date plus the grace period as late, staff claim late and missing issues from the vendor by e-mail, and the history keeps received and missing lists that staff and the OPAC show.

In Elzevir the subscription, its issues, frequencies, numbering patterns, routing lists and vendors are entities of their own, since the BIBFRAME ontology has no equivalent. The description stays BIBFRAME: the subscription belongs to an Instance whose Work is a `bf:Serial`, each received copy is a `bf:Item` with `bf:enumerationAndChronology`, and MARC appears only at the boundary. Prediction is a set of pure functions in `elzevir-domain` that take the subscription state, the frequency, the pattern and the day, and every number and date they give is checked against Koha's for the same input.

Each task follows the seven method rules, with evidence from a scenario on the oracle and the database restored afterward. Every task that touches a screen is checked in the real binary with realistic fictional data, on desktop and phone, in light and dark, with screenshots in the PR. Each task brings its own part of the Koha switch (rule 7), and 10.8 proves the whole switch at the end. Each task also moves the serials preferences it covers in `tools/sysprefs-triage.json` from `fora-v1` to their destination (`elzevir.toml`, a rule, or the interface); `SubscriptionLog` stays fixed, since the audit log records every write.

| # | Task | Koha reference | Done when |
|---|---|---|---|
| 10.0 | Production count on Paulo's machine, aggregate figures only: subscriptions open, closed and expired, by length type; issues by status; frequencies and numbering patterns in use (rule only, with how many subscriptions each); subscriptions with irregularities, `skip_serialseq`, `manualhistory`, `serialsadditems`, a grace period, a locale, `published_on_template` or additional fields; issues with Items (`serialitems`); routing lists and their member counts; patron alerts (`alert`); vendors linked to subscriptions and contacts with `claimissues`; claims sent (`claims_count`); serials notices in use; serials sub-permissions given to staff | [`tools/koha-parity/serials-count.sql`](../../tools/koha-parity/serials-count.sql), run with `koha-mysql` | Report confirms or changes the order of tasks 10.1 to 10.8, and decides whether 10.7 is needed, without personal data |
| 10.1 | Frequencies and numbering patterns as records the library creates, edits and orders, with Koha's 13 frequencies and 4 patterns as factory rows whose labels come from Fluent (English and pt-BR, so `No. {X}` reads `Nº {X}`). A pattern is validated before saving (counters named in the text must have an increment, "every" and ceiling; month, day and season names come from Fluent in the subscription's language). Deleting a row in use is refused with the list of subscriptions that use it, where Koha warns and then detaches them; instead, a row can be retired, which keeps it working for the subscriptions that use it and hides it from new ones. New profile permission for managing them. The switch brings `subscription_frequencies` and `subscription_numberpatterns`, matching a Koha row to a factory row by its rule and keeping the library's own rows | `C4::Serials::Frequency`, `C4::Serials::Numberpattern`, `serials/subscription-frequencies.pl`, `serials/subscription-numberpatterns.pl`, `C4::Serials::_numeration`, `installer/data/mysql/en/mandatory/sample_frequencies.yml` and `sample_numberpatterns.yml`, `t/db_dependent/Serials/Frequency.t`, `t/db_dependent/Serials/Numberpattern.t` | The copy's 13 frequencies arrive as the factory rows, with label differences listed in the switch report, and its 4 patterns as the factory rows or, where the installer's translation changed the formula (`Não. {X}`), as library rows the report names next to the factory row they resemble (spec, item 23); an invalid pattern and the deletion of a row in use are refused with their reason, and a retired row still predicts for its subscriptions but is not offered for new ones |
| 10.2 | Subscription and prediction. Part a: the model pieces the catalog deferred until serials, `362` (first and last issue, `bf:firstIssue` and `bf:lastIssue`) and `321` (former frequency), in the form LC's MARC to BIBFRAME conversion gives them, with round trips. Part b: the pure prediction functions (next number, next date, fictive issue number, end date, expiry), ported rule by rule with `/// Koha:` and checked against Koha's tests and recorded scenarios. Part c: the subscription (Instance, branch, location and collection for new Items, call number, frequency, pattern with starting counters, first issue date, irregular positions, length in issues, weeks or months, grace period, staff and OPAC notes, optional vendor once 10.4 exists) with its staff screen, a prediction preview from which irregular issues are ticked, the first expected issue, and the Instance's Work given the `bf:Serial` class when it lacks it, as Koha sets `biblio.serial`. Subscriptions are in the Tantivy index, and staff search them by title, ISSN, branch, vendor, call number and state. New permissions for creating, editing and deleting. The switch brings `subscription` | `C4::Serials::NewSubscription`, `GetNextSeq`, `GetSeq`, `GetNextDate` (`_get_next_date_day`, `_week`, `_month`, `_year`), `GetFictiveIssueNumber`, `_delta_units`, `GetExpirationDate`, `serials/subscription-add.pl`, `serials/showpredictionpattern.pl`, `serials/serials-search.pl`, `t/Serials/GetNextSeq.t`, `t/db_dependent/Serials/GetNextDate.t`, `GetNextSeq.t`, `GetFictiveIssueNumber.t` | Every case of Koha's prediction tests passes as a unit test, and a recorded oracle scenario of each factory frequency and pattern (with irregularities, `skip_serialseq`, several issues per unit, February 29 and a month-end start) predicts the same numbers and dates as Koha for the next 24 issues, or a recorded deviation |
| 10.3 | Receiving. Staff change one or several issues to arrived, late, missing (plain or with one of Koha's four reasons: never received, sold out, damaged, lost), not issued or deleted, edit number and dates, add an unexpected issue, and generate the next issue while skipping some; the next expected issue is created as in Koha, notes carried over as `PreserveSerialNotes` says. When the subscription adds Items, each arrived issue creates its copies with the issue numbering in the Item's enumeration and chronology, the next barcode when the library numbers barcodes automatically, and the subscription's branch, location, collection and call number; optionally the previous issue's Item becomes loanable under another circulation policy (`makePreviousSerialAvailable`). Every change goes through the writer and the audit log. New receiving permission. The switch brings `serial` and `serialitems` | `C4::Serials::ModSerialStatus`, `NewIssue`, `DelIssue`, `_handle_seqno`, `AddItem2Serial`, `GetPreviousSerialid`, `serials/serials-edit.pl`, `serials/serials-collection.pl` (`cud-gennext`), `t/db_dependent/Serials.t`, `t/Serials/ModSerialStatus.t` | A recorded oracle scenario of a year of receiving (arrived, late, missing, not issued, skipped and deleted issues) leaves the same issues, numbers, dates and received and missing lists as Koha; each arrived issue's Items carry its numbering and export to `952 $h` as Koha's do |
| 10.4 | Late issues and claims, with the vendor registry. Part a: one generic vendor registry, not a serials-only table: name, active, notes, and contacts with e-mail and the flags "receives serial claims" and "primary for serials"; Phase 11 (task 11.2) adds the acquisitions fields to the same registry. The switch brings `aqbooksellers` and `aqcontacts` in one migration that 11.2 extends. Part b: a scheduler run marks expected issues past their date plus the grace period as late, in the library's time zone. Part c: the late and missing list by vendor, from which staff claim chosen issues by e-mail through the existing notices, with the claim date and count kept and a claim refused with its reason when the vendor has no claims contact or the library no sender address. New claiming permission | `misc/cronjobs/serialsUpdate.pl`, `C4::Serials::GetLateOrMissingIssues`, `GetSuppliersWithLateIssues`, `updateClaim`, `can_claim_subscription`, `C4::Letters::SendAlerts` (`claimissues`), `SerialsDefaultEmailAddress`, `SerialsDefaultReplyTo`, `serials/claims.pl`, `t/db_dependent/Serials/Claims.t`, `updateClaim.t` | For the same state and day, the late run marks the same issues as Koha's job and the claim list shows the same issues by vendor; a claim sends one e-mail to the vendor's claims contacts and counts as Koha does; the refusals are tested |
| 10.5 | Collection and history. Part a: the received and missing summary, computed from the issues unless the subscription keeps a manual history, with the staff and OPAC notes, on the staff record and the OPAC record in Koha's simplified and full views, showing the latest issues as `OPACSerialIssueDisplayCount` and `StaffSerialIssueDisplayCount` say. Part b: a patron in the OPAC asks to be told of new issues, and receiving an issue sends that notice through message preferences (8.2), with these requests included in LGPD anonymization and data export. Part c: the boundary, where the summary goes to RDF as `bf:enumerationAndChronology` and to MARC as embedded textual holdings (`866`), round-trip tested; Koha exports no holdings summary, so this part is an addition, not parity. The switch brings `subscriptionhistory` and `alert` | `C4::Serials::GetSubscriptionHistoryFromSubscriptionId`, `ModSubscriptionHistory`, `PrepareSerialsData`, `GetFullSubscriptionsFromBiblionumber`, `opac/opac-serial-issues.pl`, `opac/opac-alert-subscribe.pl`, `serials/subscription-history.pl`, `Koha::Subscription::subscribers`, `SERIAL_ALERT`, `SubscriptionHistory` | For a recorded oracle history, the staff and OPAC views list the same received and missing issues as Koha's; an alert request is honored on the next arrival and removed when the patron is anonymized |
| 10.6 | Renewal and expiry: renew with a new start and length, close and reopen (the expected issue becomes stopped and back), a staff worklist of subscriptions that expire before a chosen date, a warning on the receiving screen when a subscription is about to expire or has expired, and a staff home notice. New permissions for renewing and checking expiry | `C4::Serials::ReNewSubscription`, `GetSubscriptionLength`, `abouttoexpire`, `HasSubscriptionExpired`, `HasSubscriptionStrictlyExpired`, `CloseSubscription`, `ReopenSubscription`, `serials/subscription-renew.pl`, `serials/checkexpiration.pl`, `t/db_dependent/Serials/ReNewSubscription.t` | Renewal end dates and the "about to expire" and "expired" answers match Koha for each length type in recorded scenarios; closing and reopening move the expected issue as Koha does |
| 10.7 | Routing lists, only if the 10.0 count shows use: an ordered list of patrons per subscription, a printable routing slip per issue with the library's note, and optionally holds placed in the list's order (`RoutingListAddReserves`); patrons see their lists in the OPAC. The lists are included in LGPD anonymization and data export. New routing permission. The switch brings `subscriptionroutinglist` | `C4::Serials::addroutingmember`, `reorder_members`, `delroutingmember`, `getroutinglist`, `serials/routing.pl`, `serials/routing-preview.pl`, `opac/opac-routing-lists.pl`, `RoutingSerials`, `RoutingListNote` | The slip lists the same patrons in the same order as Koha's; holds from the list match Koha's priorities; anonymizing a patron removes them from every list |
| 10.8 | The whole serials switch on the copy: a fictional set of subscriptions created on the oracle (several frequencies and patterns, received, late, claimed and missing issues with Items, history, alerts and, if 10.7 runs, routing) is switched, and `verify-koha` compares every serials table by Koha number; the next issue predicted after the switch is the one Koha predicts. The switch maps Koha's serials sub-permissions to the new profile permissions. The fictional set is created and removed by a script in `tools/koha-parity/`, and the copy is restored | `subscription`, `serial`, `serialitems`, `subscriptionhistory`, `subscription_frequencies`, `subscription_numberpatterns`, `subscriptionroutinglist`, `alert`, `aqbooksellers`, `aqcontacts`, `user_permissions` (module `serials`), [koha-verification.md](../specs/migration/koha-verification.md) | Zero unexplained differences in the verifier; for each switched subscription, the next number and date match Koha's |

Order: 10.0 runs first on Paulo's machine, and 10.1 starts while awaiting the report, since the copy already shows the factory frequencies and patterns. Then 10.2 to 10.6 and 10.8 in the order of the table, each finished before the next, and 10.7 last. The count (2026-12-06) showed no serials in use on Paulo's instance, routing lists included; Paulo kept 10.7 anyway, after 10.8, since other libraries that leave Koha may use routing lists. Paulo's first sketch had the migration as a task of its own; here each task brings its own part of the switch (rule 7), and 10.8 proves it end to end.

Known differences to settle in the specifications, each recorded in [known deviations](../known-deviations.md) once approved: Koha's season names are English whatever the subscription's locale, while Elzevir takes them from Fluent; Koha's `published_on_template` is Template Toolkit code, which Elzevir does not run: task 10.3 replaces it with a plain text that uses the numbering pattern's placeholders (`{X}`, `{Year}`, `{MonthName}` and the like) and fills the issue's "published on" text when it is created, and the switch converts templates that use only those values and lists the rest; Koha's claim list ignores the grace period that its late job honors, and Elzevir keeps that behavior for parity; and Koha, after a warning, detaches subscriptions when a frequency or pattern in use is deleted (they lose prediction), while Elzevir refuses the deletion; an oracle scenario records Koha's behavior so the deviation is documented with evidence.

Out of this phase: the subscription's fund, cost and order link, renewal that adds a purchase suggestion (`RenewSerialAddsSuggestion`), and ordering a subscription from acquisitions (Phase 11); Mana KB sharing, additional fields on subscriptions, duplicating a subscription (`SubscriptionDuplicateDroppedInput`), batch editing of subscriptions, and the CSV export of late issues; branch-restricted editing (`superserials` with `IndependentBranches`), which follows however the staff profiles of 8.1 treat branches; MARC21 Holdings records as a format of their own; and the Koha notices for subscriptions beyond `SERIAL_ALERT` and `claimissues`.

### Phase 11: acquisitions

> Status: **complete** on 2026-12-18 with task 11.7 (PR #1254), except the production count of task 11.0, which runs on Paulo's machine. Approved by Paulo on 2026-12-06 (PR #537), with order-line prices kept as integers in millionths of the currency unit. Basis: the approved roadmap ("purchase suggestions, vendors, funds, and orders"), inventory items A23 and A24, and the [cutover gaps](../specs/migration/gaps.md), §2. Studied in Koha 26.05.05: `C4/Acquisition.pm`, `C4/Budgets.pm`, `C4/Suggestions.pm`, `Koha/Acquisition/*`, `Koha/Suggestion(s).pm`, the `acqui/`, `suggestion/` and `admin/` screens, and their `.t` tests.

Acquisitions do not block the switch. On the oracle copy (read-only count, 2026-12-06) `aqbooksellers`, `aqcontacts`, `aqbudgetperiods`, `aqbudgets`, `aqbasket`, `aqorders`, `aqinvoices` and `suggestions` are empty. The preferences are Koha's defaults: `suggestion` on, `AcqCreateItem` set to `ordering`, `CalculateFundValuesIncludingTax` on, `OrderPriceRounding` and `TaxRates` empty, `OPACSuggestionMandatoryFields` set to `title`, no suggestion limits, and `AcqWarnOnDuplicateInvoice`, `AcqEnableFiles`, `ClaimsBccCopy`, `EmailPurchaseSuggestions`, `MarcFieldsToOrder` and `AcqItemSetSubfieldsWhenReceived` off or empty. The active currency is `REAL` at rate 1 with an empty ISO code, next to four inactive sample currencies. The copy has 7 suggestion reasons (`SUGGEST`), 5 suggestion formats (`SUGGEST_FORMAT`), 3 order cancellation reasons, 2 vendor payment methods, no custom suggestion status, and 9 notice templates (7 for suggestions, `ACQORDER` and `ACQCLAIM`). With no data on the copy, every parity proof creates fictional vendors, budgets, orders and suggestions inside a rolled-back transaction (or with a `mysqldump` backup), keeps the setup script in `tools/koha-parity/`, and restores the database afterward. The production count (11.0) decides how much each switch must carry.

**Prices and the cent.** Koha keeps order prices with six decimals (`decimal(28,6)`) and, with `OrderPriceRounding` empty as on the copy, sums the unrounded values: a fund's ordered amount is the sum of `ecost_tax_included × quantity` over unreceived lines (`GetBudgetOrdered`), and its spent amount the sum of `COALESCE(unitprice_tax_included, ecost_tax_included) × quantity` over received lines, plus shipping charged to the fund and the adjustments of closed invoices (`GetBudgetSpent`). By that code, a list price of 33.33 with a 10% discount gives an estimated cost of 29.997, so three copies commit 89.991, shown as 89.99; rounding each copy to cents first would give 90.00. `Money(i64)` in cents alone therefore cannot match Koha cent for cent. Decided by Paulo on 2026-12-06, to be recorded in an ADR in 11.3: order-line amounts are an integer newtype in millionths of the currency unit, as Koha's columns; discount and tax rates are integers in ten-thousandths; an amount becomes `Money` only for display, fund totals, and anything that leaves acquisitions, such as an Item's price. Rounding to the cent on every line (Koha's `nearest_cent`) is the library's choice in `elzevir.toml`. Nothing uses `f64`.

Vendors, budgets, funds, baskets, orders, invoices and suggestions are entities of their own, since the LC ontology has none of them. The ordered resource is an ordinary Work and Instance in the catalog, and a received Item records its acquisition in `bf:immediateAcquisition`, with prices kept outside the description as Items do today. Fund codes, vendor numbers and Koha's authorised values appear only in the migration adapter; reasons, formats and payment methods are generic registries the library edits, and a suggestion's format uses the official material types. Each task follows the seven method rules and carries its own part of the switch (rule 7); 11.7 proves the whole switch end to end. Every task that touches a screen is checked in the real binary with realistic data, on desktop and phone, in light and dark, with screenshots in the PR. Phase 10 creates a generic vendor registry for serial claims (10.4); Phase 11 extends that registry and does not create a second one. If `crates/elzevir-store/src/schema.rs` is still near the 3,000-line limit, the first migration of the phase splits it in its own PR.

| # | Task | Koha reference | Done when |
|---|---|---|---|
| 11.0 | Production count on Paulo's machine, aggregate figures only: vendors (active, with contacts, by currency), budgets and funds (active, depth of the fund tree), baskets by state (open, closed, standing, grouped) and by when items are created, orders by `orderstatus`, invoices (open, closed, with shipping or adjustments), suggestions by status and year, currencies in use, and the preferences above | `tools/koha-parity/acquisitions-count.sql` | Report confirms or changes the order and scope of tasks 11.1 to 11.7 without personal data |
| 11.1 | Purchase suggestions, in [suggestions](../specs/acquisitions/suggestions.md). Part a: the reader suggests in the OPAC (title required; which fields show and which are required set in `elzevir.toml`; limits on open suggestions and on suggestions per period; a warning when the catalog already has the title; the reader sees and deletes their own pending suggestions), and staff suggest for a patron. Part b: the staff worklist by status (pending, checked, accepted, rejected, ordered, available) with reason, manager, branch and fund; each status change notifies the patron through the existing channels by their message preferences; suggestion permissions in the staff profiles (8.1). Part c: suggestions in the staff search index; LGPD anonymization (the suggestion stays without the patron) and data export; a retention period; and the switch bringing `suggestions` with their reasons and formats | `Koha::Suggestion::store`, `C4::Suggestions::ModSuggestion`, `Koha::Suggestions` (`filter_by_pending`, `search_limited`), `opac/opac-suggestions.pl` (`MaxOpenSuggestions`, `MaxTotalSuggestions`, `NumberOfSuggestionDays`, `OPACSuggestionMandatoryFields`, `OPACSuggestionUnwantedFields`, `AnonSuggestions`, `C4::Search::FindDuplicate`), `suggestion/suggestion.pl`, `EmailPurchaseSuggestions`, `misc/cronjobs/purge_suggestions.pl`, `t/db_dependent/Suggestions.t`, `t/db_dependent/Koha/Suggestions.t` | Limits refuse the same suggestions as Koha for the same patron and day on the oracle; each status change queues the same notice as Koha's; a search finds a suggestion by title, author or ISBN; anonymizing a patron leaves their suggestions without them |
| 11.2 | Vendors, in [vendors](../specs/acquisitions/vendors.md) (items 14 to 27), extending the Phase 10 registry: addresses, phone, site, account number, notes, active flag; contacts with the flags for orders, acquisition claims and serial claims and the primary contacts; aliases; list and invoice currency; whether list and invoice prices include tax; tax rate; default discount; delivery time; payment method; contracts with dates. Vendors in the staff search by name and alias. The contracts permission in the staff profiles, with the switch mapping Koha's `contracts_manage`; each other acquisitions permission arrives with the commands it guards (baskets, orders and basket groups in 11.4, invoices in 11.5 and receiving in 11.6, whose late list and claims need it first), with its Koha mapping, so that no permission guards nothing. The switch extends Phase 10's `aqbooksellers` and `aqcontacts` module with these columns, `aqbookseller_aliases` and `aqcontract` | `Koha::Acquisition::Bookseller(s)`, `Koha::REST::V1::Acquisitions::Vendors::delete`, `acqui/vendors.pl`, `acqui/booksellers.pl`, `aqbooksellers`, `aqcontacts`, `aqbookseller_aliases`, `aqcontract`, permission flag 11 (`vendors_manage`, `contracts_manage`), `t/db_dependent/Koha/Acquisition/Booksellers.t` | A vendor with baskets, invoices or subscriptions cannot be deleted, as in Koha; search finds a vendor by an alias; a staff member without a new permission is refused on each route and command that needs it (a test per permission); every fictional vendor of the oracle scenario arrives with the switch |
| 11.3 | Budgets, funds and currencies. Part a: currencies by ISO 4217 code with a rate to the library's currency, one active, archivable; the switch maps Koha's free-text code through `isocode` or lists it for the library to choose. Part b: budgets (start, end, active, locked, total) and a fund tree (code, name, branch, allocated amount, warning thresholds, owner, users, who may use it), with allocated, ordered, spent and available per fund and per subtree in one pure function, and the lines behind each total; a fund cannot be given more than its parent or the budget has left, nor be moved under its own descendant; the switch brings `aqbudgetperiods`, `aqbudgets` and `aqbudgetborrowers`. Part c: close the year by copying a budget with its funds (with or without amounts); moving its unreceived orders went to 11.4 (Paulo, 2026-12-11). The ADR on prices and the cent ([ADR 0012](../adr/0012-acquisitions-amounts.md)) | `C4::Budgets` (`GetBudgetOrdered`, `GetBudgetSpent`, `GetBudgetHierarchyOrdered`, `GetBudgetHierarchySpent`, `CheckBudgetParent`, `admin/check_parent_total.pl`, `CanUserUseBudget`, `CanUserModifyBudget`, `CloneBudgetPeriod`, `MoveOrders`, `FieldsForCalculatingFundValues`), `Koha::Acquisition::Budget(s)`, `Fund(s)`, `Currency`, `Currencies`, `admin/aqbudgetperiods.pl`, `admin/aqbudgets.pl`, `admin/currency.pl`, `acqui/spent.pl`, `acqui/ordered.pl`, `t/db_dependent/Budgets.t`, `t/db_dependent/Koha/Acquisition/{Budgets,Funds,Currencies}.t` | For order lines written on the oracle in a rolled-back transaction, each fund's and subtree's ordered and spent amounts equal Koha's cent for cent, with tax included and excluded and with rounding off and to the cent |
| 11.4 | Baskets and orders. Part a: baskets (vendor, name, notes, branch, standing or not, when Items are created: on ordering, on receiving or on cataloguing), closed and reopened, the order e-mailed to the contacts marked for orders, and basket groups printed as a Typst order. Part b: order lines from a new record (through record creation and matching), an existing record, an accepted suggestion (which becomes ordered) or a MARC file (through the import and matching, with fund, quantity and price read from the fields the library maps); prices as Koha's ordering calculation (vendor price × rate, discount, tax, estimated cost) and the fund's warning thresholds; Items created on ordering carry an "on order" status the OPAC shows. Part c: cancel a line with a reason (removing its "on order" Items and, on request, the record, with Koha's refusals; a suggestion returns to accepted), move a line to another vendor's basket, duplicate lines, move a budget's unreceived lines to the new year's budget (from 11.3), and orders in the staff search (title, ISBN, vendor, basket, invoice, status). Part d: an order for a Phase 10 subscription, with its fund and cost, and `RenewSerialAddsSuggestion`. The switch brings `aqbasket`, `aqbasketgroups`, `aqorders` and `aqorders_items` | `C4::Acquisition::NewBasket`, `ReopenBasket`, `ModBasket`, `NewBasketgroup`, `CloseBasketgroup`, `TransferOrder`, `Koha::Acquisition::Basket(s)`, `Koha::Acquisition::Order` (`store`, `cancel`, `duplicate_to`, `populate_with_prices_for_ordering`), `acqui/basket.pl`, `basketgroup.pl`, `neworderempty.pl`, `addorder.pl`, `newordersuggestion.pl`, `addorderiso2709.pl`, `newordersubscription.pl`, `cancelorder.pl`, `transferorder.pl`, `histsearch.pl`, `t/db_dependent/Acquisition/{NewOrder,TransferOrder,close_reopen_basket,populate_order_with_prices,OrderFromSubscription}.t`, `t/db_dependent/Koha/Acquisition/{Basket,Order}.t` | For oracle lines with discount, tax in and out of the list price, a foreign currency and quantities above one, every stored price and tax value equals Koha's, and each fund's ordered amount matches cent for cent; a MARC file creates the same lines as `addorderiso2709.pl`; a cancellation is refused for the same reasons as Koha's; after moving unreceived orders both budgets show Koha's totals |
| 11.5 | Receiving and invoices. Part a: invoices (number, vendor, shipment and billing dates, shipping cost and its fund, adjustments with reason, fund and "encumber while open"), closed, reopened, merged and deleted, with a warning on a repeated number. Part b: receive a line fully or in part into an invoice (a partial receipt splits the line as Koha does), at the actual price by Koha's receiving calculation, with a fund change, and standing orders received again and again; Items created on receiving, or the "on order" ones, become available with `bf:immediateAcquisition` and their price; the suggestion becomes available and its patron is notified. Part c: undo a receipt, returning the quantity to the parent line and removing Items created on receiving, with Koha's refusals. The switch brings `aqinvoices` and `aqinvoice_adjustments` | `C4::Acquisition::ModReceiveOrder`, `CancelReceipt`, `AddInvoice`, `ModInvoice`, `CloseInvoice`, `ReopenInvoice`, `MergeInvoices`, `DelInvoice`, `Koha::Acquisition::Order::populate_with_prices_for_receiving`, `Koha::Acquisition::Invoice(s)`, `acqui/parcels.pl`, `parcel.pl`, `orderreceive.pl`, `finishreceive.pl`, `invoice.pl`, `invoices.pl`, `t/db_dependent/Acquisition.t`, `t/db_dependent/Acquisition/{CancelReceipt,Invoices,StandingOrders}.t`, `t/db_dependent/Koha/Acquisition/Invoice/Adjustments.t` | A scenario with full and partial receipts, a receipt at another price, shipping, adjustments and an undone receipt leaves the same lines, statuses and per-fund ordered and spent amounts as Koha, cent for cent; Items created on ordering and on receiving end in the same state as Koha's |
| 11.6 | Late orders and claims, in [late orders](../specs/acquisitions/late-orders.md), bringing the `receive` permission that 11.5 reuses: the list of late lines (closed basket, not fully received, not cancelled, past a number of days, the estimated delivery date or the vendor's delivery time), filtered by vendor and expected date and exported as CSV; the estimated delivery date edited by line; a claim e-mailed to the contacts marked for acquisition claims with the library's template, with the claim count and dates kept. The switch brings `aqorders_claims` | `Koha::Acquisition::Orders::filter_by_lates`, `Koha::Acquisition::Order::claim`, `claims`, `claims_count`, `acqui/lateorders.pl`, `lateorders-export.pl`, `moddeliverydate.pl`, `C4::Letters::SendAlerts` (`claimacquisition`), `ClaimsBccCopy`, `t/db_dependent/Koha/Acquisition/Orders.t` | For a fixed day and delay, the late list equals Koha's for the same scenario; a claim sends the same message to the same contacts and increments the count as Koha does |
| 11.7 | The whole acquisitions switch, end to end: `migrate-koha` brings every table of 11.1 to 11.6 and the notice templates for suggestions, orders and claims, and `verify-koha` compares them by Koha number | [koha-cutover.md](../specs/migration/koha-cutover.md), [koha-verification.md](../specs/migration/koha-verification.md), the tables above | On a fictional acquisitions dataset written to the oracle and restored afterward, every row arrives or is listed with its reason, and after the switch each fund's ordered, spent and available amounts equal Koha's cent for cent |

Order: 11.0 runs first on Paulo's machine, and 11.1 starts while awaiting the report, because `suggestion` is on and the suggestion form is what the public sees. Then 11.2 to 11.7 in the order of the table, each finished before the next, except that Paulo moved 11.3 ahead of 11.2 on 2026-12-07: 11.2 needs Phase 10's vendor registry (10.4) merged first, and 11.3 needs no vendor. 11.3 brings the currency, budget and fund permissions it needs, 11.2 the contracts permission, 11.4 and 11.5 the permissions of their own commands, and 11.6 the receiving permission that 11.5 reuses; part d of 11.4 needs Phase 10's subscriptions. A suggestion becomes ordered and available in 11.4 and 11.5, since those transitions follow the order and the receipt.

Out of this phase: EDIFACT; vendor interfaces that keep vendor logins and passwords (`aqbookseller_interfaces`) and vendor issues (`aqbookseller_issues`); budget planning by statistical category (`aqbudgets_planning`) and the statistical fields `sort1` and `sort2`, which the switch lists for review; invoice files (`AcqEnableFiles`, off on the copy); staff notified on receipt (`aqorder_users`); `MarcOrderingAutomation`; and `AcqViewBaskets`, which the permissions of 11.2 replace.

### Phases 7 through 12 (approved roadmap, with each phase detailed here before it starts)

Order reviewed in task 6.6 and approved by Paulo on 2026-11-27 ([cutover gaps](../specs/migration/gaps.md), §3): first what blocks the Castro Alves cutover, then what the public sees.

| Phase | Subject | Inventory items |
|---|---|---|
| 7 | Everyday circulation | Extra patron fields with migration and SIP2 currency at cutover, lost, damaged, and withdrawn with refunds, holds to pull, reminder before due date, automatic renewal, reversal, settlement by replacing material or by compensation, and receipt, cancel hold with reason, on-site checkout and in-house use, interbranch transfers |
| 8 | Patrons and staff | Staff users and permissions by profile, messaging preferences, guardian for a minor, patron spreadsheet import, self-registration and password recovery, enrollment renewal, card replacement and merging |
| 9 | Catalog and OPAC | News, pages, and appearance without code, with Koha news migration, covers, local subjects (690) and free terms (653), authorities (merging, duplicates, links), parts and host, item batches, ABNT cataloging-in-publication record, lists, and MARC import speed |
| 10 | Serials | Subscriptions, numbering and prediction, receiving, late issues, claiming, and holdings |
| 11 | Acquisitions | Purchase suggestions, vendors, funds, and orders |
| 12 | Reports | Block reports, overdue items, lost items, and census |

After Phase 12: AI assistant, WhatsApp and Telegram (the label designer became task 9.14). Out of scope (Block B of the inventory): editable MARC frameworks and item types, Zebra and Elasticsearch, loose preferences, repeated daily summaries, interlibrary loan, course reserves, stock rotation and recalls, article requests, curbside pickup and home delivery, cash register, EDIFACT, Mana KB, OPAC tags and comments, plugins and ad hoc CSS or JS, free-form SQL in reports, offline circulation, ERM, preservation, and item groups.

### Universal import v4 track

**Increment 1a approved by Paulo on 2026-11-28. Revised phase 4 order (steps 0 and 4i to 4p) approved by Paulo on 2026-12-16**, from the universal import audit (PRs #1018 to #1021). This track has its own numbering. Approval for dedicated migration of a Koha installation remains recorded in global Phase 5.
The 2026-11-28 revision adds independent authority and patron imports to the universal tool contract. Phase 0 gathers evidence and tests that protect current behavior. [Study and inventory](../evidence/import-v4/README.md) and [proposed contract](../specs/catalog/universal-import-v4.md).

| Order | First verifiable delivery and phase boundary |
|---|---|
| 1a, approved | Private inventory of PostgreSQL text in CLI and Staff. Stream `COPY ... FROM stdin`, distinguish an empty table, row, null, and escaped text, and show counts and diagnostics by source. Prove 11,561 + 5 in the sample and refuse commands, exceeded limits, and stale previews. Inventory produces no entities. |
| 1b, merged | Private set of standalone files or selected container members, with stable source, bytes, and SHA-256 by member in CLI and Staff. Verification rereads each original. Evidence with three Cornell TSVs and two sheets from the Evergreen ZIP. |
| 1c, merged | Preview identities and relationships by recipe, with single or composite key and explicit cardinality. FOLIO profile proposes roles from structure. Evidence with Cornell, 5kItems, and an independent schema. [Contract and limits](../specs/catalog/cross-source-relationships.md) |
| 1d, merged | [SQL VALUES inventory and hybrid MARCXML report](../specs/catalog/structural-inventory.md) with source-isolation, truncation, and cancellation tests. |
| 2, merged | One class per vertical delivery. Patrons with approved permissions and references. Authorities with identity, variants, relationships, and later reconciliation. Reuse the bibliographic projection. Exercise each isolated class in CLI and Staff. |
| 3, merged | Combined selection and optional movements. Oracle for the seven combinations, resumption and reimport, versions revalidated in the transaction. |
| 4a to 4h, merged | Read-only inference: column roles, entity roles, single and composite keys, junctions and their reuse, staff field review, and identifier evidence (ISBN, ISSN, DOI). No inferred plan reaches a writer. |
| 0 | Before any new step: CLI catalog confirmation records the actor and checks permission (B-01); the CLI applies the mixed-source access policy (B-03); a catalog batch refuses a dump with patron tables unless the operator can inventory sources (B-04). |
| 4i | Detector contract without new detectors: several hypotheses per value and column, named features and counter-evidence, summed log2 weights with a versioned definition. Migrate ISBN, ISSN, and DOI; a header plus one checksum is no longer "likely". |
| 4j | Key and relation discovery at scale: one value-grouping pass with disk spill, results marked incomplete instead of refused, composite keys beyond two columns. Measure 100k and 1M rows and 100 tables. |
| 4k | Read-only executable recipe: versioned source description (members, columns, nulls, keys, foreign keys) plus a separate BIBFRAME mapping, identical in CLI and Staff. One header thesaurus. Requires 4i. |
| 4l | Narrow write slice: one profile-less tabular source, Work and Instance with title and identifiers, recipe, native preview, writer confirmation, and re-import without duplicates through the existing executor and matching. Requires 0, 4i, and 4k. |
| 4m | Permanent home for unprojected ("preserve") data and import lineage, with retention per batch kind. Requires 4l. |
| 4n | Widen: Items and 1:N, then N:N and authorities by role, then patrons behind the permission boundary. |
| 4o | More detectors under the 4i contract, ISMN first. |
| 4p | Holdout evaluation as the phase 4 exit: freeze engine and thresholds, then import a data family no agent has seen, with every profile disabled, after approval. |
| 5 | Advanced review and binaries in separate deliveries. Require a layout and oracle before accepting Biblioteca Fácil, PGDMP, or ISIS records. |
| 6 | Measure scale, authorized pilot, operation, and retention. Optional AI can propose a reviewable recipe using permitted data. |

### Order and critical path

```mermaid
flowchart LR
    T01["0.1 Workspace"] --> T02["0.2 CI"]
    T01 --> T03["0.3 Lock"] --> T04["0.4 Extrator"] --> T05["0.5 Codegen"]
    T05 --> T011["0.11 Triagem sysprefs"]
    T01 --> T06["0.6 Store"] --> T08["0.8 Web"]
    T01 --> T07["0.7 Memória"]
    T03 --> T10["1.0 Executor"] --> T012["0.12 Desvios"]
    T01 --> T010["0.10 Livro-razão"]
    T05 --> T11["1.1 Tabelas de caracteres"] --> T14["1.4 Conversão"]
    T01 --> T12["1.2 RecordRef"] --> T13["1.3 Escrita"]
    T12 --> T14
    T06 --> T15["1.5 Modelo"] --> T16["1.6 Mapeamento"]
    T14 --> T16 --> T17["1.7 Pipeline"] --> T18["1.8 Busca"] --> T19["1.9 OPAC"]
    T17 --> T110["1.10 Casamento"] --> T111["1.11 CLI"]
    T10 --> T112["1.12 Cenários de circulação"]
    T010 --> T112
    T10 --> T14
```

Critical path: **lock → extractor → codegen → character tables → conversion → mapping → pipeline → search → OPAC**. The scenario runner (1.0, at the start of Phase 1) and the ledger (0.10) run in parallel and must be ready before 1.4 and 1.12.

### First week after merge

1. PR 1: workspace, CI, and `layers.json` (0.1, 0.2).
2. PR 2: `koha-lock.json`, `koha_version.rs`, and the first generator, limited to `$RULE_KINDS` (0.3, part of 0.4 and 0.5). Prove the extractor → JSON → Rust pipeline with the smallest data set possible.
3. PR 3: `elzevir-store` with the single writer, `row_version`, `audit_log`, and `effect_outbox` (0.6).
4. PR 4: `elzevir-marc` reading ISO 2709 with `RecordRef` on a streaming buffer and limits, plus fuzzing (1.2, pulled into Phase 0 for priority).

Small PRs (up to ~500 lines, Horizon's rule), each with its own completion criteria.

---

## 5. What **to avoid** copying from Horizon

- **Code without human review.** Horizon says AI agents write most of its code and humans do not read every line. Its guarantees come from harnesses. Elzevir handles personal data (LGPD) and money (fines), so retain human review for patron, account, and permission modules, and for scenarios.
- **Giant files.** Horizon itself has a rule to contain `game.rs` (~21,700 lines). Start with small modules.
- **License incidents.** Horizon had to remove code written from another project's source (shader pack support, later redone in a clean room from a specification) and rewrite functions translated from OpenJDK. Reading Koha is permitted in Elzevir (same license), and the "spec before code" process remains for quality. Use any incompatibly licensed reference (such as proprietary system documentation or code) only as a behavior description, with provenance recorded, as in its `docs/cleanroom/`.
- **Scaling infrastructure we do not yet need.** Distributed harness execution across machines and the agent dashboard address Horizon's volume (326 harnesses). Start with a local runner and CI recordings.

---

## Sources

[horizon-rust/horizon](https://github.com/horizon-rust/horizon) repository, `main` branch, read on 2026-11-12:

- [README.md](https://github.com/horizon-rust/horizon/blob/main/README.md): status, performance, parity table by subsystem
- [AGENTS.md](https://github.com/horizon-rust/horizon/blob/main/AGENTS.md): crate map, test rules, small PRs
- [CONTRIBUTING.md](https://github.com/horizon-rust/horizon/blob/main/CONTRIBUTING.md): when parity need not be 1:1
- [docs/rust-parity.md](https://github.com/horizon-rust/horizon/blob/main/docs/rust-parity.md): pinned version, harnesses as spec, porting rules
- [docs/parity-workflow.md](https://github.com/horizon-rust/horizon/blob/main/docs/parity-workflow.md): runner, oracle reuse, gate, instability detector
- [docs/port-ledger.md](https://github.com/horizon-rust/horizon/blob/main/docs/port-ledger.md): method → function ledger
- [docs/version-ports.md](https://github.com/horizon-rust/horizon/blob/main/docs/version-ports.md): version pinning, generators, update process
- [docs/server-next.md](https://github.com/horizon-rust/horizon/blob/main/docs/server-next.md): tick order, exact parallelism, I/O, `SharedFrames`, deltas, memory, and startup
- [docs/server-levels.md](https://github.com/horizon-rust/horizon/blob/main/docs/server-levels.md): levels, `ExecutionRole`
- [docs/memory.md](https://github.com/horizon-rust/horizon/blob/main/docs/memory.md): mimalloc, `alloc-count`, heap census, introspection
- [docs/world-data.md](https://github.com/horizon-rust/horizon/blob/main/docs/world-data.md): numeric identities, palettes, uniform sections, NBT limits, atomic export
- [docs/layers.md](https://github.com/horizon-rust/horizon/blob/main/docs/layers.md): layers, dependency rule, file size limit
- [docs/owners.md](https://github.com/horizon-rust/horizon/blob/main/docs/owners.md): `server.properties` → `server.toml`
- [docs/how-horizon-is-built.md](https://github.com/horizon-rust/horizon/blob/main/docs/how-horizon-is-built.md): process, AI agents, license incidents
- [docs/cleanroom/README.md](https://github.com/horizon-rust/horizon/blob/main/docs/cleanroom/README.md): clean-room process

Library of Congress: [MARC-8 code tables](https://www.loc.gov/marc/specifications/codetables.xml). Koha: cited files verified on 26.06 and now in `reference/koha/` (26.05.05).

The historical exclusion of free-form SQL still applies to the operational database. The report studio introduces analytical SQL over a private item projection, with dedicated permission and execution limits. [ADR 0009](../adr/0009-report-studio.md)

The next reporting increments extend the native BIBFRAME and operational analytical catalog. Their delivery order, compatibility requirements and acceptance fixtures are in the [Report Studio expansion plan](report-studio-expansion.md).
