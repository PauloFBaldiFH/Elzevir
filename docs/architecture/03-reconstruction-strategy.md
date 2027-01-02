# Elzevir: Horizon-inspired reconstruction strategy

> Status: proposal for discussion. Supplements [01](01-architecture-assessment.md) and [02](02-implementation-approach.md).
> Date: 2026-11-12. Functional reference: Koha 26.06.00.052 (then in `koha/`, now Koha 26.05.06 in `reference/koha/`). Elzevir license: GPL-3.0-or-later.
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

- **`koha-lock.json`**: version `26.05.06`, source commit/tag, and SHA-256 of extracted files.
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

Out of this phase: housebound patrons, patron cards in bulk (done in 5.6b), patron clubs, discharges (reopened later: evolution roadmap item `Q-01`), and two-factor authentication for staff.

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

After Phase 12: AI assistant, WhatsApp and Telegram (the label designer became task 9.14). Out of scope (Block B of the inventory): editable MARC frameworks and item types, Zebra and Elasticsearch, loose preferences, repeated daily summaries, interlibrary loan, course reserves, stock rotation and recalls, article requests, curbside pickup and home delivery, the cash register and point of sale (the payment type, by contrast, is recorded when a payment is received: Paulo, 2026-12-19, decision F-12 of the v7.5 audit, roadmap item `W2-13`), EDIFACT, Mana KB, OPAC tags and comments, plugins and ad hoc CSS or JS, free-form SQL in reports, offline circulation, ERM, preservation, and item groups.

**Discharge is reopened.** The inventory had left the patron discharge ("nada consta") in Block B. Paulo reopened it on 2026-12-19 (decision E9 of the v7.5 audit) in **two kinds** (decision F-15), as roadmap item `Q-01`:

- **"On the date"**: the patron owes nothing today. The statement changes nothing else, and the patron goes on borrowing. It serves a re-enrolment, a grant renewal, or an administrative process. Koha has no such kind.
- **"Closing"**: the patron owes nothing and is leaving. It cancels the patron's holds and restricts the record, as Koha's discharge does (`Koha::Patron::Discharge`, `useDischarge`), and also ends the enrolment, which Koha does not. The conditions and effects the two share are proven against the oracle.

Both ask for the same conditions Koha asks for, no loan in progress and no debt, and both carry a code that anyone can check on a public page that shows no patron data beyond the initials. The rest of Block B stays out of scope. The three other items the audit reopened wait for their ADRs and for `T-DOC-12`. On 2026-12-24 Paulo brought into the roadmap interlibrary loan, course reserves, offline circulation, recalls, the cash register and point of sale, EDIFACT, and ERM, and also stock rotation, article requests, home delivery, and item groups. The cards are in [Koha modules brought back](#koha-modules-brought-back-2026-12-24). Decision F-12 is reversed by it.

Phase 12 is detailed as items interleaved in the evolution waves, and the work approved after Phase 11 is ordered in the [evolution roadmap](#evolution-roadmap-v75-audit) below ([Phase 12 items](#phase-12-reports-as-interleaved-items)).

### Universal import v4 track

**Increment 1a approved by Paulo on 2026-11-28. Revised phase 4 order (steps 0 and 4i to 4p) approved by Paulo on 2026-12-16**, from the universal import audit (PRs #1018 to #1021). Steps 4i to 4o merged from 2026-12-16 to 2026-12-18 under ADRs 0013 to 0020; the rows were marked on 2026-12-20. This track has its own numbering. Approval for dedicated migration of a Koha installation remains recorded in global Phase 5.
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
| 0, merged | Before any new step: CLI catalog confirmation records the actor and checks permission (B-01); the CLI applies the mixed-source access policy (B-03); a catalog batch refuses a dump with patron tables unless the operator can inventory sources (B-04). Merged in PRs #1023, #1025 and #1026 on 2026-12-16; the up-front refusal of B-01 and the remaining edge-case proofs came with the wave 1 lane. |
| 4i, merged | Detector contract without new detectors: several hypotheses per value and column, named features and counter-evidence, summed log2 weights with a versioned definition. Migrate ISBN, ISSN, and DOI; a header plus one checksum is no longer "likely". |
| 4j, merged | Key and relation discovery at scale: one value-grouping pass with disk spill, results marked incomplete instead of refused, composite keys beyond two columns. Measure 100k and 1M rows and 100 tables. |
| 4k, merged | Read-only executable recipe: versioned source description (members, columns, nulls, keys, foreign keys) plus a separate BIBFRAME mapping, identical in CLI and Staff. One header thesaurus. Requires 4i. |
| 4l, merged | Narrow write slice: one profile-less tabular source, Work and Instance with title and identifiers, recipe, native preview, writer confirmation, and re-import without duplicates through the existing executor and matching. Requires 0, 4i, and 4k. |
| 4m, merged | Permanent home for unprojected ("preserve") data and import lineage, with retention per batch kind. Requires 4l. |
| 4n, merged | Widen: Items and 1:N, then N:N and authorities by role, then patrons behind the permission boundary. |
| 4o, merged | More detectors under the 4i contract, ISMN first. |
| ADR 0022 (before 4p), merged | ADR 0022 (orphan references as graded evidence, option C): contract, `candidate_with_orphans` in key discovery, the proposal list and per-band scoring. The holdout engine freeze moves to its merge. Writer step merged after it: a recipe reference confirmed with `"orphans": "leave_out"` is offerable within the 5% review band; orphan link rows are left out, orphan Item rows are never written, and both are listed in the write review (key engine unchanged). |
| 4p | Holdout evaluation as the phase 4 exit: freeze engine and thresholds, then import a data family no agent has seen, with every profile disabled, after approval. |
| 5a to 5c, merged | [ADR 0036](../adr/0036-import-step-5-review-and-binary-sources.md), merged by 2026-12-25: choosing among ambiguous references, column diagnosis with declared cleaning, and the PostgreSQL custom archive, version 1.16. |
| 5d | Biblioteca Fácil: its backup is read as a dump of tables since 2026-12-31 ([specification](../specs/catalog/universal-import-v4.md#biblioteca-fácil-backup-5d)), and its [recipe comes ready](../specs/catalog/import-recipe.md#tables-elzevir-knows). |
| 5e | ISIS, proven on two public sample bases (2027-01-01). PHL stays blocked: no reader until there is a sample without personal data and its number of records. |
| 6a, merged | The tables of a database dump as the source of a recipe, without a script outside the product. Four deliveries, 6a.1 to 6a.4, under [ADR 0047](../adr/0047-tables-of-a-dump-as-recipe-members.md) (Paulo, 2026-12-25). |
| 6b, done | Scale: rehearsal, writing, resuming and undoing measured at 1,000, 100,000 and 1,000,000 rows, and what is slow corrected. Includes the desk's wait during an import, about 0.9 s at the 95th percentile against a budget of 50 ms ([T-MED-01](../performance/t-med-01-writer-queue.md)), now 44 ms. [Measurements](../evidence/import-v4/scale/README.md). |
| 6c, done | Operation: full disk, a stop in the middle and a restored backup, tested, and a [guide](../import-from-another-system.md). Removal of idle batches and undoing an import of records already exist. |
| 6d | Authorized pilot with one library's copy, on Paulo's machine or the oracle VM, with reports free of personal data. Paulo names the library and gets its authorization. Exit N4. |
| 6e | Optional AI that proposes a reviewable recipe from column names and counts. Decided after the pilot. |

Paulo approved the split of step 6 into 6a to 6e, in this order, on 2026-12-25. Confirming a whole import at once, beside page by page, is [ADR 0048](../adr/0048-confirming-a-whole-recipe-import.md), which he approved on the same day, in four deliveries, all done: rows of the source compared with each other, one review of everything, and one confirmation, written in parts of 64 titles, on the command line and in Staff.

### Evolution roadmap (v7.5 audit)

> Status: **approved** by Paulo on 2026-12-19, with every decision of the v7.5 audit: D1 to D10 (Pass 1), E1 to E10 (Pass 2), F-01 to F-17 (Pass 3) and G-01 to G-09 (Pass 4). Basis: four audit passes over revision `4c70676093de`, run from the prompt in `tools/review-v75/`. The audit reports are written in Portuguese and stay outside the repository, beside the checkout (`../elzevir-relatorios/`, Pass 4 in `passe-4/`). They hold the full card of each item (origin, design, acceptance proof) and the traceability matrix. This section is the source of truth for order, scope, and milestones.

After Phases 0 to 11, the audit found that much of what Elzevir can do is not reachable from the interface, that some controls promise what they do not do, and that the desk loses barcode scans. Pass 3 designed the answer in 183 proposals, and Pass 4 ordered them into **169 cards**: 129 product cards and 40 cross-cutting ones. Every proposal, every audit finding and every decision has a card.

These **evolution waves** have their own numbering, as the import track has. They are not the interface "Wave 1" and "Wave 2" of Phase 2 and of the [interaction specification](../UI_BIBFRAME_INTERACTION_SPEC.md); item identifiers start with `W<n>-`.

#### Standing product directives (Paulo, 2026-12-19)

- **About 95% of Koha's functional richness is a guiding ambition** of breadth and library-science depth, in the domains within scope. It is a direction, not a coverage percentage to report. The target recorded with Phase 6 (70% to 80% of the useful functional base) stays as the record of that approval.
- **Judge each feature case by case.** Keep its richness of rules, settings, exceptions and operational possibilities. Adapt and improve where Elzevir has a better answer, and surpass Koha where possible.
- **Every relevant functional reduction needs a concrete technical or library-science reason**, stated in the specification and in the pull request. No impoverishment disguised as simplification or consolidation.
- **SQLite stays the official engine.** Avoid coupling that is not needed and would hinder a possible later move to Turso. That move is not started.
- **Three identity concepts are not negotiable** and are raised, never replaced: the multifunction top bar, the patron card as the service center, and BIBFRAME block cataloging joined by connecting lines.
- **Interaction patterns guide every wave from the first one.** There is no finishing wave: the former wave 5 was dissolved (F-16), and what remained of it is the conformance track (`T-CONF-01`). The number 5 stays unused.

#### How the roadmap works

1. **An item is a vertical slice** under the seven implementation rules of `CLAUDE.md`. Starting with `T-DOC-01`, the slice also includes entry through a hub, the history of the entity, a configuration surface when there is a choice, refusals explained with their source, and glossary terms (F-02).
2. **"Before code" comes first.** Each item lists the document pull requests, ADRs and measures that must be approved and on `main` before it starts. A decision Paulo approved is not yet a change in the repository: it reaches it through the `T-DOC` or `T-ADR` item below.
3. **Each item declares its exit class.** N1: capability identified in code. N2: behavior proven by execution. N3: parity shown against the Koha oracle. N4: a complete journey validated by a person. No item closes at N1. Interface items stay "awaiting N4" until the validation session of their wave.
4. **The acceptance proof is the inverted probe** wherever an audit probe proved the failure: the test that passes today while the failure exists passes afterward proving the fix.
5. **Each item first rechecks its finding on the `main` of the day.** The audit analyzed `4c70676093de`, and `main` has moved since.
6. **The oracle rule of `CLAUDE.md` has no exception here.** When a parity step needs the oracle and it is off, stop, report and pause.
7. **Wave 1 is detailed below item by item.** Every later wave is detailed here, in a pull request Paulo approves, before its first item starts (the seven rules, Koha migration, pull request slices, hot files and reversal of each card).
8. **No average of coverage makes up for a critical failure.** This holds for the exit of each wave and for every milestone.

Order criteria, in this priority: (1) a failure that exposes data or denies what exists comes first; (2) a scan lost at the desk is a failure, not an improvement; (3) connect what is ready before building what is missing; (4) a component comes before what uses it; (5) one mechanism serves several deliveries; (6) money and patron blocks come before other options (D2); (7) hot files go in a chain, the rest in parallel; (8) each item is a vertical slice; (9) each item declares its exit class and answers the ten interaction questions.

#### Order

| Order | Stage | Subject | Cards | Milestone |
|---|---|---|---|---|
| 1 | **Evolution wave 1** | Trust, access, and foundations | 28 (26 items; `W1-5` runs in three links) | A1 |
| 2 | **Evolution wave 2** | The complete desk service | 37 | A2 |
| | `W3-01` | What does not come in the switch, said beforehand | 1 (counted in wave 3) | **Beta** |
| | *Pilot cutover* | The pilot library switches from Koha | An operations event, not a card | On a beta |
| 3 | **Evolution wave 3** | The catalog after the migration | 24 | Stable |
| 3, in parallel | **Discharge** | `Q-01` | 1 | Stable |
| 4 | **Enabler R** | Branch networks | 4 | Stable |
| 5 | **Evolution wave 4** | Reports, OPAC, and visible operations | 20 | Stable |
| 6 | **Enabler U** | University libraries | 5 | After stable |
| 7 | **Evolution wave 6** | Items reopened from Block B | 3 | After stable |
| After the roadmap, the frontend review, and optimization | [**Permanent archive**](#permanent-archive-2026-12-24) | Fonds, files, and documents beside the catalog | 7 | After stable |
| When its condition holds | **Conditional** | `X-01` to `X-04` | 4 | Conditional |
| No date | **Horizon** | `H-01` to `H-03` | 3 | Horizon |
| Beside waves 2 to 4 | **Report Studio** | Phases R1 to R4 of the new report engine (ADR 0027) | 29 | A2 for `RS4-01` to `RS4-05`, through `W2-19`; Stable for the rest |
| Beside wave 4 | **Report Studio** | Phases R5 to R8: results that work, institution and delivery, SQL and the Koha switch, qualification | 21 | Stable |
| Around everything | **Cross-cutting work** | Koha reference, preference triage, documents, ADRs, measures, sessions with people, conformance | 40 | Several |

Wave 3 and enabler R both depend only on waves 1 and 2, so their order may swap if the first library after the pilot is a network (F-16, E6). No card of wave 4 depends on a card of enabler R, so the reports and visible operations of wave 4 (groups 4.1 and 4.2) may move ahead of enabler R when no network is waiting (G-04).

#### Evolution wave 1: trust, access, and foundations

What exists becomes reachable, truthful and safe, and the library starts changing its first policy choices on screen, with the same effect at the desk, in the OPAC and in SIP2. The wave creates no new domain capability. Seven groups: **1.0** opening (five cards; only `W1-2` follows another one, `W1-19`, in lane A), **1A.1** independent connections, **1A.2** navigation in a chain, **1B.1** policy mechanism, **1B.2** money and patron blocks, **1B.3** calendar, **1C** operations and import.

| # | Group | Task | Depends on; before code | Exit class | Done when |
|---|---|---|---|---|---|
| `W1-17` | 1.0 | Nothing about a patron stays in the browser | `T-DOC-01` | N2 | Every response with patron data carries `Cache-Control: no-store`, decided at one point of the router by kind of route, and sign-out sends `Clear-Site-Data`. The browser script that shows the patron card through Back after sign-out no longer shows it and runs in `e2e/`. A web test walks every route marked as personal data and checks the header; a new patron route without the mark fails the test. |
| `W1-18` | 1.0 | Staff sign-in protected | `T-DOC-01` | N2 | Counter per account and per source address, with a growing wait in place of a permanent lock. From the sixth wrong password the answer carries the wait, and the right password only enters after it. Refusals are in the audit log. The growing wait is tested with an injected clock. |
| `W1-1` | 1.0 | Public visibility decided by the database | `T-DOC-01` | N2 | A record the staff hid disappears from the public at once on every public path: search, totals, facets, record page, public API, SRU, Z39.50 and OAI-PMH. The Pass 1 visibility probe, inverted, passes with the index pending and with the index up to date. |
| `W1-19` | 1.0 | Focus, empty field, and no shortcut without effect | `T-DOC-01` | N2, awaiting N4 | The focus is always in a field that accepts the next scan, the field empties after every answer, and no advertised shortcut is without effect. The nine-step top bar script runs in `e2e/` with a simulated scanner (the steps that do not depend on decision F-07): no lost scan, no scan glued to the previous one. |
| `W1-2` | 1.0 | No dead link; refusal and not-found pages | `W1-19`; `T-DOC-01` | N2 | No staff entry leads to a missing address and no module with screens shows "coming soon". The entry and permission-refusal probes, inverted: the refusal has the staff frame and names the missing permission; no entry answers 404; a confirmation sent twice answers "already done". |
| `W1-12` | 1A.1 | Electronic resource in the OPAC, with "online access" | `T-DOC-01` | N2 | The public record shows the link to the electronic resource and treats online access as availability. The electronic-locator probe, inverted: the page shows the link, and the "available" filter finds a title that is electronic only. |
| `W1-13` | 1A.1 | A patron who consented sees their own reading history | `W1-17`; `T-DOC-01` | N2 | With consent, the reading history shows in the OPAC account, paginated and with `no-store`. Without consent the route answers as if it did not exist. After consent is withdrawn the list is gone. |
| `W1-3` | 1A.1 | The switch report says what will have no effect | `T-DOC-01` | N2 | The switch report separates, preference by preference and rule by rule, what was applied, what was stored without effect and what was not brought, with the reason. With a fictional set that covers the three lists, the report covers every non-default preference. |
| `W1-4` | 1A.1 | Honest rules screen | `T-DOC-01` | N2 | The circulation rules screen shows 45 rule kinds: 38 with effect and 7 marked "stored, no effect yet"; the 12 kinds of deferred modules are hidden (38 + 7 + 12 = 57). Migrated values are kept (D3). The Pass 2 test of rule kinds without effect still passes. |
| `W1-14` | 1A.1 | "Why?" on checkout and renewal refusals | `T-DOC-01` | N2 | Every checkout and renewal refusal states the fact, the value, the source of the rule and the next step, in both languages. First form with the existing `explain_rule`; final form after `W1-8a`, with the source stored by the command. |
| `W1-16` | 1A.1 | Holds awaiting pickup as a work list | `T-DOC-01` | N2 | The "awaiting pickup" count of the home page opens a work list in three groups: last day today, waiting, and expired to be pulled. The groups add up to the count. The list opens only with the holds permission, and opening it is audited. |
| `W1-20` | 1A.1 | Finding the patron | `T-DOC-01` | N2 | Scanning a card number or an ID number costs the same with one thousand or one hundred thousand patrons: indexed equalities first, substring search after. The measure kept as a bench stays under 5 ms at the three sizes. With 120 matches the list says 120 and the 51st is reachable. |
| `W1-22` | 1A.1 | Registration at the desk | `W1-19`; `T-DOC-01` | N2 | Saving a new patron opens the patron card with the focus on checkout. An installation without a patron category leads to creating one without losing what was typed. The form warns about a possible duplicate before saving. Script in `e2e/` from registration to the first checkout. |
| `W1-5a` | 1A.2 | Single screen registry and `check-entries` | `W1-2`; `T-DOC-01`, `T-DOC-03` | N2 | One registry declares every staff screen: route, home, permission, name in both languages, search words, shortcut and return. `cargo xtask check-entries` joins `cargo xtask ci` and fails on an orphan screen. The entry probe, inverted: every screen is reachable from navigation. A snapshot shows that no approved address changes. |
| `W1-5b` | 1A.2 | Module pages | `W1-5a`; `T-MED-02` | N2, awaiting N4 | Every hub has a page with the same anatomy, generated from the registry; Serials and Acquisitions gain theirs. Every screen is at most two steps from its module page. Each pending count equals the list it opens and carries no patron name. |
| `W1-5c` | 1A.2 | The ten hubs, the names, and the "Go to" palette | `W1-5b`; `T-DOC-04` | N2, awaiting N4 | Navigation has the ten approved hubs, the "Tools" hub is dissolved (F-04), the approved names are in place (D4, F-09) and no "coming soon" marker remains (F-06). `check-entries` and the new `check-terms` pass in both languages. The "Go to" palette finds any screen by name or search word. |
| `W1-6` | 1A.2 | Renewal by barcode from the top bar | `W1-5a`; `T-DOC-01` | N3 for the rules (existing scenario); N2 for the bar; awaiting N4 | The Renewal scope of the top bar renews by item barcode through the existing renewal service, with no new rule (D5). Its refusals equal those of the patron card for the same loan, case by case. The recorded renewal scenario passes without re-recording. |
| `W1-7` | 1A.2 | Authorities from the top bar | `W1-5b`; `T-DOC-01` | N2 | The Authorities scope of the top bar searches by the start of the name and of a variant form, with a list that the keyboard can walk. |
| `W1-21` | 1A.2 | Keyboard of the blocks and the item grid | `W1-5a`; `T-DOC-01` | N2, awaiting N4 | In block cataloging the arrows reach the items, the advertised shortcuts do what the help says, and the item grid accepts values for the whole batch and states why a cell was refused. The block keyboard script runs in `e2e/`; six items take fewer keystrokes than the 35 measured in the audit. |
| `W1-8a` | 1B.1 | Choice registry, single policy resolution, and the first choice: `ReturnBeforeExpiry` | `T-ADR-01`, `T-E8`, `T-DOC-01` | N3 | A choice registry with generated code; one policy resolution that desk, OPAC, API, SIP2 and the periodic run all ask, each value carrying its source; a typed `circulation_settings` row; a screen with impact preview, history and reversal. Scenario recorded on the oracle with `ReturnBeforeExpiry` at both values, after `T-E8`. The existing circulation scenarios and `koha-*` proofs pass without re-recording. A test walks the channels with a non-default value and all decide the same. |
| `W1-15` | 1B.1 | Per-entity audit reader | `T-DOC-01` | N2 | The audit log is read on every entity (patron, item, checkout, hold, account line, authority, subscription, vendor, order, fund, staff account, profile, rule, policy choice). An exhaustive test fails when a command kind does not declare the entities it touches. An anonymized patron appears by name in no reading. |
| `W1-9` | 1B.1 | Report branches per account, from the screen | `W1-15`; `T-DOC-01` | N2 | Granting and revoking report branches is done from the screen, explained and audited (D9). An account without the grant does not see the report of that branch. First item of Phase 12. |
| `W1-8b` | 1B.2 | Debt ceilings | `W1-8a`; `T-E8` | N3 | The library chooses on screen the debt from which a patron may not check out, renew or place a hold, and the fine cap (Koha: `noissuescharge`, `FineNoRenewals`, `maxoutstanding`, `MaxFine`). Oracle at both values of each ceiling. The desk refuses with the new source after a change. |
| `W1-8c` | 1B.2 | Block matrix, with the desk override permission | `W1-8b`, `W1-15`; `T-E8` | N3 for the rules; N2 for the permission | Desk confirmations and blocks become rows of one matrix (blocks, requires override, asks for confirmation, only warns), with a desk override permission apart from ordinary circulation, a mandatory reason and an audit entry (E5). The four combinations of `AllowFineOverride` and `AllFinesNeedOverride` give on the oracle the same eight decisions; `OverduesBlockRenewing` at its three values. The server refuses an override from an account without the permission. |
| `W1-8d` | 1B.3 | "Closed days count" as one question | `W1-8c`; `T-E8` | N3 | Four preferences become one question with boxes (Koha: `finesCalendar`, `SuspensionsCalendar`, `OverdueNoticeCalendar`, `ChargeFinesOnClosedDays`), with `FinesIncludeGracePeriod` and `CumulativeRestrictionPeriods` beside it. The 16 combinations of the question pass against the oracle, and both values of the two neighbors. |
| `W1-10` | 1C | A `mysqldump` file with default session lines enters without manual editing | `T-DOC-01`, import step 0 | N2 | The structural inventory reads the default `mysqldump` session lines it refuses today, and the counts per table match the answer key. The existing import tests still pass. Needs step 0 of the import track first. |
| `W1-10-E` | 1C | Study: orphan references as graded evidence | `W1-10` | N2 (study); the decision is Paulo's | A study, not code: the text of an ADR (orphan references as graded evidence, always for human review), with alternatives and thresholds fixed before the new data family is seen, and the protocol of a blind evaluation with the answer key kept apart (D6). |
| `W1-11` | 1C | Recovery rehearsal; restore reports the previous copy | `T-DOC-01` | N2, on Paulo's machine | The journey "back up, lose, restore, serve again" is rehearsed as a native service on Paulo's machine, with measured times. Restore tells the operator that the previous copy of the database exists and where it is; removing it requires confirmation and is audited (D8). |

Six of the nine reusable components of the design are born here: the screen registry (`W1-5a`), the per-entity audit reader (`W1-15`), the single policy resolution and the choice registry (`W1-8a`), the reading ports between domains (`W1-5b`) and the glossary as data (`W1-5c`). The "operate by barcode" field starts with its rules in `W1-19` and gets its complete form in wave 2.

**Lanes.** Cards of one lane go in sequence because they touch the same files; lanes run in parallel. Start with three lanes and grow to five when integration allows (G-08). Only lane B creates database migrations, and never two at a time.

| Lane | Subject | Cards, in order |
|---|---|---|
| A | Top bar, navigation, and keyboard | `W1-19`, `W1-2`, `W1-5a`, `W1-5b`, `W1-5c`, `W1-6`, `W1-7`, `W1-21` |
| B | Policy, store, and audit | `W1-18`, `W1-15`, `W1-9`; `T-E8`, then `W1-8a`, `W1-8b`, `W1-8c`, `W1-8d` |
| C | OPAC and the patron boundary | `W1-17`, `W1-1`, `W1-12`, `W1-13` |
| D | Desk and patrons | `W1-20`, `W1-22`, `W1-16`, `W1-4`, `W1-14`, `W1-3` |
| E | Operations and import | `W1-10`, `W1-10-E`, `W1-11` |

Start: `T-DOC-01` and `T-DOC-10` first; then, in parallel, `T-E8`, step 0 of the import track and the five cards of group 1.0. `W1-8a` begins with its two slices that record nothing on the oracle and records its scenario only after `T-E8`.

Left for later on purpose, so that no session widens an item: the first scan in the top bar already executing (`W2-01`), patron search by rare name with a text index (`W2-08`), batch renewal (`W2-17`), the seven legitimate rule kinds gaining effect (`W2-20`, `W2-22`, `W2-33`), batch work on the holds list (`W2-22`), the complete OPAC account (`W2-26`), the remaining choice groups (`W2-28`), record merging (`W3-04`) and the health screen (`W4-05`).

Done when: milestone A1 below.

#### Evolution wave 2: the complete desk service

The whole working day of the pilot library. The top bar operates in place, with the first scan already executing (F-07) and the active branch of the session. The patron card becomes the service center, in three zones, with sections, keyboard and the service in progress (F-05). Groups: **2.1** base, **2.2** what the desk still lacks, **2.3** rules, patrons and notices, **2.4** closing, **2.P** preparations for university libraries.

| # | Group | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|---|
| `W2-01` | 2.1 | The top bar operates in place, with a result strip | `W1-19`, `W1-6` | `T-DOC-05` | N2, awaiting N4 |
| `W2-02` | 2.1 | Active branch of the session and context always visible | `W2-01`, `W1-5b`, `W1-15` | `T-DOC-05` | N2 |
| `W2-03` | 2.1 | The patron card in three zones, with the Status list | `W1-8c`, `W1-14` | `T-MED-03` | N2, awaiting N4 |
| `W2-04` | 2.1 | Card sections, keyboard, and what the connecting lines say | `W2-03`, `W1-15` | — | N2, awaiting N4 |
| `W2-05` | 2.1 | Service in progress and return to context | `W2-03`, `W1-17` | `T-DOC-06` | N2, awaiting N4 |
| `W2-06` | 2.1 | Permissions by verb, domain, and reach | `W1-8c` | `T-DOC-07` | N2 |
| `W2-07` | 2.1 | Operations that can repeat without harm | `W1-2` | — | N2 |
| `W2-08` | 2.1 | Patron search by name, with its own text index | `W1-20` | — | N2 |
| `W2-09` | 2.1 | Personal data marked at the source; projections declared by the owner | `W1-17`, `W1-5a` | `T-DOC-13` | N2 |
| `W2-10` | 2.1 | Navigation that follows the work | `W2-01`, `W1-5c` | — | N2 |
| `W2-11` | 2.2 | Manual patron restriction | `W2-03`, `W2-06` | — | N2 |
| `W2-12` | 2.2 | The account always present, with manual charges and credits | `W2-06`, `W2-04` | `T-E8` | N3 for the balance; N2 for the permissions |
| `W2-13` | 2.2 | Receiving payment, with the payment type | `W2-12`, `W2-07` | `T-DOC-08` | N2 |
| `W2-14` | 2.2 | Check-in with a stated date, and the book drop | `W2-02`, `W2-01` | `T-E8` | N3 |
| `W2-15` | 2.2 | What check-in finds, said on the same line | `W2-14` | — | N2 |
| `W2-16` | 2.2 | The due date shows beforehand, and can be chosen | `W1-8c`, `W2-04` | `T-E8` | N3 |
| `W2-17` | 2.2 | Renewing in batch and with override; the same refusals on every surface | `W2-04`, `W1-6`, `W1-8c` | — | N2 (the rules already have a recorded scenario) |
| `W2-18` | 2.2 | Several barcodes at once | `W2-01`, `W2-07` | — | N2 |
| `W2-19` | 2.2 | Overdue items with the patron, behind a permission; account and hold projections | `W2-09`, `W2-06`, `W1-9` | — | N2 |
| `W2-20` | 2.3 | Holding what is on the shelf and the right volume; rules that start to decide | `W1-4`, `W1-8a` | `T-E8` | N3 |
| `W2-21` | 2.3 | The queue of a title, visible and adjustable | `W2-04`, `W2-06` | — | N2 |
| `W2-22` | 2.3 | Holds: reminder, cancellation request, slips, and batch work | `W1-16`, `W2-01`, `W2-20` | `T-E8` | N3 for the cancellation request; N2 for the rest |
| `W2-23` | 2.3 | Working with many patrons | `W2-06` | `T-MED-01` | N2 |
| `W2-24` | 2.3 | Enrollment cycle, entries waiting for staff, messages, and the library's own form | `W1-8a`, `W1-5b` | — | N2 |
| `W2-25` | 2.3 | Notice center, missing notices, and texts | `W1-5b`, `W1-15` | — | N2 |
| `W2-26` | 2.3 | The complete OPAC account and the "Privacy" page | `W1-13`, `W1-15`, `W2-09` | — | N2 |
| `W2-27` | 2.3 | Deleting and anonymizing | `W2-06` | — | N2 |
| `W2-28` | 2.3 | The remaining choice groups and the remaining rows of the matrix | `W1-8d`, `W2-11` | `T-E8` | N3 where there is parity; N2 elsewhere |
| `W2-29` | 2.3 | In-house use, age, and the previous-checkout check | `W2-28` | — | N2 |
| `W2-30` | 2.3 | SIP2: "renew all" and the restriction reflected | `W2-11`, `W2-17` | `T-E8` | N3 |
| `W2-31` | 2.3 | The see reference reaches the public | `W1-7` | — | N2 |
| `W2-32` | 2.3 | The suspension explained | `W1-14`, `W1-8d` | — | N2 |
| `W2-33` | 2.4 | Fees as policy | `W2-12`, `W2-20` | `T-ADR-03`, `T-E8` | N3 |
| `W2-34` | 2.4 | What went out in this service, and undoing a mistake | `W2-03` | `T-ADR-04` | N2, with a recorded deviation |
| `W2-35` | 2.4 | On-the-spot authorization by a supervisor | `W1-8c`, `W1-18` | — | N2 |
| `W2-36` | 2.P | Identity port | `W1-18` | — | N2 |
| `W2-37` | 2.P | Opening hours in the calendar and the patron's external identifier | `W1-8d` | — | N2 |

**Opening of the wave (2026-12-20).** The cards below were completed at the level of wave 1 (the seven rules, Koha migration, interaction questions, pull request slices, hot files, reversal and lane), rechecked against `main` at `51eb0f4`, and their document pull requests written (`T-DOC-05` to `T-DOC-08`, [ADR 0023](../adr/0023-fees-as-circulation-policy.md) for `T-ADR-03`, [ADR 0024](../adr/0024-undoing-a-checkout.md) for `T-ADR-04`, both accepted by Paulo on 2026-12-20: fees as rule kinds of the matrix, and undo within the same service by the account that lent or one with the desk exception). The opening was made **before wave 1 closed**, so step 1 of the opening (the wave 1 exit report and the `T-N4-1` session) is still to come: the cards are rechecked when the exit report exists, and any change goes to Paulo. No product card of wave 2 starts before Paulo approves this section. The full card of each item, rule by rule, is in Pass 4, document 31, outside the repository.

Done when, card by card (the acceptance proof):

| # | Done when |
|---|---|
| `W2-01` | The nine-step top bar script of Pass 3 runs whole in `e2e/`: each barcode gives exactly one operation, after each answer the focus is in an empty field, no page outside the patron record's route contains patron data, each operation stores the account and the branch in the audit log, and steps 1 to 6 also pass without scripts. |
| `W2-02` | No desk screen asks for the branch; changing the active branch changes the pending counts and is audited; the audit entry of each operation keeps its branch. Web test with two fictional branches. |
| `W2-03` | The Pass 3 card script passes in the zone steps. A property test shows that the Status list and the server's checkout decision never disagree for the same situation. |
| `W2-04` | The Pass 3 card script runs whole in `e2e/`; the keystrokes from the checkout field to the first "Renew" are fewer than the 10 measured today. Function keys are fixed only after `T-N4-2`. |
| `W2-05` | The five privacy conditions of the interaction specification (§24.4, item 5) pass, each with its own test; the pointer goes away on sign-out, on session expiry and on changing patron. |
| `W2-06` | After the migration no profile loses a capability: a test compares, profile by profile, the routes allowed before and after. The registry's access test is the one the route applies (`check-entries`). Every grant and revocation shows in the History. |
| `W2-07` | The same payment sent twice gives one account line and shows the receipt of the first; reloading the page after an operation does not repeat it; a repeated checkout or check-in answers "already done". |
| `W2-08` | The "name only one patron has" line of `p3_measure_staff_pages` stops growing with the database; after anonymizing, the name is not found. |
| `W2-09` | A test checks that every table with columns marked personal is covered by anonymization and by the patron's own export; no page outside the marked routes contains a name, ID number or card number (the boundary probe, extended to every staff route). |
| `W2-10` | `check-entries` passes with personalized shortcuts (no collision with reserved ones); a script per hub. |
| `W2-11` | The restriction blocks checkout, renewal and holds as the block matrix says; "Why?" shows type, author and date; the History keeps placing and lifting; a recorded scenario against the oracle. |
| `W2-12` | Charging, discounting, receiving and refunding a manual debit leaves the balance at zero and five History lines; an account that only receives cannot discount, even with a hand-made form. Scenario on the oracle for the resulting balance. |
| `W2-13` | The report of payments received by payment type adds up to the account lines; the matching field of SIP2 message `37` is filled. |
| `W2-14` | Recorded scenario for both modes, with and without `CalculateFinesOnBackdate`, and for a stated date on a closed day; the strip shows the mode in every result while it is on; the History keeps who used it. |
| `W2-15` | A script with one Item for each situation: one line per check-in, with the Item's destination and the next step. |
| `W2-16` | Recorded scenario with a chosen due date; the chosen date disappears on changing patron; without the permission, the server refuses a date beyond the ceiling even with a hand-made form. |
| `W2-17` | A test compares the four surfaces (bar, card, OPAC, SIP2) for the same loan. "Renew all" with 5 loans, 2 of them blocked, renews 3 and explains 2. |
| `W2-18` | 30 pasted barcodes give 30 result lines, in order; refusals do not stop the following ones; sending the list again lends nothing twice. |
| `W2-19` | Without the permission the overdue report has no patron data; with it, opening the report is in the History. Projection totals match their source tables. |
| `W2-20` | The six `opacitemholds` cases and the three `onshelfholds` cases decide differently, with recorded scenarios; one scenario for the loan period shortened by a queue; the probe `p2_rule_kinds_without_effect`, inverted, for each rule given effect. |
| `W2-21` | Moving the second hold to first swaps the positions on both records and at the next check-in; without the permission the queue is read-only; the purchase suggestion cites the title and the queue. |
| `W2-22` | Collecting by barcode empties the third group without the mouse; each reading says the Item's destination; recorded scenario for the cancellation request. |
| `W2-23` | Changing the expiry of 400 patrons shows beforehand how many change and how many were already right, writes 400 History lines with one batch identifier, and can be reverted by batch; measured with 20,000 patrons while the desk operates (`T-MED-01` budget). |
| `W2-24` | A patron whose enrollment is about to expire gets the notice within the policy's period (injected clock); the count of self-registrations on the Patrons page equals the list; a required field left empty is refused by the server. |
| `W2-25` | A notice that failed shows as failed, with its reason, and can be sent again; the card's "Notices sent" section shows the patron's own. |
| `W2-26` | The patron downloads their own data and the file equals the one the staff would download; "What we keep" changes when the policy changes, without editing text; an erasure request becomes a row of the Patrons work list. |
| `W2-27` | A record with any movement does not offer deletion and the server refuses it; after anonymizing, no table, index, History, report or export returns the name. |
| `W2-28` | For each choice whose effect is "decides", two values give different results in a test; each choice of a parity area matches the oracle at both values; with a non-default value, desk, OPAC, API and SIP2 decide the same. |
| `W2-29` | Each of the three choices (in-house use against the limits, the Work's intended audience, the previous-checkout warning) changes the desk's answer in a test; the previous-checkout warning appears only for a patron who consented. |
| `W2-30` | Scenario re-recorded against the oracle for message `65`; its refusals equal those of `W2-17`. |
| `W2-31` | A browser script with a fictional authority of two variant forms: the three forms bring the same set and both variants show the notice. |
| `W2-32` | The explanation of a suspension cites the rule and the source stored with the command. |
| `W2-33` | Recorded scenario for each fee; SIP2 carries the amount; the rules screen no longer marks the three Koha kinds; `DEV-0005` is closed. |
| `W2-34` | After undoing, the Item, the hold queue and the circulation report are as before the checkout, and the History shows "lent" and "undone"; the deviation is in `docs/known-deviations.md`. |
| `W2-35` | The authorization holds for one operation only; the supervisor's password goes through the sign-in limit of `W1-18`; the History shows both accounts. |
| `W2-36` | The existing sign-in tests pass unchanged. |
| `W2-37` | The migration has a tested rewind; the calendar scenarios pass without re-recording. |

Koha migration, pull request slices and lane, card by card. Only lane B creates migrations, one at a time; a card of another lane that needs a small migration (`W2-10`, `W2-22`, `W2-23`, `W2-37`) puts that slice in lane B's queue.

| # | Koha migration | Pull requests | Lane |
|---|---|---|---|
| `W2-01` | None | 3: the bar's `POST` and the no-script answer; the strip; the script and the boundary probe | A |
| `W2-02` | None | 2: active branch in the session and header; desks stop asking | A |
| `W2-03` | None | 3: the Status reading and its property test; the three zones; the script | D |
| `W2-04` | None | 3: sections and keyboard; state on the connecting lines; script and keystroke count | D |
| `W2-05` | None | 3: pointer, button and `Alt+U`; checkout from the catalog; general return rules | D |
| `W2-06` | The new permissions from Koha's sub-permissions; the switch report names the profiles that got irreversible ones | 4: enum, no-loss migration and route test; commands and pages; reach by branch; switch with oracle proof | B |
| `W2-07` | None | 2: payment submission identifier (migration); repeated checkout and check-in, redirect after submit | B |
| `W2-08` | None (index filled from existing patrons) | 2: migration, index and writer; search through the index, with the measure | B |
| `W2-09` | None | 3: declaration and coverage test; route mark in the registry and extended probe; projections per domain | C |
| `W2-10` | None | 2: "New" and scope by hub; personalization | A |
| `W2-11` | Koha `MANUAL` restrictions arrive as manual restrictions with their comment (today they arrive as suspensions) | 3: migration, command and History; card and Status; switch and scenario | B |
| `W2-12` | Nothing new: manual lines already arrive | 3: manual debit and credit; discount and refund; balance scenario | B |
| `W2-13` | Koha's `payment_type` and its `PAYMENT_TYPE` values | 2: migration, list and field; report and SIP2 | B |
| `W2-14` | `SpecifyReturnDate`, `CalculateFinesOnBackdate` through the preference triage | 2: stated date in the command, with scenario; modes at the desk and in the bar | A |
| `W2-15` | None | 1 | A |
| `W2-16` | `SpecifyDueDate` through the preference triage | 2: due date preview; chosen date, with scenario | D |
| `W2-17` | None | 2: renew all and selection; override and the four-surface comparison | D |
| `W2-18` | None | 1 | A |
| `W2-19` | None | 2: overdue items with the patron; account and hold projections | E |
| `W2-20` | Values already kept (D3); the switch report stops listing them as without effect | 3: `onshelfholds`; `opacitemholds`; `decreaseloanholds` and its four choices | R |
| `W2-21` | None | 2: screen and command; purchase suggestion | R |
| `W2-22` | Pending cancellation requests | 4: notify again, extend, batch; collect by barcode; cancellation request (migration, scenario); reminder, notice and slips | R |
| `W2-23` | None | 2: the batch component with preview and reversal (migration); the four fields | L |
| `W2-24` | `BorrowerMandatoryField`, `BorrowerUnwantedField`; patron messages as desk notes | 4: enrollment cycle; work list (extends `/equipe/leitores/alteracoes`); desk notes; the library's form | L |
| `W2-25` | Notice texts already arrive | 3: the center; missing notices; texts with preview | C |
| `W2-26` | None | 3: password; Privacy page and export; requests and the reading-history work `W1-13` left | C |
| `W2-27` | None | 1 | L |
| `W2-28` | The preferences of each group, through the `W1-3` report | One per group, in the order of Pass 3 (document 20, section 9) | B |
| `W2-29` | The three preferences through the triage | One per choice | D |
| `W2-30` | None | 1 | P |
| `W2-31` | None | 1 | C |
| `W2-32` | Migrated suspensions say they came from Koha | 1 | D |
| `W2-33` | Koha rental charges become `rental_fee` rules of the policy the switch already makes from each item type | 3: hold and expired-hold fees; rental and discount; SIP2 | B |
| `W2-34` | None | 2: command and store; list and button on the card | D |
| `W2-35` | None | 1 | B |
| `W2-36` | None | 1 | U |
| `W2-37` | Opening hours: `library_hours`, by branch and weekday; external identifier from an additional field chosen at the switch | 1 (lane B's queue) | U |

Reversal: each card reverts by reverting its pull requests, and a migration by its rewind; what a reverted card leaves is stated in its full card. Two exceptions are irreversible for data already written and say so beforehand: deleting a patron (`W2-27`, behind a confirmation) and undoing a checkout (`W2-34`, which keeps only the audit entry).

**Lanes.** Start with lanes A, B and D (group 2.1) and grow as integration allows (G-08).

| Lane | Subject | Cards, in order | Hot files |
|---|---|---|---|
| A | Top bar and check-in | `W2-01`, `W2-02`, `W2-18`, `W2-14`, `W2-15`, `W2-10` | The bar and its template, `elzevir-staff.js`, `elzevir.css`, `main.ftl` (bar and check-in blocks), scopes in `staff-screens.json`, the staff session |
| B | Permissions, account, policy, and store | `W2-06`, `W2-07`, `W2-08`; `W2-11`, `W2-12`, `W2-13`; `W2-28`; `W2-33`, `W2-35` | `MIGRATIONS` and `*_VERSION` in `schema.rs`, `digest.rs`, `tests/data/rewind_*.sql`, `Permission` and `WriteCommand::permission`, `policy-choices.json` |
| C | Patron boundary and OPAC | `W2-09`, `W2-26`, `W2-25`, `W2-31` | `no-store` in `security.rs`, the patron export, the `/conta` routes, the personal-data declaration |
| D | The patron card | `W2-03`, `W2-04`, `W2-05`, `W2-16`, `W2-17`, `W2-29`, `W2-32`, `W2-34` | `staff_patron.html`, `circulation.rs`, `elzevir.css` and `main.ftl` (card blocks) |
| R | Holds | `W2-20`, `W2-21`, `W2-22` | `hold.rs` (domain), `holds.rs` and `waiting_holds.rs` (store), `rule_effect` |
| L | Many patrons | `W2-23`, `W2-24`, `W2-27` | Patron store, enrollment and detail requests, the patron form |
| E | Reports | `W2-19` | Reports and the report studio |
| P | Protocols | `W2-30` | `elzevir-sip2`, `known-deviations.md` |
| U | Preparations for university libraries | `W2-36`, `W2-37` | Staff and patron sign-in, the calendar |

Cards `W2-11`, `W2-12` and `W2-16` touch the card that lane D owns (the Account section, the Status list, the due date preview): they merge `main` before each push and wait for an open lane D pull request on the card to finish.

**What waits for wave 1 to close.** Once Paulo approves this section, `W2-01`, `W2-07`, `W2-08`, `W2-09` and `W2-36` may start, because what they depend on is on `main` (`T-DOC-05` included, for `W2-01`). The others wait for wave 1 cards: `W2-03`, `W2-06`, `W2-16`, `W2-17` and `W2-35` for `W1-8c`; `W2-02`, `W2-24` and `W2-25` for `W1-5b`; `W2-10` for `W1-5c`; `W2-20` and `W2-24` for `W1-8a`; `W2-28`, `W2-32` and `W2-37` for `W1-8d`; `W2-31` for `W1-7`. The rest follow other wave 2 cards, in lane order.

**What the recheck changed.** No card lost its purpose and no dependency changed. On `main` at `51eb0f4`: the SQLite build has FTS5 (`rusqlite` with `bundled`), so `W2-08` takes the text index (Pass 3 alternative B) with no new dependency; the personal-data mark per route is still in code, although the [LGPD specification](../specs/circulation/lgpd.md) (item 19) expected it to move to the screen registry with `W1-5a`, and `W2-09` takes that move; `W1-13` left deleting, searching and exporting the reading history, and the history of ended holds, to `W2-26`; in-house use and on-site checkout already exist (task 7.8), so `W2-29` keeps the three choices of its proposal and its proof changes accordingly; Koha `MANUAL` restrictions arrive today as suspensions, which `W2-11` corrects; and the desk override permission is created by `W1-8c`, before the permission split of `W2-06`. One finding has no owning card and goes to Paulo: the holds to pull list (`/equipe/circulacao/separar`) has no paging, and takes 473 ms with 5,000 titles to pull at 100,000 open loans (the extended `T-MED-02`, PR 1387), against the list pattern (total, page, sorting, no silent cut); no wave 2 card names it (`W2-22` is the list of holds awaiting pickup). Since PR 1386 (`T-MED-03`) the store runs `PRAGMA optimize` when it opens, so the measures these cards cite are taken again when each card starts.

The queue of a title (`W2-21`) is born here with entry from the patron card and from the Circulation hub; the entry from the catalog block arrives with `W3-08`. Done when: milestone A2 below.

#### Evolution wave 3: the catalog after the migration

What a library needs right after it switches, and block cataloging raised: deleting with a bin, undo, merging, batch changes, undoing an import, the complete keyboard of the blocks, the complete form in Portuguese beside the ontology term, the missing relationships between Works, authorities, quality, inventory, and Serials and Acquisitions with the material in hand. Groups: **3.0** what does not come, **3.1** hygiene, **3.2** blocks and connecting lines, **3.3** relationships, authorities and search, **3.4** quality, **3.5** where the desk touches the catalog, **3.6** Serials and Acquisitions. Groups 3.1 to 3.3 run in parallel, then 3.4 to 3.6.

| # | Group | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|---|
| `W3-01` | 3.0 | What does not come in the switch, said beforehand | `W1-3` | — | N2 |
| `W3-02` | 3.1 | Deleting, with a bin and restoration | `W1-1`, `W1-15` | `T-ADR-05` | N2 |
| `W3-03` | 3.1 | Undo, at three levels | `W3-02` | `T-ADR-05` | N2 |
| `W3-04` | 3.1 | Merging duplicate records | `W3-03` | `T-ADR-05`, `T-MED-01` | N2; N3 for the hold queue |
| `W3-05` | 3.1 | Changing many records at once | `W2-23`, `W3-03` | `T-MED-01` | N2 |
| `W3-06` | 3.1 | Undoing an imported batch | `W3-02`, `W3-05` | `T-MED-01` | N2 |
| `W3-07` | 3.2 | Complete keyboard, with navigable relationships and the role on the connecting line | `W1-21` | — | N2, awaiting N4 |
| `W3-08` | 3.2 | Authority impact preview; the block shows what is not its own | `W3-07`, `W2-21` | — | N2 |
| `W3-09` | 3.2 | The complete form in Portuguese, with the ontology term beside it | `W1-5c` | — | N2, awaiting N4 |
| `W3-10` | 3.2 | The item grid for repetitive work; serial processing | `W1-21`, `W2-01` | — | N2, awaiting N4 |
| `W3-11` | 3.3 | The relationships between Works that are missing | `W3-07` | — | N2 (MARC export is a parity area: round trip) |
| `W3-12` | 3.3 | The authority file leaves the system | — | `T-E8` | N3 |
| `W3-13` | 3.3 | Authority with a network identity, hygiene as routine, and the house vocabulary | `W3-12` | — | N2 |
| `W3-14` | 3.3 | Sorting without the initial article | — | — | N2 |
| `W3-15` | 3.4 | Minimum quality defined by the library, and the cataloger's queue | `W1-5b` | — | N2 |
| `W3-16` | 3.4 | Visibility by rule | `W1-1` | — | N2 |
| `W3-17` | 3.4 | Inventory with the scanner at the shelf; items as a list | `W2-01` | — | N2, awaiting N4 |
| `W3-18` | 3.5 | Barcode that is not in the collection: minimal record at the desk | `W3-15`, `W2-03` | — | N2 |
| `W3-19` | 3.5 | Lost, found, and "I already returned it" | `W3-17`, `W2-12` | — | N2; N3 for the account |
| `W3-20` | 3.6 | "Arrived today": receiving with the issue in hand | `W2-01` | — | N2, awaiting N4 |
| `W3-21` | 3.6 | The subscription as a panel; several subscriptions at once | `W2-23`, `W1-5b` | — | N2 |
| `W3-22` | 3.6 | The order line uses what the catalog already knows; receiving with the book in hand | `W2-01`, `W3-15` | — | N2 |
| `W3-23` | 3.6 | Acquisition without purchase: gift and exchange | `W3-22` | — | N2 |
| `W3-24` | 3.6 | Closing the loop with the requester; the same language in the other modules | `W3-22`, `W3-07` | — | N2 |

**Opening of the wave (2026-12-21).** The cards were completed at the level of the earlier waves (the seven rules, Koha migration, interaction questions, pull request slices, hot files, reversal and lane) and rechecked against `main` at `8e1ad5a`. The one document they needed is [ADR 0026](../adr/0026-undoing-catalog-changes-and-merging-records.md) (`T-ADR-05`), accepted by Paulo on 2026-12-21, before `W3-02` to `W3-06`. The opening was made **before waves 1 and 2 closed**: the wave 1 exit report, the `T-N4-1` session and the end of wave 2 are still to come. The cards are rechecked when they exist, and any change goes to Paulo. **Paulo approved this section on 2026-12-21**, so the cards whose dependencies are on `main` may start. The full card of each item, rule by rule, is in Pass 4, document 32, outside the repository.

**What the approval also accepts.** ADR 0026 keeps a deleted or merged record outside the live tables, with its whole image, where the interaction specification (§7.4, §9 and §10) described a state column on the row. What the person sees and can do is the same. `W3-02` rewrites those sections in its first slice.

Done when, card by card (the acceptance proof):

| # | Done when |
|---|---|
| `W3-01` | The switch rehearsal on the sanitized copy produces the report, and every gap of [gaps.md](../specs/migration/gaps.md) (G1 to G11) appears in it as solved, accepted or pending; the switch refuses to go on without the recorded acceptance of that report. |
| `W3-02` | Deleting and restoring an Instance gives back the same public identifier, the same linked authorities and the same place in the family; OAI-PMH reports it as deleted and then as changed; SRU and Z39.50 stop returning it. A test writes an entity with every property, deletes it, restores it and compares the two. |
| `W3-03` | Undoing writes a new command and the History shows both; the `row_version` rises and the record is reindexed by the effect; a pending edit in another block is kept. |
| `W3-04` | No hold, order, subscription or list points to the absorbed record; the hold queue is in date order; the old address redirects; undoing gives back both records as they were, with their queues. A test reads the schema and fails when a table refers to a record and the merge does not say what it does with it. Measured with 200 Items. |
| `W3-05` | Changing a property in 500 Instances raises the `row_version` of each and can be reverted by the batch number; two concurrent batches on one record end in an explained version conflict. Measured with 500 and 5,000 records (`T-MED-01` budget). |
| `W3-06` | Importing 1,000 records and undoing leaves the counts of the database and the index as before; with one Item on loan, 999 are undone and 1 is listed. |
| `W3-07` | The Pass 3 block script (document 33, section 4) runs whole in `e2e/`; the role shown is the one stored, and a missing role is said to be missing. |
| `W3-08` | The counts of the preview equal what saving changes, for 100 generated authorities with mixed roles; "only this Work" changes no other version; the badges carry no patron name. |
| `W3-09` | The Pass 3 label count, inverted: labels in Portuguese go from 19 of 234 to all those a librarian has reviewed, and the pending ones are listed; every class and property stays in the form. |
| `W3-10` | A script with ten books, five known and five new with a simulated draft source: no mouse, fewer keystrokes per Item than today, and the draft goes through the same approval and matching as the capture. |
| `W3-11` | A serial that changed its name twice shows the whole chain on the three screens; exporting and importing again keeps `780` and `785` byte by byte in an unedited record and by generation in an edited one. |
| `W3-12` | Exporting and importing into an empty library gives the same authorities, variants and links; the comparison with the oracle's export is a recorded scenario. |
| `W3-13` | A "search only" term finds the Work and never shows as a heading or leaves in an export; the hygiene lists equal the counts of the Authorities hub. |
| `W3-14` | A list with titles in Portuguese, English and Spanish sorts as a printed catalog; the MARC round trip keeps the indicator. |
| `W3-15` | Turning a rule on shows how many records miss it before saving; filling the field takes the record off the list with no manual reindexing; no rule hides a field or stops a save. |
| `W3-16` | The probe `p1_j2`, inverted, holds for each new rule, with the index pending and up to date, on every public path. |
| `W3-17` | A range of 200 Items is walked with the scanner only, and ends with the list of the missing ones; a dropped connection loses no reading. |
| `W3-18` | From the refusal to the finished checkout without leaving the patron card; the record is not in the public search; the pending count shows 1 and goes away when the record is completed. |
| `W3-19` | The whole cycle in both outcomes, with the right account in each, against a recorded scenario; the inventory settles the claim when it sees the Item. |
| `W3-20` | Ten covers read in a row, one out of order and one of a title with two subscriptions, without the mouse; the result equals receiving through the subscription screen. |
| `W3-21` | The panel of a subscription shows the same numbers as the Serials work lists; the batch has a preview and a reversal. |
| `W3-22` | An order line made from the ISBN of an absent title creates a record described by the source, through the same approval and matching as the capture, and it reaches the cataloger's list when received. |
| `W3-23` | A gift of 20 books, 15 accepted and 5 refused, gives 15 Items whose source is a gift, one gift agreement, no fund entry and one line in the report of entries. |
| `W3-24` | A suggestion that was accepted, ordered and received notifies its author through the channel they chose, with the hold one gesture away. |

Koha migration, pull request slices and lane, card by card:

| # | Koha migration | Pull requests | Lane |
|---|---|---|---|
| `W3-01` | It is the reading itself: saved SQL reports, preferences with no equivalent, general authorized values, additional fields outside patrons, notice templates, plugins, attachments; counts and names only, never patron values | 2: recheck of the gaps and the readings; the report, its page and the acceptance | M |
| `W3-02` | Koha's deleted records and Items do not come; the `W3-01` report counts them | 4: spec, migration and image; deleting with its preview; the bin and restoring; public addresses and protocols | H |
| `W3-03` | None | 3: Work, Instance and Item; authorities; notice, History and script | H |
| `W3-04` | None | 5: Instance, with undo; Work, Hub and the hold queue scenario; comparison screen and `M`; old addresses; possible duplicates and undoing an authority merge | H |
| `W3-05` | Koha's MARC modification templates do not come; `W3-01` counts them | 3: command and measure; screen with preview; templates and reversal | H |
| `W3-06` | None; the switch itself is undone by its backup | 3: a batch number for every record import; undoing, with the measure; screen | H |
| `W3-07` | None | 3: the list of relationships with `C`; the role on the line; the whole script | K |
| `W3-08` | None | 2: the impact preview; the badges | K |
| `W3-09` | None | 5: mechanism and Work; Instance; Item and Hub; vocabulary values; go to a field | K |
| `W3-10` | None | 3: reason in the cell and pasting from a spreadsheet; serial processing; labels of the batch | G |
| `W3-11` | The records already imported keep their link fields in the source record: one pass, in slices, creates the relationships | 4: `780` and `785`; the other links and UNIMARC; the pass; the three screens | K |
| `W3-12` | None | 3: MARC21, command line and round trip; RDF and screen; oracle scenario | T |
| `W3-13` | None; the identifiers already come | 3: identifiers; search-only term; the list with no linked authority | T |
| `W3-14` | The count comes from the source record, in the migration itself | 2: key, migration and lists; index, reports and export | T |
| `W3-15` | The required fields of Koha's framework are offered as suggested rules, never turned on alone | 4: rules with preview; mark on the block and filter; the cataloger's queue; default values | V |
| `W3-16` | `OpacHiddenItems` is read and offered as rules | 3: the rules and the probe; screen with preview; reading from Koha | V |
| `W3-17` | None; the date last seen already comes | 4: live session; divergences and missing Items; Items as a list; batch actions and export | G |
| `W3-18` | `fast_cataloging` enters the switch's permission table | 2: permission, command and list; the flow on the card | V |
| `W3-19` | Open `return_claims` come; `W3-01` counts the settled ones | 4: scenario and domain; migration and commands; screens; the switch | G |
| `W3-20` | None | 3: reading the ISSN and its add-on; the receiving screen; supplement and "did not come" | S |
| `W3-21` | None | 2: the panel; the batch | S |
| `W3-22` | None | 3: the line from the source; receiving by the book; the cataloger's list | S |
| `W3-23` | None: the source of acquisition is free text in Koha, and a gift is not deduced from it | 3: spec, migration and donor; the entry and its Items; agreement and report | S |
| `W3-24` | None | 3: notices and hold; the lines in Serials; the lines in Acquisitions | S |

Reversal: each card reverts by reverting its pull requests, and a migration by its rewind; what a reverted card leaves is stated in its full card. Two cases say so beforehand: records already merged stay merged and lose their undo and their redirect if `W3-04` is reverted, and what a visibility rule hid shows again if `W3-16` is.

**Lanes.** Start with lanes H, K and T, and grow as integration allows (G-08). The letters differ from those of wave 2, because the two waves may run at the same time.

| Lane | Subject | Cards, in order | Hot files |
|---|---|---|---|
| M | What does not come in the switch | `W3-01` | The switch commands and their migration code, `koha-cutover.md`, `gaps.md` |
| H | Hygiene | `W3-02`, `W3-03`, `W3-04`, `W3-05`, `W3-06` | `MIGRATIONS` and `*_VERSION` in `schema.rs`, `digest.rs`, `tests/data/rewind_*.sql`, `instance_deletion.rs`, `instance_move.rs`, `authority_merge.rs`, the batch component of `W2-23` |
| K | Blocks, connecting lines and relationships | `W3-07`, `W3-11`, `W3-09`, `W3-08` | `elzevir-cords.js`, `elzevir-catalog.js`, `form_sections.rs`, `relations.rs` and `hosts.rs` of the MARC mapping, `main.ftl` (catalog block) |
| T | Authorities and order | `W3-14`, `W3-12`, `W3-13` | The index schema, the authority screens, `elzevir-marc`, the list of initial articles in `call_number.rs` (domain) |
| V | Quality and visibility | `W3-16`, `W3-15`, `W3-18` | The visibility function of `W1-1`, `policy-choices.json`, `pending.rs`, `staff-screens.json` |
| G | Grid, shelf and finding the Item | `W3-10`, `W3-17`, `W3-19` | `items.rs` and the grid in `elzevir-catalog.js`, `inventory.rs`, check-in in the store |
| S | Serials and Acquisitions | `W3-20`, `W3-22`, `W3-21`, `W3-23`, `W3-24` | The serials and acquisitions screens, `order_lines.rs`, the scan classifier |

**One migration at a time, across both waves.** While wave 2 runs, the turn to create a migration is shared with its lane B. These cards create one: `W3-02` to `W3-05`, `W3-13` to `W3-17`, `W3-19` and `W3-23`; perhaps `W3-06` and `W3-18`.

**Beside the work already in progress:**

- **The [call number generator](call-number-roadmap.md)** owns the call number column of the item grid, the shelf order (`CN-11`, `CN-12`) and the labels (`CN-15`, `CN-18`). `W3-10` and `W3-17` use what it delivers and create no second order. The item grid has one open pull request at a time. `W3-14` moves the list of initial articles, which the generator also reads, to one place.
- **The report system** owns the builder, the projections and the export. `W3-17` (Items as a list) and `W3-23` (report of entries) deliver the data and the template.
- **Wave 2.** New permissions follow the verbs of `W2-06`, each with its item. `W3-18` and `W3-19` touch the patron card only while lane D has no open pull request; `W3-04` touches the hold queue after lane R; `W3-13` follows `W2-31`. New screens declare `patron_data` and the permissions as `W2-09` set, and the donor of `W3-23` enters `personal-data.json`.
- **The preference triage (`T-E10`)** decides where `OpacHiddenItems` and the `ClaimReturned` preferences go before `W3-16` and `W3-19` give them effect.

**What waits for waves 1 and 2.** These may start, because what they depend on is on `main`: `W3-01`, `W3-02`, `W3-07`, `W3-09`, `W3-10`, `W3-12`, `W3-14`, `W3-15`, `W3-16`, `W3-17` and `W3-20`. These wait for wave 2: `W3-05`, `W3-06` and `W3-21` for `W2-23`; `W3-08` for `W2-21`; `W3-18` for `W2-03`; `W3-19` for `W2-12`. `W3-04` files its reversal data under the batch number of `W2-23`; if it comes first, it creates the batch record and `W2-23` reuses it. The rest follow other wave 3 cards, in lane order.

**`W3-01` was brought forward.** The Beta requires it before the pilot cutover. It changes no model, creates no migration, and touches only the switch and its page. Its one contact with open work is reading the preference triage. Paulo let it start on 2026-12-21, without waiting for the rest of the wave.

**What the recheck changed.** No card lost its purpose and no dependency changed. On `main` at `8e1ad5a`:

- `W3-04` gains a recorded scenario: the order of the hold queue after a merge (`C4::Reserves::MergeHolds`) is a parity area. Its exit class becomes N2, with N3 for the queue.
- `W3-19` gains a recorded scenario for the account in both outcomes, because fines are a parity area. Its exit class becomes N2, with N3 for the account.
- `W3-06` grows: only imports by recipe record their lineage today, and the ordinary MARC import needs a batch number.
- `W3-10` shrinks: the repeated values of the grid came with `W1-21`.
- `W3-14` has its question answered: the model does not keep the number of characters to skip, so the card needs a migration.
- `W3-11` needs no new table: the typed relationship exists, and the mapping of `780` and `785` does not.

Done when: the 24 cards are on `main` at their exit class and session `T-N4-3` was held.

#### Enabler R: branch networks

What a network needs beyond what the pilot uses (E6). Its first part, the active branch, comes earlier in `W1-9` and `W2-02`.

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `R-02` | Staff reach by branch | `W2-06`, `W2-02` | — | N2 |
| `R-03` | Which branch supplies the rule | `W1-8a`, `W2-28` | `T-E8` | N3 |
| `R-04` | Holds and transit in a network: designation, shipment, and receipt | `R-03`, `W2-22` | `T-ADR-06` | N2 (the hold queue is a parity area: existing scenarios keep passing; designation is a deviation recorded in the ADR) |
| `R-05` | The voice of each branch, coordination, and the network collection | `R-02`, `R-04` | — | N2, awaiting N4 |

**Opening (2026-12-23).** The four cards were completed at the level of the earlier waves and rechecked against `main` at `6897cb3`. The document they needed is [ADR 0033](../adr/0033-which-branch-pulls-a-hold.md) (`T-ADR-06`), accepted by Paulo on 2026-12-23. The opening was made **before the exit reports of waves 1 to 3 and the sessions with people** (`T-N4-1` to `T-N4-3`), which Paulo paused because nobody is available to take part: the cards are rechecked when those exist, and what changes goes to Paulo. **Paulo approved this section on 2026-12-23.**

Done when, card by card (the acceptance proof):

| # | Done when |
|---|---|
| `R-02` | With three fictional branches, an account whose reach is branch A does not lend at B, does not see the pending work of B and does not find or open a patron of B, except with "see patrons of other branches". A test walks every route that shows patron data and fails for one that does not ask. After the migration no account loses anything. |
| `R-03` | For each value of the three choices, a scenario recorded on the oracle with three branches. "Why?" names the branch the rule came from. With one branch, every value gives the same answer. |
| `R-04` | The journey of the network in the store: a hold placed for A, pulled only at B, sent, received by reading the barcodes, picked up. "Not found" at B moves it to C. The recorded scenarios of the queue and of the pull list pass unchanged. |
| `R-05` | A notice to a patron of branch B carries the data of B. The coordinator sees the sum of the branches of a group, and each number opens the list of its branch. An order for three branches makes the Items of each one on receipt. |

Koha migration, pull request slices and lane, card by card:

| # | Koha migration | Pull requests | Lane |
|---|---|---|---|
| `R-02` | `view_borrower_infos_from_any_libraries` and nine preferences, among them `IndependentBranches`, which arrives on when Koha had it on | 3: the permission and one rule for "whom this operator may see"; pending work and lists by branch; the network's choices and the switch | N |
| `R-03` | Eleven preferences, among them `CircControl`, `HomeOrHoldingBranch` and `ReservesControlBranch` | 6: scenarios, with the function that decides ([spec](../specs/circulation/branch-rules.md)); checkout and renewal; holds; check-in, return branch and account; exceptions by level, with the screen; the switch | N |
| `R-04` | `StaticHoldsQueueWeight` becomes the network's order, with five more preferences; Koha's computed queue does not come | 6: the function and its comparison with Koha ([spec](../specs/circulation/holds-to-pull.md), items 11 to 15); migration, effect and list; "not found" and the order; shipment and receipt; pending work, patron record and OPAC; the switch and the measure | N |
| `R-05` | `library_groups`, notice texts by branch and ten preferences | 6: groups, with the scenario of the local group; notices and receipts; the OPAC by branch; coordination; the order by branch; the switch | N |

Reversal: each card reverts by its pull requests and the rewind of its migration. `R-04` has a gentler way first: its choice goes back to "every branch with a copy".

**Lane N**, one lane in sequence, because the four touch the same policy resolution and the same lists. Hot files: the `Permission` enumeration, `policy.rs`, `circulation_rules.rs`, `holds.rs`, `holds_to_pull.rs`, `transfers.rs`, `pending.rs`, `policy-choices.json`, `schema.rs`. All four create a migration, and the turn to create one is shared by every open wave.

**What waits.** `R-02` may start: `W2-06` and `W2-02` are on `main`. `R-03` waits for the whole of `W2-28`.

**What the recheck changed.** No card lost its purpose and no dependency changed.

- `R-02` shrinks: `W2-06` already limits **where** an account works ([staff profiles](../specs/operations/staff-profiles.md), item 42a). What is left is **whom and what it sees**: patrons, pending work and lists.
- `R-04`: the effect queue gains its first reader other than the indexers, and the late-transfer threshold, fixed at three days, becomes a choice.
- `R-05` gains a recorded scenario: holds "from the local group" are refused today because there are no groups, and holds are a parity area.

Done when: the acceptance journey passes with three fictional branches and session `T-N4-R` was held. From then on the "branch network" segment is declared served.

#### Evolution wave 4: reports, OPAC, and visible operations

What management, the public and whoever looks after the system see. Groups: **4.1** reports (Phase 12), **4.2** visible operations, **4.3** OPAC, **4.4** closing Acquisitions and Serials, **4.5** protocols, **4.6** unified Administration, segment profiles and suggestions in the top bar. The six groups run in parallel.

| # | Group | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|---|
| `W4-01` | 4.1 | One projection per domain; from the total to the list | `W2-19`, `W2-09` | — | N2 |
| `W4-02` | 4.1 | Scheduling and sending | `W4-01`, `W4-06` | — | N2 |
| `W4-03` | 4.1 | The reports a Brazilian library has to deliver; what the library used in Koha | `W4-01`, `W3-01` | — | N2 |
| `W4-04` | 4.1 | The manager's page | `W4-01` | — | N2, awaiting N4 |
| `W4-05` | 4.2 | The system shows its own health, and degrades without stopping the desk | `W1-5b`, `W2-25`, `W1-11` | — | N2 |
| `W4-06` | 4.2 | Tasks in view | `W2-25` | — | N2 |
| `W4-07` | 4.2 | Updating without surprise | `W1-5a`, `W1-8a` | — | N2 |
| `W4-08` | 4.2 | Each person's interface | `W2-10` | — | N2 |
| `W4-09` | 4.3 | What the public searched for and did not find | `W1-5c` | — | N2 |
| `W4-10` | 4.3 | Language per visitor | `W3-09` | — | N2 |
| `W4-11` | 4.3 | Ready citation, showcases, being found, and the patron reports an error | `W4-09`, `W3-15` | — | N2, awaiting N4 |
| `W4-12` | 4.3 | One box, three ways to find | `W4-08` | — | N2 |
| `W4-13` | 4.3 | The public record with the whole family; hold on the Work | `W2-20`, `W3-11` | `T-ADR-07` | N2, with a recorded deviation; N3 for the part shared with Koha |
| `W4-14` | 4.4 | The public-sector purchasing process; the fund in view | `W3-22` | — | N2 |
| `W4-15` | 4.4 | Closing Serials and Acquisitions | `W3-21`, `W3-24`, `W4-01` | — | N2 |
| `W4-16` | 4.5 | SIP2 complete and manageable | `W2-30`, `W2-13`, `W2-33` | `T-E8` | N3 |
| `W4-17` | 4.5 | OAI-PMH with sets and with BIBFRAME | `W3-16` | — | N2 |
| `W4-18` | 4.6 | Unified Administration, complete | `W2-28` | — | N2 |
| `W4-19` | 4.6 | Segment profiles, applicable at any time | `W4-18` | — | N2 |
| `W4-20` | 4.6 | Suggestions while typing, in the top bar | `W2-01`, `W1-7` | `T-MED-04` | N2 |

**Opening of the wave (2026-12-23).** The cards were completed at the level of the earlier waves (the seven rules, Koha migration, interaction questions, pull request slices, hot files, reversal and lane) and rechecked against `main` at `6897cb3`. The document they needed is [ADR 0034](../adr/0034-holding-any-edition-of-a-work.md) (`T-ADR-07`), accepted by Paulo on 2026-12-23. The opening was made **before the exit reports of waves 1 to 3 and the sessions with people** (`T-N4-1` to `T-N4-3`), which Paulo paused because nobody is available to take part: the cards are rechecked when those exist, and what changes goes to Paulo. **Paulo approved this section on 2026-12-23.**

**The reports have no second path.** `W4-01` to `W4-04` are delivered by the [Report Studio cards](#report-studio-phases-r5-to-r8-adr-0027) and are not detailed again. One thing is left to `W4-01` here: the number of holds for each Item from which a queue is long (Koha: `HoldRatioDefault`), as a choice of the library, which no Report Studio card names.

Done when, card by card (the acceptance proof):

| # | Done when |
|---|---|
| `W4-01` to `W4-04` | As in the Report Studio cards. For `W4-01`, also: changing the number of holds for each Item changes the page of the queue, the offer to buy and the report alike. |
| `W4-05` | With the write queue filled on purpose, each operation not done shows as a refusal, and the refusals counted equal the operations not written. With the index deleted, the desk script passes whole. A daily task kept from running shows as pending the next day, with an injected clock. |
| `W4-06` | The screen shows each task's last run, its result, how many records it handled and when it runs next. "Run now" is in the History and never charges or notifies twice. |
| `W4-07` | Between two test versions, the page lists exactly the screens and choices that differ, with the value each new choice was born with. Updating with automatic return still works. |
| `W4-08` | The preferences follow the account to another computer, touch no other account and change no permission. |
| `W4-09` | No row says who searched nor when beyond the day. A term searched only once never shows, and one that looks like a document, an e-mail or a telephone is not kept. The count goes away with the retention time. |
| `W4-10` | Two browsers in different languages get the same page each in its own, also from the cache, in alternating order, for every public page. |
| `W4-11` | The ABNT citation of a set of fictional records matches the standard's examples, cited in the pull request. No showcase uses one patron's data, and one with too few loans does not show. The error a reader reports reaches the cataloger's list. A hidden record is in no site map. |
| `W4-12` | An ISBN with or without hyphens goes to the record; one with several records shows the list. The last combination belongs to the account. |
| `W4-13` | A hold on any edition is met by the first one available and counts as one in every limit; the recorded scenarios of the queue pass unchanged. |
| `W4-14` | The exported spreadsheet comes back through the import of lines with no loss. The attachment cannot be reached by a public address nor by an account without the permission. |
| `W4-15` | The numbers on the subscription page are those of the matching report. |
| `W4-16` | Each new message has a scenario recorded against the oracle, and so has the answer `64` of a patron who owes: how many charges are open, and their list (`AV`). A payment sent twice by a dropped connection is recorded once. |
| `W4-17` | An OAI validator passes. A record hidden by rule is in no set, and one that leaves a set is reported as deleted from it. |
| `W4-18` | Every key of the file and every choice of the registry is on the screen with its value and its source, walked by a test. The simulator agrees with the operation, by a property test. Searching "fine" finds the rules and the policy. |
| `W4-19` | Applying a profile shows first each choice that changes, from what to what; undoing gives the earlier values back. A test refuses a profile with a code of a real institution. |
| `W4-20` | Suggestions fit the budget of partial answers. In the catalog scope no patron's name shows. A barcode scan is never lost to a suggestion. |

Koha migration, pull request slices and lane, card by card:

| # | Koha migration | Pull requests | Lane |
|---|---|---|---|
| `W4-01` | `HoldRatioDefault`; the rest as in the Report Studio cards | 1, the choice; the rest as in the Report Studio cards | J |
| `W4-02` to `W4-04` | As in the Report Studio cards | None of their own; that of `RS5-05` for `W4-04` | Report Studio |
| `W4-05` | None | 3: reading and screen; refusals counted and the desk without the index; pending work and the rehearsal of the restore | O |
| `W4-06` | None | 3: the registry of tasks and their history; the screen and "Run now"; backups, covers and index on the same screen | O |
| `W4-07` | `OpacMaintenance`, as a text | 3: what each version has; the page and its notice; the OPAC page while updating | O |
| `W4-08` | Five preferences, as the starting value of each account | 3: home page and density; columns and order of lists; sound and language | I |
| `W4-09` | `OPACNoResultsFound`, as the text of the page | 3: the count and its privacy; the screen and its three actions; retention and the text | W |
| `W4-10` | Eight preferences, and the versions by language of news, pages and notices | 5: the language of the request; the selector; content by language; notices and formats; the switch | W |
| `W4-11` | 21 preferences and Koha's open catalog concerns | 7: "Cite"; data for search engines; RDF at the record's address; reporting an error; the showcases; proxy and link resolver; the switch | W |
| `W4-12` | Four preferences; Koha's search history does not come, and is counted | 2: ISBN and ISSN; the last combination and the search history | W |
| `W4-13` | Koha's hold groups come as requests | 5: scenario and domain; migration and commands; following the Work; OPAC and API; desk and switch | W |
| `W4-14` | `AcqEnableFiles`, the files of invoices, and the additional fields of baskets and invoices | 5: export; import back; attachments; fields of the library; the fund in view | F |
| `W4-15` | None | 2: the page with the report's numbers; the scheduled batch | F |
| `W4-16` | Six preferences; the terminals of `SIPconfig.xml` by pasting the file, without passwords | 6: scenarios; the charges in `64` and `37`; `15` and `01`; terminals in the database; their screen; TLS and preferences | X |
| `W4-17` | Sets with name and description; a rule on a MARC field comes when a search says the same, and the others are listed one by one | 3: BIBFRAME; sets; screen and switch | X |
| `W4-18` | 34 preferences | 8: one for each of six groups; how this library is configured; the simulator | J |
| `W4-19` | None | 4: the profiles as data; applying and undoing; staff profiles and categories; without fines, export and import | J |
| `W4-20` | `PatronAutoComplete`, in the search field of the Patrons module and never in the bar | 3: the measure `T-MED-04`; the bar; the Patrons field and the OPAC | I |

Reversal: each card reverts by reverting its pull requests, and a migration by its rewind. Two cases say so beforehand: if `W4-13` is reverted, each hold of a request becomes an ordinary hold; if `W4-18` or `W4-16` is, the server's file rules again, since neither erases it.

**Lanes.** Start with lane O, whose `W4-06` unblocks the scheduled reports (`RS6-04`), then W, I and X with `W4-17`. Lanes F and J wait for waves 2 and 3.

| Lane | Subject | Cards, in order | Hot files |
|---|---|---|---|
| O | Visible operations | `W4-06`, `W4-05`, `W4-07` | The `*_run.rs` modules, `desk_day.rs`, `pending.rs`, `writer.rs`, `staff-screens.json` |
| W | OPAC | `W4-10`, `W4-09`, `W4-11`, `W4-13`, `W4-12` | `opac.rs`, the record cache, `contents.rs`, `holds.rs` (`W4-13`), the loading of Fluent |
| I | Each person's interface and the bar | `W4-08`, `W4-20` | `staff_bar.rs`, `elzevir-staff.js`, `staff_navigation.rs` |
| X | Protocols | `W4-17`, `W4-16` | `oai.rs`, `elzevir-sip2`, `sip2_server.rs` |
| F | Closing Acquisitions and Serials | `W4-14`, `W4-15` | `baskets.rs`, `invoices.rs`, `order_lines.rs`, the serials screens |
| J | Administration and profiles | `W4-01` (the choice), `W4-18`, `W4-19` | `policy-choices.json`, `circulation_choices.rs`, `opac_config.rs`, `init.rs` |

**One migration at a time, across every open wave.** Whoever coordinates the lanes gives the turn. In this wave only `W4-02`, `W4-03`, `W4-12`, `W4-15` and `W4-20` create none.

**Beside the work already in progress:**

- **`W2-28`** changes the registry of choices in 15 groups. Lane J starts when it is whole on `main`; the others add one choice for each pull request, after its open one.
- **`W2-30`** delivered message `65`, which does not come back here.
- **The assistant (ADR 0028)** uses what exists. No card here adds a fixed phrase or one of its tools.
- **Copy cataloging (ADR 0032)** is a track of its own; `W4-18` only shows what it configured.
- **The call number generator** owns the shelf order that the showcase "the shelf beside" uses.
- **The server panel, backups and cloud** are on `main` and stay operational only. `W4-05` to `W4-07` read the same sources and show them to staff with no access to the server.
- **Outside services** (the institution's proxy, a link resolver, search engines) use the library's own account and address, and everything works without them.

**What waits.** These may start, because what they depend on is on `main`: `W4-05` to `W4-10`, `W4-13`, `W4-17`, and `W4-20` after its measure. These wait: `W4-11` for `W4-09`; `W4-12` for `W4-08`; `W4-14`, whose dependency `W3-22` is on `main`, for wave 3 lane S to finish `W3-24` and `W3-23` in the same files; `W4-15` for `W3-21`, `W3-24` and `W4-01`; `W4-16` for `W2-33`; `W4-18` for `W2-28`; `W4-19` for `W4-18`.

**What the recheck changed.** No card lost its purpose and no dependency changed.

- `W4-06` has its first half on `main`: the notice center shows the runs of the day. What is missing is their history, the other tasks and "Run now".
- `W4-07` keeps "what changed" and the page while updating: updating from the panel, with automatic return, is on `main`.
- `W4-08` shrinks: pinned screens, shortcuts and the order of the modules came with `W2-10`.
- `W4-11` is the largest card of the wave: the preference triage sent it 21 preferences. Its showcases shrink, because the block exists with four sources.
- `W4-12` shrinks: the index already finds an ISBN with or without hyphens.
- `W4-13` keeps only the hold: the public record already draws the family. Koha has a neighbor of it, hold groups, so the shared part gains a recorded scenario. Its exit class becomes N2 with a recorded deviation, with N3 for that part.
- `W4-16` shrinks by one message, and its terminals leave the server's file. It gains the charges in the answer `64`: Koha counts and lists them, and Elzevir always says 0, found while recording `W2-30`.
- `W4-18`: its proof counted 66 keys and 29 options on 2026-12-19. `W2-28` is changing both, so the proof is every key and every choice of the day.
- `W4-20`: its measure, [`T-MED-04`](../performance/t-med-04-suggestions.md), was made as its first pull request: suggestions at every keystroke fit the budget with 100,000 records.

Done when: the 20 cards are on `main` at their exit class and session `T-N4-4` was held. This is the last scope condition of the stable version.

#### Enabler U: university libraries

Prepared since wave 2 (`W2-36`, `W2-37`), delivered after the stable version.

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `U-01` | Institutional identity | `W2-36` | `T-ADR-08` | N2 |
| `U-02` | Second factor | `U-01`, `W1-18` | — | N2 |
| `U-03` | Hourly loans and opening hours | `W2-37`, `W2-28` | `T-E8` | N3 |
| `U-04` | System account and staff API | `U-01`, `R-02` | `T-DOC-09` | N2 |
| `U-05` | Repository for academic output | `W4-17`, `U-01` | — | N2, awaiting N4 |

#### Discharge and evolution wave 6: items reopened from Block B

Discharge was reopened by Paulo (E9) in two kinds, "on the date" and "closing" (F-15). It depends only on wave 2, runs in parallel with wave 3 and belongs to the scope of the stable version. Wave 6 reopens three more Block B items; each needs its ADR and the Block B change of `T-DOC-12`, which Paulo decides when the wave approaches.

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `Q-01` | Discharge: two statements, one verification | `W2-03`, `W2-11`, `W2-23` | `T-DOC-11`, `T-E8` | N3 for the part shared with Koha; N2 for the rest |
| `W6-01` | Course reserves and reading lists by course | `W2-28`, `W3-05` | `T-ADR-09`, `T-DOC-12`, `T-E8` | N3 for the migration; N2 for the rest |
| `W6-02` | Offline circulation by file | `W2-14`, `W2-16`, `W1-8c` | `T-ADR-12`, `T-DOC-12` | N2 |
| `W6-03` | Interlibrary loan | `W2-12`, `W3-16` | `T-ADR-10`, `T-DOC-12` | N2 |

**Opening of `Q-01` (2026-12-23).** The card was completed and rechecked against `main` at `6897cb3`. It may run beside any wave and does not wait for one to close. The wave 6 cards are not detailed here. **Paulo approved this section on 2026-12-23.**

| | `Q-01` |
|---|---|
| Done when | A patron with a loan is refused, with the title still out. After the return, the statement "on the date" is issued and the patron goes on borrowing. "Closing" cancels two holds, restricts the record and ends the enrolment, all or nothing. The code is confirmed on the public page and an invented one is not. A class of 40 gives 37 statements and lists 3 with the reason. The History shows request, issue and reversal. |
| Parity | Recorded scenarios for what Koha does: no loan and no debt, with a loan, with a debt, with a credit, the holds cancelled and the restriction with no end. Ending the enrolment is ours and is registered as a deviation. |
| Koha migration | The `discharges` table: request, issue and patron. A restriction of type `DISCHARGE` already comes, and is then tied to its statement. Koha has no code, so a statement that came from it cannot be confirmed on the public page, and the screen says so. |
| Pull requests | 5: scenario and conditions; "on the date" with its printed statement; "closing" and reversal; the request in the OPAC, the code and the public page; the class as a batch, and the switch |
| Lane | Q. Hot files: `manual_restrictions.rs`, the patron record, the OPAC account, the receipt engine, `schema.rs` (one migration). Not while another lane has the patron record open |
| Reversal | The rewind removes the statements; restrictions and ended enrolments stay as they are |

It may start: `W2-03`, `W2-11` and `W2-23` are on `main`.

The three `W6` cards are completed in [Koha modules brought back](#koha-modules-brought-back-2026-12-24).

#### Conditional and horizon items

Conditional items have a place and start only when an outside condition holds: the ADR Paulo may or may not want (`X-01`), a legal review about data of minors (`X-02`), low priority (`X-03`), and sample databases without personal data (`X-04`). Horizon items are kept so they are not lost; they have no date. `H-01` to `H-03` were completed on 2026-12-24 and are in the next section.

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `X-01` | Chaining the audit trail | `W1-15` | `T-ADR-11` | N2 |
| `X-02` | Minors and guardians | `W2-26` | — | N2 |
| `X-03` | Z39.50 and SRU: what remains | `W3-12` | `T-E8` | N3 |
| `X-04` | Brazilian source systems: PHL, Biblioteca Fácil, and ISIS | — | import step 5 | N2 |
| `H-01` | Recall and item booking | `U-03` | — | N3 |
| `H-02` | Self-service in the browser | `W2-01` | — | N2 |
| `H-03` | Offline circulation inside the desktop application | `W6-02` | — | N2 |

#### Koha modules brought back (2026-12-24)

**Paulo approved this section on 2026-12-24**, after the [study](koha-modules-study.md) he asked for: the order, with `W7-01`, `W6-02`, and `W7-02` before the stable version; a recalled book going to the first in the queue, with Koha's way as a choice; the evaluated fronts as recommended; and no plugins, with the library's own CSS and HTML entering in a safe form (`W7-18`).

`W6-01`, `W6-02`, `W6-03`, `H-01`, `H-02`, and `H-03` keep their numbers and are completed here. What had no card gets one in **evolution wave 7**. These cards leave Block B with this section, which does the work of `T-DOC-12`; [account](../specs/circulation/account.md), item 53, changes with `W7-02`.

**The seven modules, in order.**

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `W7-01` | A module that is off is absent: one registry for routes, commands, menus, API, SIP2, reports, and choices | `W1-5a`, `W1-8a`, on `main` | [ADR 0038](../adr/0038-module-switch.md) (`T-ADR-13`) | N2 |
| `W6-02` | Offline circulation by file | `W7-01`; `W2-14`, `W2-16`, `W1-8c`, on `main` | [ADR 0041](../adr/0041-offline-circulation-by-file.md) (`T-ADR-12`), `T-DOC-12` | N3 for the due date of a past checkout; N2 for the rest |
| `W7-02` | Cash register: sessions, counting, and movements | `W7-01`; `W2-13`, on `main` | [ADR 0043](../adr/0043-cash-sessions-and-anonymous-sales.md) (`T-ADR-15`), `T-DOC-12` | N3 for the sum; N2 for the rest, awaiting N4 |
| `W6-01` | Course reserves and reading lists by course | `W7-01`, `W2-28`; `W3-05`, on `main` | [ADR 0039](../adr/0039-course-rules-as-an-overlay.md) (`T-ADR-09`), `T-DOC-12` | N3 for the migration; N2 for the rest |
| `W6-03` | Interlibrary loan, by e-mail and then by ISO 18626 | `W7-01`; `W2-12`, `W3-16`, on `main` | [ADR 0040](../adr/0040-interlibrary-loan.md) (`T-ADR-10`), `T-DOC-12` | N3 for the loan of the temporary Item; N2 for the rest |
| `H-01a` | Recall: asking for a loan to be returned sooner ([spec](../specs/circulation/recall.md)) | `W7-01`, `W2-28` | [ADR 0042](../adr/0042-recall-and-booking-beside-the-hold-queue.md) (`T-ADR-14`) | N3, with a deviation on who gets the book |
| `W7-04` | Subscribed resources: agreements, platforms, packages, and KBART | `W7-01`, `W4-14`, `W4-17` | [ADR 0044](../adr/0044-subscribed-electronic-resources.md) (`T-ADR-16`) | N3 for the migration; N2 for the rest |
| `W7-05` | One online access in the OPAC: windows, audiences, proxy, embargo | `W7-04` | ADR 0044 | N2, awaiting N4 |
| `W7-06` | Usage and cost per use (COUNTER) | `W7-04`, `W4-01` | ADR 0044 | N2 |
| `H-01b` | Item booking, in whole days and then by the hour | `W7-01`, `W2-28`; `U-03` for hours only | ADR 0042 | N3 |
| `W7-03` | Point of sale ([spec](../specs/circulation/sales.md)) | `W7-02` | ADR 0043 | N3 for the sum; N2 for the rest |
| `W7-07` | EDIFACT: orders and responses. Part 1, the reader and the writer; part 2, the connections and the messages received: [EDIFACT](../specs/acquisitions/edifact.md) | `W7-01`, `W4-14` | [ADR 0045](../adr/0045-edifact-at-the-boundary.md) (`T-ADR-17`) | N3 for the text; awaiting a vendor in test mode |
| `W7-08` | EDIFACT: quotes, invoices, collection of files by folder and by server, the accounts of Koha, and MARC files of orders: [EDIFACT](../specs/acquisitions/edifact.md), [MARC files](../specs/acquisitions/order-files.md) | `W7-07` | ADR 0045 | N3 for the reading, the basket of a quote, the receipt and the accounts; awaiting a vendor in test mode |
| `H-03` | Offline circulation inside the desktop application | `W6-02` | ADR 0041 | N2 |

**Evaluated fronts that enter.** Each is detailed at the level of the cards above when its turn comes.

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `W7-09` | Balancing the collection among branches: stock rotation and floating limits ([spec](../specs/circulation/rotation.md)) | `R-04`, `R-05` | — | N3 for the plan of a rota and the branch chosen by the limits; N2 for the rest |
| `W7-10` | Several desks in one branch, where a hold waits, and both from Koha: [desks of a branch](../specs/circulation/branch-desks.md) | `R-04` | — | N2 |
| `W7-11` | Copies of articles, over the interlibrary request ([spec](../specs/circulation/article-copies.md)) | `W6-03` | ADR 0040 | N3 for the limit and the fee; N2 for the rest |
| `W7-12` | Home delivery: **complete** ([home delivery](../specs/circulation/home-delivery.md)). The data kept is what Paulo chose on 2027-01-01 | `W7-01` | Review of sensitive data with Paulo | N2, awaiting N4 |
| `H-02` | Self-service in the browser. Part 1, the stations: [self-service](../specs/circulation/self-service.md) | `W7-01`; `W2-01`, on `main` | — | N2, awaiting N4 |
| `W7-13` | Kits with counted pieces and with pieces that have a barcode, complete: [kits](../specs/circulation/kits.md) | — | — | N3 for pieces with barcodes; N2 for the list |
| `W7-14` | Holding a volume of a work in several volumes | `W4-13` | — | N3 |
| `W7-15` | Harvesting records by OAI-PMH, with review | `W4-17`, `W3-06` | — | N2 |
| `W7-16` | Audio and video of the library on the record | — | — | N2 |
| `W7-17` | Outgoing events, the controlled extension point | `U-04` | [ADR 0046](../adr/0046-controlled-extension-points.md) (`T-ADR-18`) | N2 |
| `W7-18` | The library's own style and HTML on the public pages, checked by the server | `W4-11` | ADR 0046, items 7 to 9 | N2, awaiting N4 |
| `W7-19` | The camera of the phone on the staff pages: inventory, search, and covers ([camera.md](../specs/interface/camera.md)), asked for by Paulo on 2026-12-31 | `W3-17`, on `main` | — | N2, awaiting N4 |

Waiting for a stated condition: transport cost, pickup at the door, reading clubs, the preservation queue, comments and ratings, musical notation, and borrowing from e-book platforms. Not entering: readers' tags, plugins, and the library's own JavaScript. The reasons are in the study, section 10.

Done when, card by card (the acceptance proof):

| # | Done when |
|---|---|
| `W7-01` | With every module off, each route of a module gives 404 to an administrator, each kind of command leaves the digest unchanged, and the snapshots of screens, OpenAPI, SIP2, and OAI-PMH equal those of before. The repository passes the same test, moved to the registry |
| `W6-02` | A file of 200 lines sent three times, once cut in half and once joined with another, gives the loans and payments of one time. Eight kinds of contradiction appear in the list, and none is applied until a person decides |
| `W7-02` | A session with payments in cash and by card, a refund, and money taken to the bank closes with the right expected amount. A difference needs its reason. Two payments at the instant of closing fall each in one session |
| `W6-01` | An Item set aside for a course is lent for two hours until 12 July and for fourteen days on 13 July, with no task having run. Two courses that disagree are refused with both named. The page of a list shows the copies and the online access against the places |
| `W6-03` | A book asked to a partner is received, lent, renewed no further than the partner's date, returned, and sent back, and only then the request ends. No public page, protocol, or export shows the temporary Item. A book of ours lent to a partner makes the way there and back |
| `H-01a` | A loan with ten days left comes back in five, the borrower is told without a name, and the book goes to the first in the queue. With the other choice it goes to who recalled. Every recorded scenario of holds passes unchanged |
| `W7-04` | A package of 30,000 fictional rows enters without creating one Instance and without moving the checkout out of its budget. Next month's file shows what is new, changed, and gone. An agreement warns before the date to give notice |
| `W7-05` | One title in the repository and in two packages has one page and one block. The day after the end the link is gone and "Available now" does not count it. Who is not entitled reads who is and does not receive the address |
| `W7-06` | The same COUNTER file loaded twice gives the same numbers. The cost per use of a package equals the invoices divided by the uses |
| `H-01b` | Two people book the same title for the same week with one copy: the second is refused with the next free day. A lost copy changes the booking to another. No checkout cancels a booking of somebody else |
| `W7-03` | Three articles sold to nobody show in the takings by method, and one is refunded. The digest of the accounts of patrons is the same before and after the migration |
| `W7-07` | The text of an order equals Koha's for the same basket, but for what the ADR changes. A response with a cancelled line cancels it after review. A server that does not answer receives one order, not two |
| `W7-08` | Koha's sample files give the same lines, funds, and prices. An invoice sent twice under two names receives once. A fault in the last line leaves nothing received |
| `H-03` | With the server stopped, ten operations are recorded; when it comes back they are sent once. The journal cannot be read outside the machine, and is gone after the confirmation |
| `W7-09` to `W7-18`, `H-02` | Written at the opening of each one, from the study, section 10 |

Koha migration, pull request slices, and lane:

| # | Koha migration | Pull requests | Database migration |
|---|---|---|---|
| `W7-01` | None. The report of the switch says which modules the library used, with counts | 3: registry and router ([modules.md](../specs/operations/modules.md)); writer, exports, and filters (tasks, reports, and the API enter the registry with the first module that has them, item 20 of the specification); switch screen with its History, the portal and the harvesters following the choice; on `main` with the third. The refusal for open obligations enters with the first module that has one | One |
| `W6-02` | None. The report says how many lines wait in Koha's queue | 3: lines and both files ([offline.md](../specs/circulation/offline.md)), with the recording of the oracle; applying and contradictions; screens, module, and choices; on `main` with the third, at N3 for the due date and N2, awaiting N4, for the rest | Two: the lines with the second, the choices and the permission with the third, so that no choice exists before it has an effect |
| `W7-02` | `cash_registers`, `cash_register_actions` as sessions "not counted", `accountlines.register_id` | 5 ([cash-register.md](../specs/circulation/cash-register.md)): registers, sessions, the line and what is expected, with the recording of the oracle, on `main` (#2043); module, permissions, choices, and the screens of the day, with the count and the closing, so that no register is opened that cannot be closed (#2058); the printed summary, the past sessions, and the History; the report by use, and the registers and cash-ups of Koha; the number of a receipt and the receipt printed by itself (`AutoCreditNumber`, `FinePaymentAutoPopup`; [receipts.md](../specs/circulation/receipts.md), items 7 to 13), which closes the card at N2, awaiting N4, with the sum and the numbering at N3 | Three: the tables with the first, the choices and the permissions with the second, the numbering with the fifth |
| `W6-01` | `courses`, `course_instructors`, `course_items`, `course_reserves`, with the **stored** values as the Item's own | 6 ([course-reserves.md](../specs/circulation/course-reserves.md)): overlay, with the recording of the oracle; courses and Items; lists, OPAC and API; switch; end of a period and counts; reports; on `main` with the sixth, at N3 for the switch and N2, awaiting N4, for the rest | Two: the overlay with its offerings, then instructors and entries, each with the pull request that uses it |
| `W6-03` | `illrequests` with attributes, comments, and batches; patrons of `ILLPartnerCode` as partners | 16 ([interlibrary-loan.md](../specs/circulation/interlibrary-loan.md)): partners, with the recording of the oracle; request and queue; temporary Item; lending ours; OPAC; notices; asking by e-mail; terms and cost; the switch, in one for partners and requests and one for terms and texts; names of the library's own and the address of a branch; batches; reports; ISO 18626, in one for asking, one for the answers, and one for what is told | Two |
| `H-01a` | `recalls`: open ones as holds that ask for the return; five kinds of rule | 3: scenarios, rules, and the act; fine, notices, and OPAC; switch | One |
| `W7-04` | `erm_agreements`, `erm_licenses`, `erm_eholdings_*`; records made with only a title are listed | 4: agreement and warnings; platform and package; KBART; matching | One |
| `W7-05` | None | 4: several sources and windows; audiences; proxy and embargo; light results | One |
| `W7-06` | `erm_usage_*` by month, without the keys | 3: COUNTER files; cost and report; collection by itself and switch | One |
| `H-01b` | `bookings` from today on; two kinds of rule; the bookable mark | 5: scenarios and overlap; entity and its test; calendar; OPAC and notices; switch | One |
| `W7-03` | Lines with no patron, as sales; kinds with `can_be_sold` | One ([sales.md](../specs/circulation/sales.md)), as Paulo asked for larger parts: articles, the optional patron, sale, refund, and the switch | One, which rebuilds `account_lines` |
| `W7-07` | `vendor_edi_accounts` without passwords, `edifact_ean`, `edifact_messages` as history | 4: reader and writer; connections and messages; order; response | One |
| `W7-08` | `file_transports`, without passwords | 4: quote; invoice; collection and automatic application; switch and MARC files | None expected |
| `H-03` | None | 3: journal; reduced screen; sending ([offline.md](../specs/circulation/offline.md), section 7) | None |

**Lane M**, one card at a time and one pull request at a time, opened ready. Hot files: `schema.rs`, the `Permission` enumeration, `staff-screens.json`, `policy-choices.json`, both `main.ftl`; besides them, `holds.rs` for `H-01`, `account.rs` for `W7-02` and `W7-03`, the Acquisitions screens for `W7-07`. The turn to create a migration is asked for in the shared queue, and the approved roadmap goes first.

**Milestone.** `W7-01`, `W6-02`, and `W7-02` go before the stable version, which does not wait for them if wave 4 ends first. The rest is `1.x`. The conditions of the stable version do not change. On 2026-12-27 Paulo asked to start `H-03` at once, in Rust and with no fork of Koha's desk tool; the stable version does not wait for it.

**Reversal.** Each card goes back by its pull requests and the rewind of its migration. Before that, the gentler way is to switch the module off. `W7-03` is the exception: the rewind has to refuse while there is an anonymous sale.

#### Cross-cutting work

Two separate works Paulo approved (D7, E8, E10). Neither was started during the audit.

| # | Work | Depends on | Needed before | Milestone |
|---|---|---|---|---|
| `T-E8`, merged | [Align the Koha reference with the oracle](../development/koha-reference-alignment.md) (26.05.05 to 26.05.06) | — | The first new recording on the oracle (`W1-8a`) and every parity item after it | A1 |
| `T-E10` | Full review of the Koha preference triage | `T-E8` | The release candidate | Stable |

Document pull requests that come before code. Each carries a decision into the document it changes.

| # | Work | Depends on | Needed before | Milestone |
|---|---|---|---|---|
| `T-DOC-01` | Extended Definition of Done, in `CLAUDE.md` | — | Every item, starting with the first of wave 1 | A1 |
| `T-DOC-02` | The evolution roadmap enters doc 03 (this section) | — | Every wave item | A1 |
| `T-DOC-03` | The twelve interaction patterns and the keyboard grammar, in the interaction specification | `T-DOC-01` | `W1-5a`, `T-DOC-04`, `T-DOC-05`, `T-DOC-06` | A1 |
| `T-DOC-04` | The ten hubs and the end of "coming soon", in the interaction specification, §22 | `T-DOC-03` | `W1-5c` | A1 |
| `T-DOC-05` | The first scan executes; active branch of the session (interaction specification, §22.2) | `T-DOC-03` | `W2-01`, `W2-02` | A2 |
| `T-DOC-06` | "Service in progress" pointer (interaction specification, §24.4, item 2) | `T-DOC-03` | `W2-05` | A2 |
| `T-DOC-07` | Permissions by verb, domain, and reach, in the staff profiles specification | — | `W2-06` | A2 |
| `T-DOC-08` | Block B: reopen only the payment type | — | `W2-13` | A2 |
| `T-DOC-09` | Reach of the staff API, in the API specification | — | `U-04` | After stable |
| `T-DOC-10` | Documentary coherence: what the specifications say does not exist, and does | — | No item waits for it; it keeps a new session from starting on a wrong state | A1 |
| `T-DOC-11` | Block B: reopen discharge, in two kinds | — | `Q-01` | Stable |
| `T-DOC-12` | Block B: reopen course reserves, offline circulation, and interlibrary loan | `T-ADR-09`, `T-ADR-10`, `T-ADR-12` | `W6-01`, `W6-02`, `W6-03` | After stable |
| `T-DOC-13` | The integration rules between domains, in doc 05 | `T-DOC-01` | `W2-09` | A1 |

ADRs, each before the code of the item that waits for it. They take the next free number when written.

| # | Work | Depends on | Needed before | Milestone |
|---|---|---|---|---|
| `T-ADR-01` | Single policy resolution and choice registry | — | `W1-8a` | A1 |
| `T-ADR-02` | Graded evidence in import | `W1-10-E` | Step 4p of the import track | A1 |
| `T-ADR-03` | Fee as circulation policy | — | `W2-33` | A2 |
| `T-ADR-04` | Voiding a checkout | — | `W2-34` | A2 |
| `T-ADR-05` | Undo and record merging | — | `W3-02`, `W3-03`, `W3-04` | Stable |
| `T-ADR-06` | Hold designation by branch | — | `R-04` | Stable |
| `T-ADR-07` | Hold at the Work level | — | `W4-13` | Stable |
| `T-ADR-08` | Institutional identity | — | `U-01` | After stable |
| `T-ADR-09` | Course reserves | — | `W6-01`, `T-DOC-12` | After stable |
| `T-ADR-10` | Interlibrary loan | — | `W6-03`, `T-DOC-12` | After stable |
| `T-ADR-11` | Chaining the audit trail (only if Paulo wants the feature) | `W1-15` | `X-01` | Conditional |
| `T-ADR-12` | Offline circulation by file | — | `W6-02`, `T-DOC-12` | After stable |
| `T-ADR-13` to `T-ADR-18`, proposed | Module switch; recall and booking; cash and sales; electronic resources; EDIFACT; extension points; ADRs 0038 and 0042 to 0046, accepted on 2026-12-24 | — | The cards of [Koha modules brought back](#koha-modules-brought-back-2026-12-24) | — |

Measures that work as gates. The three the audit left open (`T-MED-01` to `T-MED-03`) are the first step of the item that depends on each one, measured on the code of the day and kept as benches (G-07).

| # | Work | Depends on | Needed before | Milestone |
|---|---|---|---|---|
| `T-MED-01` | Writer queue with a long transaction in progress | — | `W2-23`, `W3-04`, `W3-05`, `W3-06` | A2 |
| `T-MED-02` | Home page and module page with 100,000 open loans | — | `W1-5b` | A1 |
| `T-MED-03` | Why the patron card grows with the database | — | `W2-03` | A2 |
| `T-MED-04` | Authority index with suggestions on every keystroke | `W1-7` | `W4-20` | Stable |
| `T-MED-05` | Volume and platforms the audit did not cover | — | The stable version | Stable |

Validation sessions with people (class N4): at least one desk librarian and one cataloger, a real barcode scanner, both languages, keyboard and screen reader. The next wave does not wait for the session; the milestones do.

| # | Session | After | Milestone |
|---|---|---|---|
| `T-N4-1` | Wave 1 session: top bar, patron, navigation, and debt ceiling | `W1-19`, `W1-5c`, `W1-6`, `W1-21`, `W1-8b`, `W1-20`, `W1-22` | A1 |
| `T-N4-2` | Wave 2 session: the complete desk service | `W2-01`, `W2-03`, `W2-13`, `W2-14`, `W2-17`, `W2-26` | Beta |
| `T-N4-3` | Wave 3 session: cataloging after the migration | `W3-02`, `W3-04`, `W3-05`, `W3-09`, `W3-17`, `W3-20` | Stable |
| `T-N4-R` | Enabler R session: a network of three branches | `R-05` | Stable |
| `T-N4-4` | Wave 4 session: management, OPAC, and operations | `W4-04`, `W4-05`, `W4-07`, `W4-11` | Stable |
| `T-N4-U` | Enabler U session: a university library | `U-05` | After stable |
| `T-N4-6` | Wave 6 session: course reserves, offline circulation, and interlibrary loan | `W6-03` | After stable |

Conformance track, in place of the former wave 5: screens no wave touched are listed from the screen registry and brought to the patterns in small batches.

| # | Work | Depends on | Needed before | Milestone |
|---|---|---|---|---|
| `T-CONF-01` | Bring to the patterns the screens no wave touched | `W1-5a` | The release candidate | Stable |

#### Phase 12 (Reports) as interleaved items

Phase 12 is detailed as items interleaved in the waves, not as a block after them (G-05): a report is only good when the projection it reads exists, and the projections are born in the waves that create the data. The report studio already on `main` delivers part of it, and the items start from it. Since [ADR 0027](../adr/0027-compiled-report-queries.md) the studio's engine changes, and the items below are built on the phases detailed in "Report Studio: phases R1 to R4".

| Part of Phase 12 | Item | Wave |
|---|---|---|
| Who may see the report of which branch (D9) | `W1-9` | 1 |
| Overdue items, with what collection needs; account and hold projections | `W2-19` | 2 |
| Block reports: the remaining projections; from the total to the list | `W4-01` | 4 |
| Scheduling and sending | `W4-02` | 4 |
| Lost items and census: the reports a Brazilian library has to deliver; what the library used in Koha | `W4-03` | 4 |
| The manager's page | `W4-04` | 4 |

#### Report Studio: phases R1 to R4 (ADR 0027)

[ADR 0027](../adr/0027-compiled-report-queries.md) changes the engine of the report studio: block definitions are compiled by the server to parameterized queries over one report model, and the 1,000-row sample stays only for SQL written by an operator. Phase R0 (the ADR, the [acceptance corpus](../specs/operations/report-acceptance-corpus.md), and the two proofs) is on `main`. This section details the next four phases as cards; phases R5 to R8 are detailed in the section after this one. The cards do not replace the items of the table above: they are the engine those items assume, and they say on which of them each item is built.

Paulo's decisions of 2026-12-21 that the cards follow: the engine changes; the editor is Blockly 13; SQL mode stays as the advanced tier, after the blocks; reports may show patron fields behind the permission, the granted branch, and History; and no new source or template is added on the sampled engine.

Groups: **R1** the core, **R2** grouping and measures, **R3** the block editor, **R4** the domains with the patron. R1 comes first. R2, R3, and the first five cards of R4 depend only on R1 and run side by side.

| # | Phase | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|---|
| `RS1-01` | R1 | The report model: entities, typed fields, and relations of the catalog, declared once | — | ADR 0027 | N2 |
| `RS1-02` | R1 | Definition version 2, and every saved definition and template converted | `RS1-01` | — | N2 |
| `RS1-03` | R1 | The compiler: columns, typed filters, to-one relations, ordering, and limit, with the branch scope compiled in | `RS1-02` | — | N2 |
| `RS1-04` | R1 | The executor: one snapshot, a deadline, the page with its total, and the refusal that explains | `RS1-03` | — | N2 |
| `RS1-05` | R1 | Questions asked at run time: text, number, date, a choice from the library's lists, several choices, a pasted list | `RS1-04` | — | N2 |
| `RS1-06` | R1 | The result on the Studio's screens: exact, paged, sortable, and exported whole | `RS1-04` | — | N2 |
| `RS1-07` | R1 | Columns and comparisons a catalog list needs: text without accents, shelf order, a fallback between fields, coded values by name, relative dates | `RS1-03` | — | N2 |
| `RS1-08` | R1 | The switch: block reports leave the sampled engine | `RS1-05`, `RS1-06`, `RS1-07` | — | N2 |
| `RS2-01` | R2 | Groups and measures, ordering by a measure, and the first N | `RS1-08` | — | N2 |
| `RS2-02` | R2 | To-many relations: "has some", "has none", a measure, a joined list | `RS2-01` | — | N2 |
| `RS2-03` | R2 | A filter on a measure, percentages, and totals | `RS2-01` | — | N2 |
| `RS2-04` | R2 | Parts of a date as a group: year, month, week, day, weekday | `RS2-01` | — | N2 |
| `RS2-05` | R2 | Rows by columns | `RS2-03`, `RS2-04` | — | N2 |
| `RS2-06` | R2 | The fixed catalog reports rebuilt from blocks; counts reconciled with Koha | `RS2-02`, `RS2-05` | — | N2 (the reconciliation is added evidence and needs the oracle on) |
| `RS3-01` | R3 | Blockly served under the staff security policy, with the test that fails on any violation | `RS1-02` | — | N2 |
| `RS3-02` | R3 | Blocks generated from the model; a definition opens as blocks and blocks save as a definition | `RS3-01`, `RS1-08` | — | N2, awaiting N4 |
| `RS3-03` | R3 | Every text of the editor in both languages, the keyboard and screen reader messages included | `RS3-02` | — | N2, awaiting N4 |
| `RS3-04` | R3 | Questions, the result beside the blocks, mistakes shown on the block, undo, and the warning before losing work | `RS3-02`, `RS1-05` | — | N2, awaiting N4 |
| `RS3-05` | R3 | The form editor retires; every saved report opens in the block editor | `RS3-03`, `RS3-04` | — | N2, awaiting N4 |
| `RS3-06` | R3 | Three corpus reports built with the keyboard alone, in Chromium and Firefox | `RS3-05` | — | N2, awaiting N4 |
| `RS4-01` | R4 | Loans as one entity, open and closed, with renewals | `RS1-08` | — | N2 |
| `RS4-02` | R4 | Patrons as an entity, with personal fields behind the permission, the granted branch, and History | `RS4-01`, `W2-09`, `W2-06`, `W1-9` | — | N2 |
| `RS4-03` | R4 | Overdue items with the patron, with what collection needs | `RS4-02` | — | N2 |
| `RS4-04` | R4 | Holds as an entity | `RS4-02` | — | N2 |
| `RS4-05` | R4 | Account lines as an entity, with sums of money | `RS4-02` | — | N2 |
| `RS4-06` | R4 | The circulation reports of the corpus; the fixed circulation and patron reports rebuilt from blocks | `RS4-03`, `RS4-04`, `RS4-05`, `RS2-05` | — | N2 |
| `RS4-07` | R4 | Acquisitions: orders, invoices, funds, vendors, suggestions | `RS2-03` | — | N2 |
| `RS4-08` | R4 | Serials: subscriptions and issues | `RS2-03` | — | N2 |
| `RS4-09` | R4 | Transfers and notices | `RS4-01` | — | N2 |

**How the cards meet the items already approved.** `W2-19` is delivered by `RS4-01` to `RS4-05`: it is built on the new engine, not on fixed screens, so it waits for R1, and milestone A2 waits with it. `W4-01` ("one projection per domain") is delivered by `RS4-06` to `RS4-09`; its other half ("from the total to the list") is phase R5. `W4-02`, `W4-03`, and `W4-04` keep their place in wave 4 and are built on phases R6, R7, and R5.

**Acceptance**, beyond the checks of `CLAUDE.md` and the extended Definition of Done. Corpus entries (`C-01` to `C-28`) are those of the [acceptance corpus](../specs/operations/report-acceptance-corpus.md); an entry is accepted by a test that builds the definition, runs it on fictional data, and compares the rows.

| # | Acceptance proof |
|---|---|
| `RS1-01` | A test compares the model with the database schema, and another with `data/elzevir/personal-data.json`, which is not loosened. No MARC tag and no local code appears in a name. Adding a field is one declaration, shown by the pull request that adds the second entity. |
| `RS1-02` | Every stored revision of version 1 over a catalog source converts, and so do the 38 catalog templates of the 41. The other three, circulation and patrons by branch and funds by budget (sources 101, 102, and 103), add up rows the model does not have yet: they convert with `RS4-06` and `RS4-07`. A property test shows that a converted filter lets the same rows in; the same rows on the population tests are shown by `RS1-08`, where there is an engine to run them. No stored revision is rewritten. |
| `RS1-03` | A property test and a fuzz target: for any definition, the statement's text depends only on the model and the definition's structure, and every value is bound. An account without a branch gets no row of it, in any definition the generator produces. |
| `RS1-04` | Page and total come from one snapshot (a write between them does not make them disagree). A report over the deadline is interrupted and answers with the refusal that says what to narrow. A third concurrent run waits or is refused, as today. |
| `RS1-05` | A saved report with questions runs with JavaScript off. A pasted list of 1,000 barcodes is bound, not written into the statement. An answer of the wrong type is refused at the field. |
| `RS1-06` | The "sample" notice is gone. The list follows the list pattern (total, page, sorting, no silent cut). An export of 300,000 rows in each of the five formats has the same rows as the screen's total, and memory does not grow with the row count. |
| `RS1-07` | "Starts with" and "contains" find a title typed without its accents. A call number range orders as the shelf does. Each behavior has its query plan read by a test. |
| `RS1-08` | The population tests of the current Studio give the same numbers on the new engine. Corpus entries `C-01`, `C-02`, `C-07`, `C-13`, `C-14`, `C-17`, `C-21`, and `C-23` are accepted (the loan columns of `C-01` and `C-17` with `RS4-06`). The sampled path remains only behind SQL mode, and the present path of sources 101, 102, and 103 until they convert (`RS4-06`, `RS4-07`). `report_engine_cost` is rerun against what the compiler really emits. |
| `RS2-01` | A ranking with more than 100 groups returns all of them or the first N asked for. A count of Works is not inflated by a Work with three authors. |
| `RS2-02` | "Works with some subject", "Items with no loan", and a list of authors joined in one column, each compared with a count made by hand in the test. |
| `RS2-03` | A total row equals the sum of the page set, and the percentages add up to 100. |
| `RS2-04` | A count per weekday in the library's time zone, across a change of daylight saving time in the fixture. |
| `RS2-05` | A cross of class by content type has the same cells as the fixed report of the collection. |
| `RS2-06` | The fixed report by class and content, rebuilt from blocks, gives the same totals. Corpus entries `C-16` and `C-24`. Counts of Works, Instances, and Items match Koha on the oracle copy. |
| `RS3-01` | The browser test of the editor page fails on any `securitypolicyviolation` event. The dependency passes `cargo deny` with its license stated in the pull request. |
| `RS3-02` | Every definition of the acceptance corpus opens as blocks and saves back to the same definition. A field is found by typing part of its name. |
| `RS3-03` | `check-fluent` and `check-terms` pass, and a test finds no English message in the Portuguese editor. |
| `RS3-04` | A block with a mistake says so on the block and in text. Leaving with unsaved blocks warns. Two people saving the same report get the edit conflict, not a silent overwrite. |
| `RS3-05` | Every saved report of the test library opens in the block editor. Running a report and answering its questions works with JavaScript off. |
| `RS3-06` | The script builds `C-21`, `C-24`, and `C-05` with key presses only, in both browsers. The item stays "awaiting N4" until a person builds a report in a validation session, with a screen reader in one of them. |
| `RS4-01` | A loan appears once whether open or closed. The count of loans in a period equals the count in the source tables. The index by day of issue exists and the plan test uses it. |
| `RS4-02` | Without the patron permission a definition with a patron field is refused with the explaining refusal, on screen, in the export, and through the address of the result. With it, opening the report writes one line in History. An anonymized patron shows no personal field. |
| `RS4-03` | The acceptance of `W2-19`: without the permission the overdue report has no patron data; with it, opening the report is in History. Corpus entry `C-05`. |
| `RS4-04` | Corpus entry `C-06`, with the channel a hold was placed through as a field. Totals match the hold tables. |
| `RS4-05` | Corpus entry `C-22`. The sum of what patrons owe equals the sum of the account lines. |
| `RS4-06` | Corpus entries `C-03`, `C-04`, `C-08` to `C-12`, `C-19`, `C-20`, and `C-25` to `C-28`. The fixed reports of circulation by branch and category and of active patrons, rebuilt from blocks, give the same numbers. The templates and saved definitions of sources 101 (circulation by branch) and 102 (patrons by branch) convert. |
| `RS4-07` | The fund and order source of today (source 103) converts, with its template. The committed and spent amounts of a fund equal those of the Acquisitions screens. |
| `RS4-08` | Issues expected, arrived, and late per subscription equal those of the Serials screens. |
| `RS4-09` | Transfers in transit by branch and notices sent by channel equal their source tables. |

**The seven rules and Koha migration.** Reports read what the other domains write, so these cards add one table only, the renewals one by one of `RS4-06`, and migrate nothing from Koha; the library's saved Koha reports are handled by the switch list of `W4-03`. Rule 5 (proof against the oracle) applies to `RS2-06` only, as reconciliation. The schema changes are three: the index by day of issue of `RS4-01`; the channel a hold was placed through of `RS4-04`; and the renewals of `RS4-06`. No table kept the last two, and their cards ask for them. A hold from before that column, or whose placement is not in the log, has no channel, and a report shows it as such.

| # | Pull requests | Lane | Reversal |
|---|---|---|---|
| `RS1-01` | 2: the model with Item, Instance, and Work; Hub, Agent, Subject, and branch | S | Nothing reads the model yet; removing it changes no behavior |
| `RS1-02` | 3: the format and its validation; the list entities, links to many rows, and counted fields that version 1 reads; the conversion of revisions and templates | S | Stored revisions are untouched, so the old reader still opens them |
| `RS1-03` | 2: columns, filters, and joins; scope, ordering, and limit, with the fuzz target | S | Pure code with no caller until `RS1-04` |
| `RS1-04` | 1 | S | The port has no screen until `RS1-06` |
| `RS1-05` | 1 | S | A report without questions is unaffected |
| `RS1-06` | 2: the result page; the streamed export | S | Until `RS1-08` the sampled path still answers |
| `RS1-07` | 1 | S | Each behavior is one function of the compiler |
| `RS1-08` | 3: the fields and proofs of the acceptance reports; the switch of the editor; the removal of the sampled path for blocks | S | Reverting the second pull request restores the sampled path |
| `RS2-01` to `RS2-05` | 1 each | S | Each adds blocks to the format; a definition that does not use them is unaffected |
| `RS2-06` | 1 | S | The fixed reports stay until their rebuilt versions match |
| `RS3-01` | 1 | E | The asset is loaded by no page until `RS3-02` |
| `RS3-02` | 2: blocks from the model; opening and saving | E | The form editor stays until `RS3-05` |
| `RS3-03`, `RS3-04` | 1 each | E | As above |
| `RS3-05` | 1 | E | Reverting it brings the form editor back |
| `RS3-06` | 1 | E | A test |
| `RS4-01` | 2: the entity; the index (one migration) | P | The index is additive |
| `RS4-02` | 2: the entity and its permission; History and anonymization | P | The entity is offered only with the permission |
| `RS4-03` to `RS4-05` | 1 each | P | Each is a set of fields and a template |
| `RS4-06` | 2: the corpus tests; the fixed reports rebuilt | P | The fixed reports stay until their rebuilt versions match |
| `RS4-07` to `RS4-09` | 1 each | P | Each is a set of entities |

| Lane | Subject | Cards, in order | Hot files |
|---|---|---|---|
| S | Engine | `RS1-01` to `RS1-08`, then `RS2-01` to `RS2-06` | `crates/elzevir-app/src/reports/`, `crates/elzevir-store/src/reports/`, the Studio routes, the [reports specification](../specs/operations/reports.md) |
| E | Editor | `RS3-01` to `RS3-06` | `elzevir-reports.js`, `report_studio.html`, `assets.rs`, the Studio blocks of `main.ftl` and `elzevir.css`, `e2e/` |
| P | Domains with the patron | `RS4-01` to `RS4-09` | The report model, the personal-data declaration, `staff-screens.json`; one migration, numbered by the lane that holds the queue at the time |

Lane E starts when `RS1-02` is on `main`; its second card, `RS3-02`, waits for the switch of `RS1-08`. Lane P starts after `RS1-08`. Every card that adds a screen declares it in the staff screen registry with its hub, and every card states its exit class and answers the ten interaction questions when it touches the interface.

Done when: the 29 cards are on `main` at their exit class, 26 of the 28 saved reports of the corpus are accepted (`C-18` is not built and `C-15` is delivered as a count by `RS5-04`, in phase R5), and the editor was used by a person in a validation session.

#### Report Studio: phases R5 to R8 (ADR 0027)

Phases R1 to R4 change the engine, deliver the block editor, and bring the domains. These four phases make a result useful beyond the screen, give reports to the institution and not only to their author, bring SQL back as the advanced tier, and qualify the whole. Phase R1 is on `main` since 2026-12-22; R2, R3, and R4 are under way in lanes S, E, and P.

What Koha offers here was read in its source (`reports/guided_reports.pl`, `C4/Reports/Guided.pm`, `misc/cronjobs/runreport.pl`, `tools/scheduler.pl`, `svc/report`, `opac/svc/report`, and the template of the result page): a chart of the result; the result sent to the batch tools for records, Items, lists, patrons, patron cards, and holds; reports in groups and subgroups; a permission to run apart from the permission to create; a run on a schedule, sent by e-mail or uploaded to a file server, with the result optionally stored; and a result kept for a validity and served as JSON by address, also to the public when the report is marked so. Each of these has a card below. Where a card delivers less than Koha, it says so and why.

Groups: **R5** results that work, **R6** institution and delivery, **R7** SQL and the Koha switch, **R8** qualification. R5 and R6 depend on R4 and run side by side; R7 depends on R4 and R2; R8 closes the set.

| # | Phase | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|---|
| `RS5-01` | R5 | The chart of a result: bars, lines, and shares, with a second group as series, drawn by the server | `RS2-05`, `RS3-05` | — | N2, awaiting N4 |
| `RS5-02` | R5 | From a total to its list: every total and every cell opens the rows that make it | `RS2-05`, `RS4-02` | — | N2 |
| `RS5-03` | R5 | A result sent to the batch tools: Items, records, lists, labels, and patron cards | `RS1-06`, `RS4-02` | — | N2 |
| `RS5-04` | R5 | Lost Items and desk exceptions as entities; OPAC sign-ins as a count | `RS4-01`, `RS4-02` | — | N2 |
| `RS5-05` | R5 | The manager's page: the numbers the library follows, each opening its report (`W4-04`) | `RS5-01`, `RS5-02`, `RS4-06` | — | N2, awaiting N4 |
| `RS6-01` | R6 | Reports of the institution, in groups and subgroups | `RS3-05`, `RS4-02` | — | N2 |
| `RS6-02` | R6 | Running apart from creating: the permission to run, and the page of an account that only runs | `RS6-01`, `W2-06` | — | N2, awaiting N4 |
| `RS6-03` | R6 | Kept results: a run stored with its date, its answers, and a validity | `RS6-02`, `W2-09` | — | N2 |
| `RS6-04` | R6 | A report on a schedule, run once per period | `RS6-03`, `W4-06` | — | N2 |
| `RS6-05` | R6 | Delivery to an account, by e-mail, and to a destination of the institution, with the permission checked when it is sent | `RS6-04` | — | N2 |
| `RS6-06` | R6 | A result by address through the API, with a validity | `RS6-02` | — | N2 |
| `RS7-01` | R7 | Measurement: the cost of publishing the model's relations to the isolated database | `RS2-06`, `RS4-06` | — | N2 (a record of measurement) |
| `RS7-02` | R7 | SQL mode over the relations the model publishes, with joins between them | `RS7-01` | [ADR 0035](../adr/0035-sql-mode-over-the-report-model.md), which amends ADR 0009 on what is copied | N2 |
| `RS7-03` | R7 | Questions in a SQL report, with the same answers as in the blocks | `RS7-02`, `RS1-05` | — | N2 |
| `RS7-04` | R7 | Every accepted entry of the corpus as a ready template | `RS2-06`, `RS4-06` | — | N2 |
| `RS7-05` | R7 | The switch list: each saved report of the library's Koha with its destination (`W4-03`) | `RS7-04`, `W3-01` | — | N2 (the list of the oracle copy is added evidence and needs the oracle on) |
| `RS7-06` | R7 | The reports a Brazilian library has to deliver, as templates (`W4-03`) | `RS4-06`, `RS5-04` | The official form of each report, cited | N2 |
| `RS8-01` | R8 | Adversarial tests: scope, permission, and hostile definitions and files | `RS6-06`, `RS7-03` | — | N2 |
| `RS8-02` | R8 | Reports beside the desk, through the real store; the largest exports | `RS7-02`, `RS6-04` | — | N2 |
| `RS8-03` | R8 | Upgrade and restore: reports, schedules, and kept results survive | `RS6-05` | — | N2 |
| `RS8-04` | R8 | The evidence matrix, and the session with people | every card above | — | N4 for the cards that await it |

**Four choices these cards make.** Paulo approved them with this section on 2026-12-23, each as recommended; the cards follow them.

1. **A kept result that shows a patron.** Koha stores a result with no limit of time. Here a result with a personal field may be kept, with three conditions: it expires in at most the number of days the library chooses (a choice under Administration, 30 days to start with); opening it asks for the patron permission again and is written to History; and anonymizing a patron removes the kept results that show that patron, with a note saying why and how to run the report again. The reason is [LGPD](../specs/circulation/lgpd.md): a kept result is a copy of personal data, and no copy may outlive the anonymization of its subject. A result with no personal field is kept for as long as the library chooses.
2. **A result that leaves the system.** An e-mail with a personal result carries a link that asks for sign-in, never the file. A destination of the institution (a [cloud connection](../specs/operations/cloud.md), which includes file servers) receives a personal result only when an administrator marked that destination as allowed to receive personal data, and each such delivery is written to History. Results with no personal field go as files in both cases. Koha attaches or uploads any result; the difference is recorded as an improvement in privacy, and no destination is lost.
3. **SQL mode and patron fields.** ADR 0009 copies no patron data to the isolated database. With reports allowed to show patron fields (Paulo, 2026-12-21), SQL mode publishes the personal relations too, only to an account that has both `ReportSql` and the patron permission, already cut to the granted branches when they are copied, and that History names the personal columns the statement read (SQLite's authorizer reports them). Without the patron permission the same relations are published without their personal columns. This changes a decision of ADR 0009, so an ADR comes before `RS7-02`, after the measurement of `RS7-01`.
4. **OPAC sign-ins (corpus entry `C-15`).** Elzevir records patron sign-ins for security (when `RS5-04` was built: only the refused ones, in memory, so the count is new and starts with it). They are offered to reports as a count only (sign-ins per day, per branch, per patron category), never as a list of who signed in: the record was collected for another purpose, and the library's question ("is the OPAC being used?") is answered by the count. The switch list says so for the Koha report that listed names.

**How the cards meet the items already approved.** The second half of `W4-01` ("from the total to the list") is `RS5-02`, and the projections that `RS4-06` to `RS4-09` leave out (lost Items and desk exceptions) are `RS5-04`. `W4-04` is `RS5-05`. `W4-02` is `RS6-04` and `RS6-05`. `W4-03` is `RS7-05` and `RS7-06`. These four items of wave 4 are delivered by these cards, as `W2-19` is delivered by `RS4-01` to `RS4-05`: when wave 4 is detailed they point here and are not detailed again. `W4-15` keeps its dependency on `W4-01`, which is complete when `RS5-02` and `RS5-04` are on `main`. `RS6-04` waits for `W4-06` ("tasks in view"), which belongs to wave 4: a schedule nobody can see is not delivered.

**Acceptance**, beyond the checks of `CLAUDE.md` and the extended Definition of Done.

| # | Acceptance proof |
|---|---|
| `RS5-01` | The chart, the table, and each file of one run show the same numbers, compared by a test. The chart is drawn by the server, with no chart library and no inline style, and the staff security policy test stays green. Every chart has its table as the text alternative, and series are told apart without color. More groups than a chart can show are said, not cut in silence. |
| `RS5-02` | For every grouped report of the corpus, the list a cell opens has as many rows as the cell says, in the same snapshot rule. A total with patrons opens its list only with the permission, and the opening is in History. The list is itself a definition that can be saved. |
| `RS5-03` | A result of Items reaches batch modification, batch deletion, and a label batch; a result of records reaches a list, batch deletion, and the MARC batch; a result of patrons reaches a card batch. The destination tool applies its own permission and its own preview. A result of 30,000 rows arrives whole or the page says how many did not. Sending patrons asks for the patron permission and is in History. Batch modification of patrons and of holds, which Koha has, do not exist in Elzevir yet: the page names them as not available, and the send point is a registry they enter when they exist. |
| `RS5-04` | Lost Items by date, branch, and replacement cost equal the Item table. Exceptions at the desk by reason, account, and branch equal the audit trail of [desk exceptions](../specs/circulation/desk-exceptions.md). OPAC sign-ins are offered as a count, with no patron field in the model (the model test against `data/elzevir/personal-data.json` proves it). |
| `RS5-05` | Each number on the page equals the total of the report it opens, compared by a test. The page has no patron data and passes the boundary probe. A library pins a saved report to the page and removes it. The item stays "awaiting N4" until session `T-N4-4`. |
| `RS6-01` | A report belongs to a person or to the institution. The institution's reports are listed by group and subgroup, with the list pattern. Moving a report to the institution, and each later change to it, is in the History of the report. The groups of the library's Koha come in the switch as groups (`REPORT_GROUP` and `REPORT_SUBGROUP` are read at the boundary only). |
| `RS6-02` | An account with the permission to run and without `ReportStudio` runs a report of the institution, answers its questions, and exports the result, and gets the explaining refusal at the editor's address. A report with patron fields still asks the one who runs it for the patron permission. No profile loses a capability in the migration (the test of `W2-06`, extended). |
| `RS6-03` | A kept result opens again without a new run and says when it was run, by whom, and with which answers. It is gone after its validity. The table of kept results is declared in `data/elzevir/personal-data.json`, and anonymizing a patron leaves no kept result that shows that patron. The validity is in the choice registry, with its effect declared and its preview. |
| `RS6-04` | With an injected clock a schedule runs once per period, also across a restart and a change of daylight saving time, and a missed run is made up once, as the [scheduler](../specs/operations/scheduler.md) does. A run on a schedule obeys the deadline and the limit of concurrent runs, and never delays the desk (the measurement of `RS8-02`). Each schedule shows on the task screen of `W4-06` with its last result. |
| `RS6-05` | The acceptance of `W4-02`: a report with patrons scheduled for an account without the permission is not delivered, and the schedule says why. The permission is the one the account has when the delivery is made. An e-mail with a personal result has a link and no file. A destination not marked for personal data refuses a personal result with the explaining refusal. An empty result is sent or not, as the schedule says. |
| `RS6-06` | A report of the institution marked for it answers at `/api/v1` as JSON, with the token of an account that may run it, and declared in the OpenAPI contract. Within its validity the answer comes from the kept result. A report with a personal field is never answered without sign-in, and a report answers the public only when it has no personal field and an administrator marked it public. |
| `RS7-01` | The record states, for 30,000, 300,000, and 2,000,000 Items, the time and the memory to publish each relation, and what follows for the limits of SQL mode. It is text, as the [record of phase R0](../performance/report-engine-cost.md): the [cost of publishing the relations](../performance/report-publish-cost.md). |
| `RS7-02` | A statement joins two published relations and gives the rows the same question gives in blocks. The names of relations and columns are those of the model, with no MARC tag and no local code. The authorizer, the limits of a statement, and the isolation of ADR 0009 are unchanged, shown by its tests; how much is read and for how long follows `RS7-01` (ADR 0035, decision 5). Choice 3 is tested both ways: with and without the patron permission. |
| `RS7-03` | A SQL report asks a text, a date, a choice from the library's lists, and a pasted list, each bound and never written into the statement. |
| `RS7-04` | Each accepted corpus entry opens from a template and gives the rows of its acceptance test. No template has a local code. |
| `RS7-05` | The 28 corpus entries appear in the switch list, each with one destination: an equivalent template, a report to assemble with the entities named, or no source with the reason (`C-18`, and `C-15` as choice 4 says). The list is built from the reading of [what does not come in the switch](../specs/migration/koha-left-behind.md), shows the SQL text only on the library's own machine, and counts and names nothing of a patron. |
| `RS7-06` | The acceptance of `W4-03`: each official report is checked against the official source of its form, cited in the pull request, and the formula of each indicator is verified as part of the card. A form with no public source is not built from memory; it is listed as pending with what is missing. |
| `RS8-01` | A generator of hostile definitions, files, and SQL finds no row outside the granted branches and no personal field without the permission, through the screen, the export, the kept result, the schedule, and the API. The fuzz targets of the definition and of the compiler run with the new blocks. |
| `RS8-02` | The measurement of the writer beside reports is repeated through the real store, at 2,000,000 Items, with a schedule running: the record states the desk's write times alone and beside it. An export of 2,000,000 rows ends with flat memory. |
| `RS8-03` | A library with reports saved before phase R1, reports of the institution, schedules, and kept results is upgraded and restored from a backup: every report opens and runs, every schedule keeps its next run, and kept results past their validity do not come back. |
| `RS8-04` | A matrix names, for every acceptance line of phases R1 to R8, the test that proves it. A person builds, runs, schedules, and reads a report in a validation session, with a screen reader in one of them; the cards that await N4 close with the record of that session, or stay open with what the session found. |

**The seven rules and Koha migration.** Four cards write: `RS5-05` (which reports are pinned to the manager's page), `RS6-01` (ownership and groups), `RS6-03` (kept results), and `RS6-04` (schedules). Each has its migration, numbered by the lane that holds the queue at the time, writes through the writer thread, and shows in History. From Koha come the names of the report groups (`RS6-01`) and the list of saved reports with their destinations (`RS7-05`); saved SQL is not run and not converted by machine, and the schedules of a Koha, which live in the task scheduler of its server and not in its database, are named in the switch list as not readable. Rule 3 (search) applies to the library of reports: a report of the institution is found by name and group. Rule 5 applies to `RS7-05` as reconciliation with the oracle copy.

| # | Pull requests | Lane | Reversal |
|---|---|---|---|
| `RS5-01` | 2: the chart in the definition and one series; a second group as series | E | A definition without a chart is unaffected |
| `RS5-02` | 1 | E | A link on a cell; the report is unchanged |
| `RS5-03` | 2: Items and records; patrons | E | The send point is a registry; removing an entry removes one destination |
| `RS5-04` | 1 (one migration, not foreseen here: no exception was a row of its own, and no sign-in was recorded) | P | Each is a set of entities |
| `RS5-05` | 1 (one migration) | E | The page reads saved reports; removing it, with the table of the pinned ones, changes none |
| `RS6-01` | 2: ownership and groups (one migration); the library screens | P | A personal report is unaffected |
| `RS6-02` | 1 | P | The permission is additive |
| `RS6-03` | 2: keeping and opening (one migration); validity and anonymization | P | Nothing is kept unless asked |
| `RS6-04` | 2: the schedule (one migration); the task screen and the missed run | P | A report without a schedule is unaffected |
| `RS6-05` | 2: an account and e-mail; a destination of the institution | P | A schedule with no delivery keeps its result only |
| `RS6-06` | 1 | P | A report not marked for it does not answer |
| `RS7-01` | 1 | S | A record |
| `RS7-02` | 2: the published relations and joins; personal relations as choice 3 says | S | The present SQL mode answers until the first pull request merges |
| `RS7-03` to `RS7-05` | 1 each | S | Each adds to what exists |
| `RS7-06` | 1 or more, one per official form | S | Templates |
| `RS8-01` to `RS8-03` | 1 each | S | Tests and records |
| `RS8-04` | 1, and the session | This section's coordination | A record |

| Lane | Subject | Cards, in order | Hot files |
|---|---|---|---|
| E | Results | `RS5-01`, `RS5-02`, `RS5-03`, `RS5-05`, after `RS3-06` | The result page, the Studio blocks of `main.ftl` and `elzevir.css`, `staff-screens.json`, `e2e/` |
| P | Institution and delivery | `RS5-04`, then `RS6-01` to `RS6-06`, after `RS4-09` | The report library, `schema.rs` and the rewind files, `personal-data.json`, the choice registry, the scheduler, `api.md` |
| S | SQL, the switch, and qualification | `RS7-01` to `RS7-06`, then `RS8-01` to `RS8-03`, after `RS2-06` | `crates/elzevir-app/src/reports/`, `crates/elzevir-store/src/reports/`, the Koha migration reading, the [reports specification](../specs/operations/reports.md) |

Lane E starts `RS5-01` when its cards of phase R3 are on `main`, even before phase R4 ends; `RS5-02` and `RS5-03` wait for `RS4-02`. Lane P's `RS6-04` waits for `W4-06`; if wave 4 has not delivered it when the lane reaches the card, the lane goes on with `RS6-06` and comes back. Every card that adds a screen declares it in the staff screen registry with its hub, every card states its exit class, and every card that touches the interface answers the ten interaction questions.

Done when: the 21 cards are on `main` at their exit class, the matrix of `RS8-04` has no line without a test, and the session with people was held. Only then is the Report Studio called complete.

#### Copy cataloging: servers, search, panel and discovery (ADR 0032)

Paulo approved the plan on 2026-12-22, with the seven choices recorded in [ADR 0032](../adr/0032-copying-records-from-other-catalogs.md). The behavior is in [copy cataloging](../specs/catalog/copy-cataloging.md). The lane runs beside the waves and changes none of their cards. Each phase can be the last one without leaving anything half done.

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `CC1-01`, merged | The Z39.50 and SRU clients bring the whole page, read indefinite lengths, and keep the name lookup inside the deadline | — | — | N2 |
| `CC1-02`, merged | UNIMARC records from Z39.50 and SRU | `CC1-01` | — | N2 |
| `CC2-01`, merged | The list of servers in the database, with its commands and the entry of `elzevir.toml` | — | `ADR 0032` | N2 |
| `CC2-02`, merged | The screen of servers: create, edit, test, hide, filter, and mark | `CC2-01` | — | N2, awaiting N4 |
| `CC2-03`, merged | Import and export of lists, and Koha's `z3950servers` in the switch | `CC2-01` | — | N3 for the migration; N2 for the rest |
| `CC2-04`, merged | Passwords and settings per server | `CC2-02` | — | N3 for the query; N2 for the rest |
| `CC3-01`, merged | One search as one job, with limits, answers as they arrive, and Stop | `CC2-01` | — | N2, awaiting N4 |
| `CC3-02`, merged | Automatic pause, pace per provider, and the health of the servers | `CC3-01` | — | N2 |
| `CC3-03`, merged | Kept answers, the search fields Koha has and Elzevir lacks, and the profile of each server | `CC3-01` | — | N3 for the query; N2 for the rest |
| `CC4-01`, merged | Repeated results joined and ordered by completeness | `CC3-01` | — | N2, awaiting N4 |
| `CC4-02`, merged | The suggested Work, and only the Instance | `CC4-01` | — | N2, awaiting N4 |
| `CC4-03`, merged | Comparison, completing fields, only the Work, and the Item draft | `CC4-02` | — | N2, awaiting N4 |
| `CC5-01`, merged | RDF/XML read, and BIBFRAME over SRU | `CC4-02` | — | N2 |
| `CC5-02`, merged | A record by its address; Open Library and Crossref as last resorts | `CC5-01` | — | N2 |
| `CC6-01`, merged | The command that collects, normalizes and tests, and the starting list | `CC2-03`, `CC3-02` | Paulo sees the list of servers it will ask | N2 |
| `CC6-02`, merged | Discovery from the screen, with pause, resumption and review | `CC6-01` | — | N2, awaiting N4 |

| # | Accepted when |
|---|---|
| `CC1-01` | The probe that lost records brings the 20 of the page; what a server never sends is counted on the screen. |
| `CC1-02` | A simulated UNIMARC record becomes a draft with every field the [UNIMARC table](../specs/catalog/unimarc.md) covers, and keeps the record received. |
| `CC2-01` | Migration, permission, and History are tested; the servers of a file enter once and a second start adds none. |
| `CC2-02` | The whole screen works by keyboard; two people editing one server get the conflict notice. |
| `CC2-03` | A list exported and imported comes back equal, with no password in the file; every column of `z3950servers` is brought or named in the report. |
| `CC2-04` | The password never returns to the screen, an export, a log, or an error; the authenticated Init and the replaced attributes match Koha's request. |
| `CC3-01` | With 20 simulated servers, a slow one delays no other and at most 6 are asked at a time; Stop closes the open ones. |
| `CC3-02` | Each line of the specification on pauses, pace and misconfiguration has a test with a simulated clock. |
| `CC3-03` | A repeated search sends nothing outside; the requests for each new field match Koha's. |
| `CC4-01` | Nine simulated records become three lines, with a contradiction in year or title kept apart. |
| `CC4-02` | A translation and a namesake are never linked by themselves; the Instance goes under the chosen Work and the Work does not change. |
| `CC4-03` | Completing erases nothing and respects `row_version`; the origin of a Work brought alone is kept. |
| `CC5-01` | Work and Instance arrive separate from a recorded answer; a DTD, an oversized or a too deep document is refused; the parser has a fuzzing target. |
| `CC5-02` | An address on the internal network is refused; the limits of each service are kept under a simulated clock. |
| `CC6-01` | The same input gives the same file; no test uses the network; a server that finds everything or nothing is refused. |
| `CC6-02` | A restart in the middle resumes where it stopped; nothing enters use without a mark. |

**Migrations.** Six, numbered in the common queue: the servers (`CC2-01`, 267), their logins (`CC2-04`, 299), their health and the exceptions of the library's own network (`CC3-02`, 318 and 330), the index of the Works with no Instance (`CC4-03`, 365), and the last discovery (`CC6-02`, 381).

**Added on the way** (Paulo, 2026-12-25): the ISBN agency of Brazil among the last resorts, and a starting list that the workflow `public-servers.yml` refreshes every month and a library can read between two versions ([copy cataloging](../specs/catalog/copy-cataloging.md), items 35e and 40b to 40f). The addresses of the old directories are not asked yet.

**Points of contact.** `X-03` and `W4-17` keep what Elzevir's own servers still lack. `W3-10` uses this search: whichever of it and `CC3-01` comes second adapts to the first. The assistant and the capture station by photograph keep using the `DraftSource` port. `CC2-04` reuses the secret file of ADR 0028.

#### Permanent archive (2026-12-24)

> Status: **approved** by Paulo on 2026-12-24, after the study he asked for, read against `main` at `5b747f874`. The study is written in Portuguese and stays outside the repository; this section holds its decisions. No code exists yet, and each ADR below still needs his approval.

A library that also keeps a permanent archive describes its fonds, series, files, and documents in Elzevir, as archives do today in AtoM, with one search for the public. The catalog does not change: an archival unit has no Instance and no Item, and an archive is not BIBFRAME.

**When.** After the rest of this roadmap: the stable version and `U-05`, then the full review of the frontend, then the optimization work (Paulo, 2026-12-24). `U-05` comes first because both change the deposit and OAI-PMH. Nothing here holds the release candidate or the stable version.

**Decisions.**

1. **A domain of its own, beside the catalog.** Its tables follow a profile of RiC-O that covers NOBRADE, and its forms follow NOBRADE; outside Brazil the same model shows the names of ISAD(G). The BIBFRAME core gains no field. The whole RiC-O vocabulary is kept as extracted data, to check what is exported.
2. **Permanent archive only.** Records in current and intermediate use, with their retention schedules and disposal, stay out.
3. **On and visible in every installation.** Elzevir is a complete system, so the module does not come hidden. It has its own hub on the home and in the menu, and its own scope in the search bar of the staff and of the OPAC. The switch stays in Administration, as an administrative option and a way back. The module switch of pull request #1920 (`W7-01`, ADR 0038) has modules off by default; this module uses that mechanism and is the exception to that default.
4. **A draft or a restricted unit stays protected in every public output**, with the module on, off, or on again. Every unit starts as a draft, and publishing is an act of its own, with its own permission.
5. **Inheritance is computed when read, never copied.** The strongest restriction among a unit and everything above it wins, and doubt closes. An empty context (creator, history, custody) shows the one from above, marked as such.
6. **What the public sees of a restricted unit** is that it exists, the reason, and the end date; it is hidden when its own title would reveal what is protected. When the term ends, the unit goes to a review list. Nothing opens by itself.
7. **Names are shared with the catalog.** A creator is an authority like any other, and correcting a heading shows the fonds it reaches. A name found only in a restricted unit stays as text of that unit and does not become an authority, because every staff member sees the list of authorities.
8. **One search box, one index more.** The archive has its own Tantivy index. A search over everything shows sections with their totals, not one mixed ranking.
9. **Digital files are kept, checked, and exported.** Elzevir does not claim to be a trusted digital repository.
10. **Names on screen.** The hub is `Arquivo permanente` and the public scope is `Fundos e documentos`, because `arquivo` already means a computer file in the pt-BR interface. A public archive with an archivist validates the module; Paulo chooses it before `AR-1`.

**What changes in the interaction specification, §22 (`T-DOC-14`).**

- Item 18: the ten hubs become eleven. The new one comes after Repository, in the teal of technical services.
- Item 7: the staff scope is a fixed one, on every screen, as Repository's is, and not a scope of one hub.
- Item 13 stays: no entry without a destination. The hub and the staff scope enter with `AR-1` and the public scope with `AR-2`. With nothing published, the public scope opens a page that says so and leads to the catalog.
- Every staff account may consult the archive. Describing, restricting, seeing what is restricted, and publishing are permissions.

**What serves and what is missing.**

| Need | Today | Work |
|---|---|---|
| Names, subjects, places | `agents` and `subjects` serve | An archival profile for creators (ISAAR(CPF)); `authority_relations` accepts only `related` |
| Bytes of the files | `repo_objects` has no owner and serves | `repo_deposits.instance_id` is required and unique; a deposit needs two kinds of owner |
| Access | The OPAC visibility views are the pattern | Restriction that descends a tree; access per file beyond `public` and `staff` |
| Labels and OAI-PMH | Both start from the Item or the Instance | Archival fields for labels; identifiers and a set for units |
| Donations | `donors` can be erased on request or by term | A provenance record that is never erased |
| Tree, containers, custody | Nothing | New, in a crate below `elzevir-app` for rules and formats |

**Cards.** Each is a phase of several pull requests, detailed here before it opens. The study estimates 50 to 100 small pull requests in all.

| # | Task | Depends on | Before code | Exit class |
|---|---|---|---|---|
| `AR-0` | Decisions: the ADRs, the interface rules, and one real fonds described on paper with an archivist | The order above; `W7-01` | `T-ADR-19`, `T-ADR-20`, `T-DOC-14`, `T-MED-06` | Not applicable: documents and measures |
| `AR-1` | Description for the staff: hub, staff scope and index, tree, NOBRADE form, authorities, History, and permissions | `AR-0` | The archive that validates is chosen | N2, awaiting N4 |
| `AR-2` | Restriction, publishing, the public pages, and the public scope | `AR-1` | — | N2, awaiting N4 |
| `AR-3` | Coming from AtoM: its CSV, and EAD 2002 in and out, with preview and undo | `AR-2` | — | N2 |
| `AR-4` | Entries, custody, containers, shelves, and their labels | `AR-1` | — | N2, awaiting N4 |
| `AR-5` | Digital documents: the deposit with two kinds of owner, and access per file | `AR-2`, `U-05` | `T-ADR-21` | N2, awaiting N4 |
| `AR-6` | Outputs: the finding aid in PDF, OAI-PMH, EAD 4, RiC-O, and EAC-CPF | `AR-2`, `W4-17` | — | N2 |

| # | Done when |
|---|---|
| `AR-1` | A fonds of five levels is described with the keyboard alone and the seven required elements of NOBRADE are checked. A cycle, or a child above its parent, is refused with the reason. Nothing of the archive shows to the public |
| `AR-2` | Restricting a series removes it and everything under it from every public output in the next answer, with the index late or up to date. One test walks every public route the web crate declares, with a draft and with a restricted unit, and again after the module is switched off and on; a new route with no rule makes it fail |
| `AR-3` | An export of a disposable AtoM goes in and comes back, with the list of what did not fit. Everything enters as a restricted draft, since AtoM's CSV does not bring its rights records. 100,000 rows enter with eight desks at work, inside the desk budget |
| `AR-4` | From a file one reaches its box and its origin, and back. Erasing a donor of the library changes no provenance |
| `AR-5` | A full backup and restore passes with 100,000 digital files (today `MAX_OBJECTS` is 8,192). A restricted file is refused on every route |
| `AR-6` | Each output is valid against its official schema and holds only what is public. A unit restricted after a harvest is answered as deleted |

- **ADRs:** `T-ADR-19`, the archival domain beside the BIBFRAME core; `T-ADR-20`, access restriction across every output; `T-ADR-21`, a deposit with two kinds of owner. They take the next free number when written.
- **Measure:** `T-MED-06`, the tree and the index with one million units, in Rust and with the project's SQLite. The study measured only a synthetic base outside Elzevir: restricting a section of 30,061 descendants wrote one row, and rewriting each descendant took 68 ms of the single writer.
- **Session with people:** `T-N4-A`, an archivist does the whole work, from the entry to the public consultation.
- **Parity:** there is no N3. None of the 296 tables of Koha 26.05 (`data/koha-26.05/tables.json`) is one of archival description. A disposable AtoM is the reference for import and export only.

**Rules for every card.** Imports go in slices of 50, as [record batches](../specs/catalog/record-batches.md) do. New tables have no `WITHOUT ROWID`, no counter kept on a parent, and no physical deletion of a unit, which also leaves the way to Turso open. AtoM is AGPL-3.0: its documentation, column names, and exported files may be used, and nobody, agents included, reads or translates its code.

**Before a library uses it in production:** the walk of `AR-2` passes; with one million units a public page answers with p95 under 100 ms; with the module on and empty, the OPAC answers as fast as before; switching it off removes the hub, the scopes, and the addresses, and switching it on again opens nothing that was a draft or restricted; `T-N4-A` was held; and the institution reviewed its reasons and terms of restriction with its own legal advice.

**Reversal.** Switching the module off hides it and keeps the data. An import is undone by its batch. The rewind of a migration refuses while there is an archival unit.

#### Points of contact with the universal import v4 track and the fronts in progress

The import track keeps its own numbering and runs as a parallel lane beside waves 1 to 3 (G-06):

| Point of contact | Rule |
|---|---|
| Step 0 (B-01, B-03, B-04) | At the opening of wave 1, with group 1.0 and before `W1-10`: these are permission and exposure failures, the first order criterion |
| `W1-10`, `W1-10-E` and `T-ADR-02` | Before step 4p, the blind evaluation that closes phase 4 (D6) |
| Step 4m (lineage of an import) | Before `W3-06` (undoing an imported batch) |
| Step 4n, patrons | After `W2-09` (personal data marked at the source) |
| Steps 5 and 6 | Step 5 after 4p, where `X-04` enters; 6a to 6c from 2026-12-25, 6d with the Beta and the pilot cutover |

The terminal panel and the AI assistant keep their own lanes outside the waves. The panel touches `W1-11` (restore through the same administrative channel) and `W4-05` (the health screen shows the librarian what the panel already shows the administrator). The assistant touches `W1-1` (guided search opens the OPAC search and inherits its visibility rule) and `W3-10` (serial processing uses the draft sources). Its plan is [ADR 0028](../adr/0028-one-assistant-with-typed-tools.md), with stages E1 to E9 (Paulo, 2026-12-21); its reports stage waits for the engine of ADR 0027. The copy cataloging lane (ADR 0032) also stays outside the waves; its points of contact are in its own section above.

#### Product maturity milestones

Three questions are kept apart. **Maturity** is the state of the product, answered by the criteria below. **Cutover** is whether one library may switch now, answered by the rehearsal on its own data and by Paulo. **Offer by segment** is for which kind of library the product declares itself ready. The pilot library switches on a **beta**: the stable version needs real production, which only exists after the cutover. Every number below is a starting point that Paulo may adjust to the pilot (G-02).

**Severity.** The scale holds for audit findings, failures found in a session with people and failures reported from production. Whoever finds a failure classifies it; only Paulo downgrades it. A P0 or P1 stops holding a milestone only through a fix with proof or a written and justified downgrade. A failure in a required parity area is at least P1 until it is fixed or recorded as an approved deviation in `docs/known-deviations.md`.

| Severity | Definition |
|---|---|
| P0 | Loses or corrupts data; exposes personal data; computes money wrongly; stops the desk; prevents recovery |
| P1 | A daily function is wrong, unreachable or refused with no workaround; an unapproved divergence in a required parity area; a scan lost at the desk; a control that promises and does not act on money or patron blocks |
| P2 | A function is wrong or missing with an acceptable workaround; slowness beyond the budget that does not stop work; text that misleads |
| P3 | Finish: alignment, wording, order, a missing shortcut where the mouse works |

**Milestones.** A1 and A2 are internal; Beta and Stable change what is promised to a library. Version numbers follow G-03.

| Milestone | Meaning | Content | Version |
|---|---|---|---|
| Alpha (today) | Being built; nothing is promised to a library | Phases 0 to 11 | `0.1.0-alpha.N` |
| **A1** | What exists can be reached, does not lie and does not expose | Wave 1 and `T-E8` | `0.1.0-alpha.N`, with a milestone note |
| **A2** | The working day of the pilot is whole in the product | Wave 2 | `0.1.0-alpha.N`, with a milestone note |
| **Beta** | A real library may switch, with the project beside it | A2, `W3-01` and criteria B1 to B12 | `1.0.0-beta.N` |
| **Release candidate** | The scope of the stable version is closed; only fixes enter | Waves 3, R and 4, `Q-01`, `T-E10`, `T-CONF-01` | `1.0.0-rc.N` |
| **Stable** | Any library of the declared segments may adopt on its own | Criteria S1 to S12 | `1.0.0` |
| After stable | New segments, the Block B items reopened, and the permanent archive | Enabler U, wave 6, conditional items, `AR-0` to `AR-6` | `1.x` |

**A1.** (1) The 26 items of wave 1 are on `main` at their exit class. (2) The audit probes the wave fixes run inverted in CI. (3) No P0 finding of the audit is open. (4) `T-E8` is closed: the Koha reference and the oracle are on the same version, and the recorded scenarios were recorded again or checked. (5) The screen registry exists and `check-entries` fails for a page route without home, permission, name in both languages and return. (6) The choice registry and the single policy resolution exist, with the first choice wired at the desk, in the OPAC and in SIP2. (7) `T-DOC-01` to `T-DOC-04`, `T-DOC-10` and `T-ADR-01` are on `main`. (8) Session `T-N4-1` was held or has a date, and the exit report lists what still awaits N4. Performance at volume and the functional completeness of the desk are not A1 criteria: they enter with the Beta and with A2.

**A2.** (1) The 37 items of wave 2 are on `main` at their exit class. (2) The whole top bar and patron card scripts run in `e2e/` with no lost scan and with the focus in the right field after each operation. (3) The permission split of `W2-06` took access from nobody: a comparison of allowed routes per profile, before and after, shows no loss. (4) Every parity item of the wave has a scenario recorded on the aligned reference. (5) No circulation rule kind shows as active without deciding: each of the 45 visible kinds either decides or is marked "stored, no effect yet" with the condition for taking it up again. (6) The performance budgets below hold on the benches, with a synthetic base of 100,000 patrons. (7) No P0 or P1 finding of the audit is open in circulation, patrons, accounts and notices. (8) Session `T-N4-2` has a date.

**Beta.**

| # | Criterion |
|---|---|
| B1 | Scope: milestones A1 and A2, and `W3-01` on `main` |
| B2 | Zero P0 and zero P1 open, from any origin; every open P2 has a written workaround |
| B3 | Every scenario suite of the required parity areas passes against the aligned reference; `cargo xtask check-deviations` passes; every deviation has a recorded approval |
| B4 | Sessions `T-N4-1` and `T-N4-2` were held; no daily journey of the pilot ends "not completed"; every P0 or P1 found in them was fixed and checked again |
| B5 | The recovery rehearsal (`W1-11`) ran on a real machine: backup, simulated loss, restore and integrity check, and the restore reported where the previous copy is. The time and the maximum loss were measured and written down |
| B6 | The performance budgets hold at the scale of the pilot, including the desk at real volume (gap G11 of [gaps.md](../specs/migration/gaps.md)) |
| B7 | Security and privacy: `W1-17`, `W1-18`, `W1-1`, `W2-06`, `W2-09`, `W2-26` and `W2-27` on `main` and proven; `cargo deny check` passes; no secret or personal data in logs, reports or diagnostic copies |
| B8 | The Phase 6 rehearsal was run again on the beta candidate, with a current copy of production, on Paulo's machine: `switch-from-koha` end to end with no manual step; `verify-koha` with zero unexplained difference; `parity-koha`, `desk-day`, `pull-koha`, `due-notices-koha` and `auto-renew-koha` equal or with a listed cause; the production count of task 11.0; gaps G1 to G11 closed with proof or accepted in writing; the three-list preference report (`W1-3`) read and accepted |
| B9 | Operations: clean installation from the published installer on Linux and Windows; an update from one version to the next without intervention, with the database migration applied and the service back; scheduled backup running; the state of the writer, the index and the effect queue in view |
| B10 | The checks of "Before opening a PR" pass on `main`; `check-entries` and `check-terms` exist and pass; the `e2e/` scripts of waves 1 and 2 run in CI; no test disabled or ignored to pass |
| B11 | Written commitment to data: from the beta on, every schema change migrates automatically from any earlier beta, no update requires importing again, and a backup of one beta restores on the next; an update test from the first beta runs in CI |
| B12 | The daily journeys of the pilot are completed with the keyboard alone and with a screen reader; `cargo xtask check-fluent` passes; none of those screens shows English text in pt-BR |

**Pilot cutover.** A beta says the product is ready for a switch; the cutover is the switch of one library and has its own criteria. (C1) The product is in Beta. (C2) The rehearsal of B8 used a copy taken at most two weeks before the date. (C3) The "what does not come" report (`W3-01`) and the preference report were read with the library's staff, and each loss was accepted or has a date. (C4) A written way back: for how many days production Koha stays intact and read-only, which signal triggers the return, what is lost by returning and how to apply it again. Elzevir never writes to Koha. (C5) The desk staff did session `T-N4-2` or an equivalent one. (C6) A direct channel with the project for the first two weeks, and a daily backup that is checked. (C7) The date is chosen by Paulo and the library, outside a peak period.

**Release candidate.** From the first release candidate on, only fixes enter; a new item goes to `1.x`. (RC-1) Waves 3, R and 4 and `Q-01` are on `main`. (RC-2) `T-E10` is closed: every Koha preference ended as a choice, a declared fixed value, deferred with its condition, or out by architecture, and `cargo xtask check-sysprefs` passes. (RC-3) `T-CONF-01` is at 100%: every screen of the registry answers the ten interaction questions. (RC-4) Zero P0 and zero P1 open. (RC-5) The update from beta to release candidate runs without intervention on the pilot's installation.

**Stable.**

| # | Criterion |
|---|---|
| S1 | Scope: waves 1, 2, 3, R and 4 and discharge (`Q-01`) complete; RC-1 to RC-5 met |
| S2 | With `T-E10` closed, the rate of functional richness against Koha is published with its method: how many preferences and functions of the applicable set have an equivalent, how many are a declared fixed value and how many are out by architecture. The rate is read against the guiding ambition above and replaces no other criterion |
| S3 | Zero P0 and zero P1 open; every open P2 is listed in the release notes with its workaround |
| S4 | Parity as in B3, and every open deviation has an owner and a destination: fixed in `1.x`, or kept for good with the reason |
| S5 | The pilot has run in production for at least 8 weeks on a beta or a release candidate, covering a month-end; no P0 in the last 4 weeks; no P1 open; no data loss in the whole period |
| S6 | A restore exercise from a real backup of the pilot, on a separate machine, with the time to return and the maximum loss measured and published |
| S7 | Every journey of the declared segments is in N4, validated by at least three people per segment who did not take part in development; sessions `T-N4-1`, `T-N4-2`, `T-N4-3`, `T-N4-R` and `T-N4-4` were held |
| S8 | A second library, or a clean installation by someone outside the project, went from the installer to the first checkout with the published documentation alone |
| S9 | `T-MED-05` done: the budgets hold at the largest declared scale, on Linux and Windows, on the published architectures |
| S10 | A security review aimed at the boundaries (session, permissions, patron boundary, external input limits, protocols) with no high finding open; parser fuzz targets run clean for a set time; `cargo deny check` clean |
| S11 | Three consecutive updates applied on the pilot by the updater, without intervention and without rollback |
| S12 | Published commitments: the version policy, the stability of `/api/v1` and its OpenAPI contract, automatic database migration between any `1.x` versions, the backup format, and for how long a version receives fixes |

The stable version comes after wave 4 (G-04). It does not require enabler U, wave 6, the conditional items or the horizon.

**Performance budgets.** An optimization enters only with a bench that shows the gain in the same pull request. A budget that is exceeded is P2 when there is a workaround and P1 when it delays the desk.

| What | Budget | Gates from |
|---|---|---|
| Desk operation, on the server | p95 under 50 ms with 8 desks and a batch in progress | A2 |
| Checkout and check-in at real volume | p95 under 25 ms (gap G11) | Beta |
| Staff page, on the server | p95 under 100 ms with 100,000 patrons | A2 |
| Card number scan | Under 5 ms at the three database sizes | A2 |
| Home page and module page | Within the page budget with 100,000 open loans (`T-MED-02`) | A1 |
| Patron card | Does not grow with the database (`T-MED-03`) | A2 |
| Lists | The response is bounded by the page, not by the database, with 10,000 rows | A2 |
| Desk sequences | No lost scan; focus in the right field after each operation; fewer keystrokes than today in each measured sequence | A2 |
| Public search | p95 under 50 ms, record under 30 ms (already met; must not regress) | Now |
| MARC import | The repository target: 2,000 records per second with the index (gap G10) | Checked in B8 |

**Offer by segment.** A segment is declared served when its list is complete and its N4 session was held. The declaration takes concrete form in the segment profile of `W4-19`.

| Segment | Needs, beyond the core | Declared served |
|---|---|---|
| Single-branch public library (the pilot) | Waves 1 and 2 for the cutover; waves 3 and 4 to adopt without the project beside it | Beta for the pilot; Stable for any |
| Branch network | Enabler R | Stable |
| Special library | Waves 3 and 4 | Stable |
| School library | Wave 2; `X-02` after the legal review; `X-04` when the school comes from one of those systems; the "no fines" profile of `W4-19` | After stable, when `X-02` closes; before that, with a stated reservation |
| University library | Enabler U, `Q-01` and `W6-01` | `1.x` |

**Declaring a milestone.** The session that closes the last item writes a milestone report with one line per criterion: met, not met, or met with a reservation, each with its evidence. Paulo decides; no agent declares a milestone. A reservation holds only when written in the release notes, and there is no reservation for a P0. When a P0 appears after a milestone was declared, a fix is published; the milestone is not withdrawn, and the next one cannot be declared while the failure exists.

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
