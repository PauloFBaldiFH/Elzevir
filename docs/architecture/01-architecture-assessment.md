# Elzevir: architecture assessment and reconstruction plan

> Status: proposal for discussion (conceptual phase, no implementation yet).
> Date: 2026-11-12.
> Scope: assess the proposed stack, identify risks, suggest practical adjustments, and define the workflow for reconstructing Koha in Rust.

## 0. Executive summary

The chosen stack (Rust, tokio, axum, Askama + HTMX, SQLite in WAL mode, Tantivy) is **a good fit** for a fast system that is simple to deploy and maintain. I recommend keeping nearly all of it.

The project's real risks lie in these four areas:

1. **License.** **Decided:** Elzevir is **GPLv3** (GPL-3.0-or-later), the same license as Koha. This avoids legal conflict when studying the Koha code in the repository. The "clean reconstruction" method (§3) still applies for technical quality rather than a legal requirement.
2. **BIBFRAME 2.0 as the core.** This is a good direction, but BIBFRAME is an RDF vocabulary (a graph), and the MARC → BIBFRAME → MARC conversion **loses information**. I propose a *typed relational domain model inspired by BIBFRAME*, with the original MARC record retained to ensure faithful export (see §2.5).
3. **Scope.** Koha has 303 tables, ~935 system preferences, and ~110 groups of REST endpoints. Rewriting all of it would take years. The project needs an MVP with a fixed scope and clearly defined phases (see §5).
4. **Rust's MARC ecosystem is thin.** There is no mature crate for UNIMARC, and MARC-8 / ISO 5426 (legacy encodings) are common pitfalls. We will need our own `elzevir-marc` crate, with fuzzing and round-trip tests.

I also propose three additions beyond the original plan that I think will determine adoption: **a Koha → Elzevir migrator**, **differential tests against a real Koha instance** (Koha becomes a behavior oracle), and **SIP2 + Z39.50/SRU** early in the roadmap because real libraries rely on them.

---

## 1. What is currently in the repository

| Path | Contents | Notes |
|---|---|---|
| `koha/` | Koha 26.06.00.052 source code (Perl, TT templates, `.t` tests, OpenAPI) | GPLv3. A good reference, subject to §3 on licensing. It will be replaced with the latest stable release (26.05.05) and moved to `reference/` (see [04](04-decisions.md)). |
| `Data/*.html` | Captures of Koha staff pages | Useful for mapping screens and workflows. |
| `Data/kohastructure.sql` | Koha database schema (303 `CREATE TABLE`) | A domain reference only. Design the model independently. |
| `Data/mandatory/sysprefs.sql` | ~935 system preferences | Koha's largest source of accidental complexity. |
| `Data/localization/` | Localization data | |

Recommendation: move `koha/` and `Data/` to a separate reference repository such as `elzevir-reference`, or to a `reference/` directory clearly outside the Cargo workspace. This reduces repository size (168 MB today), separates "ours" from "theirs," and makes the discipline in §3 easier to follow.

---

## 2. Stack assessment by component

Key: ✅ keep · ⚠️ keep with adjustments · ❌ replace

### 2.1 Rust ✅

It suits the goal: predictable performance, a single binary, no GC, and a type system that helps model circulation and cataloging rules (impossible states become impossible types).

Coding discipline from the first commit:

- `thiserror` in libraries and `anyhow` only in binaries.
- `#![forbid(unsafe_code)]` in all domain crates.
- `clippy -D warnings`, `rustfmt`, `cargo-deny` (licenses and vulnerabilities), and `cargo-machete` in CI.
- Pin the MSRV and track `Cargo.lock` in version control.

### 2.2 tokio + axum ✅

The ecosystem's de facto standard, mature and fast. Points to watch:

- **SQLite is synchronous.** Every database call must run off the runtime threads (`spawn_blocking` or a dedicated thread). See §2.4.
- Use `tower-http` for compression, timeouts, body size limits, tracing, and security headers.
- Sessions with `tower-sessions` (SQLite store), with CSRF on every HTMX form.

### 2.3 Askama + HTMX ⚠️

A good combination for a library system made mostly of forms and tables: server rendering, templates checked at compile time, very little JavaScript, and a fast OPAC that search engines can index.

Adjustments:

- **Internationalization.** Askama has no built-in i18n. Koha supports dozens of languages. I propose **Fluent** (`fluent-rs`) with a template function `t("chave")`. Start with English as the primary language, then Brazilian Portuguese, with other languages later (decided, see [04](04-decisions.md)).
- **Rich screens.** The cataloging editor and circulation desk need more involved interactions (keyboard shortcuts, continuous barcode scans, repeatable field editing). Allow small JavaScript "islands" for these (vanilla JS Web Components or Alpine.js), without an SPA framework.
- **Accessibility.** The OPAC should target WCAG 2.2 AA from the start, which costs much less than fixing it later.
- Askama recompiles on every template change. For fast UI iteration, consider `cargo-watch` / `bacon` and keep templates small and composed of components.

### 2.4 SQLite in WAL mode ⚠️

For a single library or small network, SQLite is **faster** than MySQL/PostgreSQL (no network or serialization) and much simpler to operate. Even a large library rarely exceeds a few dozen writes per second, well below what one SQLite writer can handle.

Limits to accept explicitly:

- **One writer at a time.** Address this in the architecture with a *read pool* (N connections) and **a single write connection** behind a queue (actor). Keep write transactions short and always use `BEGIN IMMEDIATE`.
- **One process, one machine.** SQLite offers no native replication or horizontal scaling. Use **Litestream** for continuous backup and recovery (WAL replication to S3/disk). SQLite may be insufficient for large consortia (dozens of libraries, millions of items, high availability).
- Required PRAGMAs: `journal_mode=WAL`, `synchronous=FULL` (Paulo, 2026-12-31, in place of `NORMAL`; [doc 05](05-implementation-decisions.md), §1), `foreign_keys=ON`, with tuned `busy_timeout`, `cache_size`, and `mmap_size`. Run `PRAGMA optimize` periodically.

**Driver decision.** I recommend **`rusqlite`** with our own thin layer in place of `sqlx`:

- Full control of PRAGMAs, transactions, and the single write connection.
- Lower overhead (`sqlx` with SQLite already uses a worker thread underneath).
- Repository tests against a real in-memory database compensate for losing compile-time SQL checks.

**Future portability.** I recommend postponing a joint SQLite and PostgreSQL abstraction because it doubles test costs. Keep that option open with standard SQL, portable key and date formats, and data access behind repository traits per aggregate.

**Money and dates.** Fines and fees are integer cents (`i64`), never `f64`. Use **`jiff`** for dates (correct time zones are essential for computing due dates with a holiday calendar).

### 2.5 BIBFRAME 2.0 as the internal core ⚠️ (the most important point)

This modern design sets Elzevir apart. It separates Work, Manifestation/Instance, and Item, aligns with linked data, and puts Elzevir ahead of Koha, which still uses MARC at its core. Four pitfalls remain:

1. **BIBFRAME defines an RDF vocabulary. A database schema is outside its scope.** Storing generic triples in SQLite (a homemade "triple store") would slow down simple queries and make the code hard to understand.
2. **The MARC → BIBFRAME → MARC round trip loses information.** Even the Library of Congress's official converters (`marc2bibframe2` and `bibframe2marc`) are lossy. Libraries **need** faithful MARC exports for union catalogs, copy cataloging over Z39.50, and transfers to other systems.
3. **FRBRization (grouping instances under one work) is difficult.** Doing it automatically on import introduces silent errors.
4. **UNIMARC has far fewer tools for converting to BIBFRAME** than MARC21 does.

**Proposal: "BIBFRAME in the model, MARC preserved at the boundary."**

- **Typed relational domain model inspired by BIBFRAME 2.0.** Persist Rust entities (`Work`, `Instance`, `Item`, `Agent`, `Concept/Subject`, `Contribution`, `Title`, `Identifier`, ...) in ordinary tables. Less-used properties go in a JSON column per entity to keep the number of tables manageable.
- **BIBFRAME for serialization only.** Export and import JSON-LD, RDF/XML, and Turtle from the model (crates `oxrdf`/`oxttl` or `sophia`).
- **Preserve the source record.** Each imported record keeps the original MARC (binary or MARC-in-JSON) and a "bag of unmapped fields." MARC export regenerates the fields the model understands, with the rest coming from the preserved record. Everything unedited exports losslessly.
- **Items are first-class relational entities.** Circulation relies on them constantly. They stay outside the graph.
- **v1: one Work per Instance.** Automatic merging is excluded. A tool for "merging works" comes later with human review.
- **Keep mappings together as data.** Version the MARC21 ↔ model and UNIMARC ↔ model mapping tables and test them with real examples. The LC's `marc2bibframe2` specification is a mapping reference (a US government product, so verify its license before reusing parts).
- **Order:** MARC21 first (more tools, more test data), then UNIMARC.

### 2.6 MARC21 / MARCXML / UNIMARC ⚠️

- **Our own `elzevir-marc` crate.** Rust has MARC21 options (`marc`, `marctk`, `marc-record`), but none covers UNIMARC, and MARC is central to interoperability. ISO 2709 is simple enough to keep under our control. Existing crates serve as comparisons in tests.
- **Legacy encodings:** MARC-8 (MARC21, blank at leader position 09) and ISO 5426/6937 (older UNIMARC). Many Brazilian collections have older records in these encodings. Import support belongs in the MVP.
- **Tolerant reads, strict writes.** Real records can be malformed (incorrect lengths, inconsistent directories). Import with per-record error reporting so the batch can continue.
- **MARCXML** with streaming `quick-xml`, so batches of millions of records need not be loaded into memory.
- **Fuzzing** (`cargo-fuzz`) for the parsers from the start.

### 2.7 Tantivy ✅

A good choice: it replaces Koha's Zebra and Elasticsearch with an embedded library, without an extra service. Adjustments:

- **SQLite is the source of truth. The index is derived and rebuildable.** Synchronize through a *transactional outbox*. Every catalog write records an event in `index_outbox` in the same transaction. A background indexer consumes the queue and commits batches in Tantivy. An interruption cannot leave inconsistent state.
- **Portuguese text analysis:** diacritic removal (ASCII folding), a Portuguese stemmer, and an "exact" field without stemming for titles and authors.
- **Facets** (author, subject, material type, language, year, library, availability).
- **Sort by call number** (CDD, CDU, LCC) with normalized sort keys, as Koha's `ClassSortRoutine` does.
- **Staff query language:** alongside simple search, provide field prefixes (`ti:`, `au:`, `su:`, `isbn:`) for catalogers.
- Availability (on loan / available) changes often. Keep it out of the text index or in a fast field updated separately, so every checkout need not reindex the record.

---

## 3. "Clean reconstruction" from Koha: method and license

### 3.1 The method

The premise is sound: **avoid translating Perl into Rust**. Translation would carry over 25 years of accidental decisions, and a translator (human or AI) reading legacy code tends to reproduce bugs and "invent" behavior. The robust approach is:

1. **Specify behavior.** Describe in our own words what each module does: its rules, states, edge cases, and messages.
2. **Specification sources in order of preference:** Koha manual and public documentation → use the interface (captures in `Data/`) → Koha tests (`reference/koha/t/`, ~850 `.t` files that explicitly describe edge cases) → consult Perl only to clarify specific questions, never as the basis for implementation.
3. **Koha as the oracle.** Start a real Koha (for example, `koha-testing-docker`) and run **differential tests**. Give both systems the same input and compare outputs (due date, fine calculated, hold queue position, exported MARC). This replaces guesswork with evidence and is the best defense against hallucinations.
4. **Simplify deliberately.** Every Koha system preference (~935) must justify its existence. Most become a sensible fixed default, typed configuration, or are discarded.

### 3.2 License: GPLv3 (decided)

Elzevir uses **GPL-3.0-or-later**, the same license as Koha ("version 3 or later"). Its text is in `LICENSE` at the repository root.

Practical consequences:

- **Studying Koha is permitted.** Reading the code and reusing ideas, mappings, message text, or excerpts presents no licensing problem. When anything comes directly from Koha, record the source in the commit or spec for courtesy and traceability.
- **The method in §3.1 still applies.** The rule to avoid translating Perl is technical. It avoids carrying accidental decisions and reduces invented behavior.
- **Dependencies:** MIT, Apache-2.0, BSD, MPL-2.0, and LGPL crates are compatible with GPLv3. Incompatible licenses such as Apache-1.1 and some "source-available" licenses must be blocked by `cargo-deny` in CI.
- **Use as a service:** GPLv3 does not require operators hosting Elzevir as a web service to publish modifications. If that matters later, AGPLv3 closes the gap, and GPL-3.0-or-later explicitly permits migration to AGPLv3.
- **Header:** every source file carries a short SPDX identifier: `// SPDX-License-Identifier: GPL-3.0-or-later`.

---

## 4. Proposed architecture

### 4.1 Overall shape: modular monolith, single binary

One `elzevir` executable serves the OPAC, staff interface, REST API, and background tasks with a data directory (`elzevir.db`, `index/`, `uploads/`). Installation consists of copying a binary and a configuration file. Vertical scaling and backup are simple.

Internally, the architecture is hexagonal. The domain knows nothing about SQLite, HTTP, or Tantivy.

```mermaid
flowchart TB
    subgraph Clientes
        OPAC["OPAC (público)"]
        STAFF["Interface da equipe"]
        EXT["Integrações: REST, SIP2, Z39.50/SRU, OAI-PMH"]
    end

    subgraph Elzevir["Binário elzevir"]
        WEB["elzevir-web: axum + Askama + HTMX"]
        API["elzevir-api: REST JSON + OpenAPI"]
        PROTO["elzevir-protocols: SIP2, SRU, OAI-PMH"]
        APP["elzevir-app: casos de uso / serviços de aplicação"]
        DOM["elzevir-domain: entidades e regras puras"]
        BF["elzevir-bibframe: modelo + RDF + mapeamentos"]
        MARC["elzevir-marc: ISO 2709, MARCXML, MARC-8, UNIMARC"]
        STORE["elzevir-store: repositórios SQLite + migrações"]
        SEARCH["elzevir-search: Tantivy + indexador"]
        JOBS["elzevir-jobs: fila em SQLite, agendador"]
    end

    DB[("SQLite WAL")]
    IDX[("Índice Tantivy")]
    LS["Litestream: backup contínuo"]

    OPAC --> WEB
    STAFF --> WEB
    EXT --> API
    EXT --> PROTO
    WEB --> APP
    API --> APP
    PROTO --> APP
    APP --> DOM
    APP --> BF
    BF --> MARC
    APP --> STORE
    APP --> SEARCH
    JOBS --> APP
    STORE --> DB
    SEARCH --> IDX
    DB --> LS
```

### 4.2 Cargo workspace

Start with a few crates and split when needed. Initial proposal:

| Crate | Responsibility | Depends on |
|---|---|---|
| `elzevir-domain` | Entities, value objects, and rules (circulation, fines, calendar). Pure, without I/O. | none |
| `elzevir-marc` | ISO 2709 and MARCXML reading/writing, MARC-8, UNIMARC, validation. | none |
| `elzevir-bibframe` | Bibliographic model, MARC ↔ model mappings, RDF serialization. | domain, marc |
| `elzevir-store` | SQLite repositories, migrations, writer actor, outbox. | domain |
| `elzevir-search` | Tantivy schema, pt/en analyzers, indexer, queries, and facets. | domain |
| `elzevir-app` | Use cases (checkout, check-in, batch import, ...), transactions, permissions. | all above |
| `elzevir-web` | axum routes, Askama templates, HTMX fragments, i18n. | app |
| `elzevir` (bin) | Configuration, initialization, CLI (`import`, `reindex`, `migrate`, `admin`). | all |

`elzevir-api`, `elzevir-protocols`, and `elzevir-jobs` are added in their corresponding phases.

### 4.3 MARC import data flow

```mermaid
flowchart LR
    A["Arquivo MARC21 / MARCXML / UNIMARC"] --> B["elzevir-marc: leitura em streaming"]
    B --> C{"Registro válido?"}
    C -- não --> R["Relatório de erros do lote"]
    C -- sim --> D["Detectar codificação e converter para UTF-8"]
    D --> E["Mapear para o modelo: Work, Instance, Items, Agents, Subjects"]
    E --> F{"Duplicado? regras de casamento: ISBN, ISSN, 035, controle"}
    F -- "sim, conforme política" --> G["Mesclar / substituir / ignorar"]
    F -- não --> H["Novo registro"]
    G --> I["Transação SQLite: entidades + MARC de origem + evento na outbox"]
    H --> I
    I --> J["Indexador lê a outbox"]
    J --> K["Tantivy: commit em lote"]
```

### 4.4 Other cross-cutting decisions

- **Authentication:** Argon2id passwords and SQLite sessions, then LDAP and OIDC/SAML (Koha has "identity providers").
- **Permissions:** simple RBAC (roles × permissions × library) in place of Koha's bitmask `userflags`.
- **Background tasks:** a queue persisted in SQLite (imports, email notices, overnight fine calculation, reindexing), without Redis or RabbitMQ.
- **Notices and receipts:** Askama/Fluent templates, SMTP through `lettre`, and HTML receipt printing.
- **Observability:** `tracing` with structured logs, Prometheus metrics, and a health endpoint.
- **API:** versioned REST JSON, with OpenAPI generated from code (`utoipa`).
- **Configuration:** TOML file + environment variables, typed with `serde`. Make preferences editable through the interface only when there is a real reason.

### 4.5 Performance targets (proposed, to validate)

Set numbers from the start so "high performance" can be verified. Test dataset: 1 million bibliographic records (the Library of Congress's open MARC files are suitable) and 2 million items.

| Operation | Target |
|---|---|
| Simple OPAC search, p95 | < 50 ms |
| OPAC record page, p95 | < 30 ms |
| Checkout / check-in at the desk, p95 | < 25 ms |
| MARC21 import | > 2,000 records/s, including indexing |
| Full reindexing | < 15 min for 1 million records |
| Idle memory | < 200 MB |

Measure with `criterion` (microbenchmarks) and a load test (`oha` or `k6`) in nightly CI.

---

## 5. Scope and phases

### 5.1 What stays out of v1

Acquisitions, serials, ERM, interlibrary loan (ILL), course reserves, label and patron card designers, point of sale, clubs, recalls, bookings, preservation, Mana KB, and free-form SQL reports. Each can return later through the same workflow in §6.

### 5.2 Phases

```mermaid
flowchart TB
    F0["Fase 0: Fundações<br/>workspace, CI, licença, ADRs, esqueleto axum, SQLite, migrações, i18n"]
    F1["Fase 1: MARC e modelo bibliográfico<br/>elzevir-marc, MARC-8, modelo inspirado em BIBFRAME, mapeamento MARC21, exportação sem perdas"]
    F2["Fase 2: Catálogo e busca<br/>Tantivy, outbox, OPAC, editor de catalogação, autoridades básicas"]
    F3["Fase 3: Usuários e circulação<br/>leitores, regras de circulação, calendário, empréstimo, devolução, renovação, reservas, multas, avisos"]
    F4["Fase 4: Interoperabilidade<br/>SIP2, Z39.50/SRU cliente e servidor, OAI-PMH, API REST, UNIMARC"]
    F5["Fase 5: Migrador Koha e piloto<br/>importar banco do Koha, rodar em paralelo numa biblioteca real"]
    F6["Fase 6: Módulos estendidos<br/>aquisições, periódicos, relatórios, etiquetas, ILL ..."]

    F0 --> F1 --> F2 --> F3 --> F4 --> F5 --> F6
    F2 -. "OPAC já utilizável só leitura" .-> P1(["Marco: catálogo público"])
    F3 -. "biblioteca pequena já pode operar" .-> P2(["Marco: MVP operacional"])
    F5 -. "substituto real do Koha" .-> P3(["Marco: 1.0"])
```

The **Koha → Elzevir migrator** (Phase 5) takes Elzevir from "interesting project" to "real alternative." Libraries will not switch if they must re-enter patrons, open loans, and history. The schema in `Data/kohastructure.sql` is the reference for that migrator.

---

## 6. Reconstruction workflow diagram

Each module (circulation, holds, fines, import, ...) follows this cycle. It ensures implementation avoids assumptions and every behavior has supporting evidence.

```mermaid
flowchart TB
    START(["Escolher próximo módulo do roadmap"]) --> S1

    subgraph Estudo["1. Estudo"]
        S1["Ler manual e documentação do Koha"]
        S2["Usar o módulo no Koha de referência e nas capturas de tela"]
        S3["Ler os testes do Koha do módulo: casos-limite"]
        S4{"Ainda há dúvida de comportamento?"}
        S5["Consulta pontual ao código Perl, registrando a dúvida"]
        S1 --> S2 --> S3 --> S4
        S4 -- sim --> S5 --> S4
    end

    S4 -- não --> E1

    subgraph Especificacao["2. Especificação"]
        E1["Escrever spec em docs/specs/: regras, estados, casos-limite, em nossas palavras"]
        E2["Decidir o que simplificar ou descartar: preferências, exceções históricas"]
        E3["Escrever cenários de aceitação: dado / quando / então"]
        E4["Gerar dados-oráculo: rodar os cenários no Koha e gravar as saídas"]
        E5{"Revisão da spec aprovada?"}
        E1 --> E2 --> E3 --> E4 --> E5
        E5 -- não --> E1
    end

    E5 -- sim --> D1

    subgraph Implementacao["3. Implementação"]
        D1["Modelar tipos e regras em elzevir-domain, sem I/O"]
        D2["Testes unitários e de propriedade do domínio"]
        D3["Repositórios SQLite e migrações"]
        D4["Indexação e busca, se aplicável"]
        D5["Casos de uso em elzevir-app"]
        D6["Telas Askama + HTMX e endpoints"]
        D1 --> D2 --> D3 --> D4 --> D5 --> D6
    end

    D6 --> V1

    subgraph Verificacao["4. Verificação"]
        V1["Cenários de aceitação passam?"]
        V2["Testes diferenciais contra o Koha batem com os dados-oráculo?"]
        V3["Metas de desempenho atendidas?"]
        V4["Revisão de código: clareza, erros tipados, sem unsafe"]
        V1 --> V2 --> V3 --> V4
    end

    V1 -- não --> D1
    V2 -- "não: bug nosso" --> D1
    V2 -- "não: diferença intencional" --> E2
    V3 -- não --> D3
    V4 -- "mudanças pedidas" --> D1

    V4 -- aprovado --> M1["Merge na main + atualizar spec e ADRs"]
    M1 --> M2{"Módulo completo para a fase?"}
    M2 -- não --> START
    M2 -- sim --> M3(["Demonstração da fase e próximo módulo"])
```

### Workflow rules

- **Implement only from an approved spec.** The spec defines the contract. Perl serves as a reference.
- **Every difference from Koha is intentional and documented** in the spec (the "Differences from Koha" section).
- **AI use:** give assistants the spec and scenarios as context and keep the Perl code out. This sharply reduces the likelihood of "disguised translation" and invented behavior.
- **Architectural decisions become short ADRs** in `docs/adr/` (context, decision, consequences).

---

## 7. Decisions

All decisions below were made on 2026-11-12. The complete record, including the remaining planning decisions, is in [04-decisions.md](04-decisions.md).

| # | Decision | Outcome |
|---|---|---|
| 1 | Elzevir license | **Decided:** GPL-3.0-or-later (see §3.2) |
| 2 | Target scale for v1 | **Decided:** one library or library networks (several branches per institution, up to ~20 branches and ~2 million items per SQLite database), plus several independent institutions per server |
| 3 | Where Koha code lives | **Decided:** `reference/` outside the Cargo workspace (may move to a separate repository later) |
| 4 | Formats | **Decided:** MARC21, MARCXML, and UNIMARC import and export, with BIBFRAME 2.0 as the internal model. MARC21 first, UNIMARC in Phase 4 |
| 5 | BIBFRAME depth | **Decided:** BIBFRAME 2.0-inspired relational model + original MARC record preserved, without an RDF triple store |
| 6 | SQLite driver | **Decided:** `rusqlite` with a single writer actor (dedicated thread) + read connection pool |
| 7 | v1 languages | **Decided:** English as the main language, then Brazilian Portuguese, with other languages later through Fluent |

## 8. Suggested next steps

1. ~~Settle the decisions in §7.~~ Done, see [04-decisions.md](04-decisions.md).
2. Record each decision as an ADR in `docs/adr/`.
3. Write the first spec using the workflow in §6: **`elzevir-marc` (MARC21 reading and writing)**, which has no dependencies and unblocks everything else.
4. Phase 0: create the Cargo workspace, CI, and server skeleton.

The detailed implementation approach (coding rules, modeling, transactions, tests, initial tasks, and additional improvements) is in [02-implementation-approach.md](02-implementation-approach.md).
