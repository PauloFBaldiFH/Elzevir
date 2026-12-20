# Elzevir: planning decision record

> Status: decisions made by Paulo on 2026-11-12 during planning. Supplements [01](01-architecture-assessment.md), [02](02-implementation-approach.md), and [03](03-reconstruction-strategy.md). This document takes precedence wherever they differ.
> Implementation has yet to begin. Once it starts, each decision marked **ADR** gets its own record in `docs/adr/`.

## Contents

1. [Foundational decisions](#1-foundational-decisions)
2. [Principle: Elzevir is not a 1-to-1 copy of Koha](#2-principle-elzevir-is-not-a-1-to-1-copy-of-koha)
3. [Reference Koha and oracle](#3-reference-koha-and-oracle)
4. [Libraries, networks, and institutions](#4-libraries-networks-and-institutions)
5. [OPAC and staff interface](#5-opac-and-staff-interface)
6. [Platforms and distribution](#6-platforms-and-distribution)
7. [Terminal management panel](#7-terminal-management-panel)
8. [Koha Nexus features](#8-koha-nexus-features)
9. [External review adjustments](#9-external-review-adjustments)
10. [Reference library profile](#10-reference-library-profile)
11. [Open issues](#11-open-issues)

---

## 1. Foundational decisions

| # | Topic | Decision | ADR |
|---|---|---|---|
| 1 | License | **GPL-3.0-or-later**, the same as Koha, so that studying and reusing Koha does not restrict the project. The root `LICENSE` file holds the license. Each source file carries the SPDX header `GPL-3.0-or-later`. | yes |
| 2 | Scale | **Single libraries and library networks.** One database serves an institution with one or several branches (up to ~20 branches and ~2 million items per SQLite database). Several independent institutions can share a server (§4). | yes |
| 3 | Koha code | Stays in **`reference/`, outside the Cargo workspace**. Elzevir never compiles or packages it. It can move to a separate repository later without affecting anything else. | yes |
| 4 | Formats | **Import and export in MARC21, MARCXML, and UNIMARC, with BIBFRAME 2.0 as the internal model.** MARC21 first (Phase 1), UNIMARC in Phase 4. | yes |
| 5 | Data model | **Relational, with the complete LC BIBFRAME ontology** (directive of 2026-11-14, [ADR 0003](../adr/0003-complete-bibframe.md), formerly "inspired by BIBFRAME 2.0") (Work, Instance, Item, Agent, and Subject in typed tables), **with the original MARC record preserved** for lossless export. The model uses no RDF triple store. RDF BIBFRAME is an export format only. | yes |
| 6 | SQLite access | **`rusqlite` with a single writer actor.** One dedicated thread owns all writes (bounded queue, batched transactions), and a connection pool serves reads in parallel (WAL). | yes |
| 7 | Languages | **English is the primary language for v1, followed by Brazilian Portuguese.** Other languages come later. All interface text goes through Fluent from day one, so translation only requires adding files. | yes |
| 8 | Descriptive standard | **RDA by default**, with a per-library switch to AACR2 in `elzevir.toml` (Paulo, 2026-11-15). The standard selects the entry rules the server applies. Both standards use the same model and export. | no |

As a consequence of item 7, message keys, default notice text, and user documentation start in English. The pt-BR translation is an explicit task right after v1 and is included in CI as a check for missing keys.

## 2. Principle: Elzevir is not a 1-to-1 copy of Koha

Horizon reconstructs Minecraft almost 1-to-1 because any difference breaks things for the player. Elzevir adopts **Horizon's method** (pinned version, oracle, ledger, extraction, layers) without adopting **its goal of copying**:

- **Require parity** where behavior is observable and the library depends on it: date and calendar calculations, fines, the hold queue, MARC export, SIP2, and Z39.50.
- **Allow improvements** to the interface, configuration (typed `elzevir.toml` in place of ~935 system preferences), and search.
- List every intentional difference in a parity area in `docs/known-deviations.md`.
- Adopt more elaborate performance techniques only when a benchmark calls for them.

**ADR:** yes (the first one, when coding starts).

## 3. Reference Koha and oracle

- **Target version: the stable release the test instance runs, Koha 26.05.06** (26.05.05 until 2026-12-19, [reference alignment](../development/koha-reference-alignment.md)). The code stays in `reference/koha` (submodule, §1 item 3), and `koha-lock.json` pins that version.
- **Oracle:** Paulo's test instance (decision of 2026-11-12, replacing koha-testing-docker in GitHub Actions). A recorder runs against it only when someone invokes it, with credentials in environment variables. Its outputs are recorded in the repository, and CI compares against the recording without accessing the instance. Format and rules are in 05, §4.
- **Test instance:** a disposable copy separate from production, with patrons removed (only the sample record that Paulo authorized for use remains). It has the library's real collection, circulation rules, and calendar. Keep the backup out of the Git repository and credentials out of all documents and the repository.

## 4. Libraries, networks, and institutions

Two levels, both required from the start:

| Level | How it works | Indicative limit |
|---|---|---|
| **Network within an institution** | One Elzevir database. Use `branch_id` for everything scoped to a branch (items, loans, rules, calendars, and staff users). Rules and calendars are per branch, as in Koha. | ~20 branches, ~2 million items |
| **Several institutions on one server** | Each institution has its own data directory (SQLite database + Tantivy index), isolated from the others. The same binary serves them all. The request address (domain or subdomain) selects the institution. | depends on the machine |

Each institution has **its own OPAC and staff interface** on its domain or subdomain. Within an institution, each branch can have **its own view of the OPAC** (branch collection, hours, and visual identity). Directory isolation also simplifies backing up, restoring, and removing an institution.

**ADR:** yes.

## 5. OPAC and staff interface

- **Default:** same port, separated by path. OPAC at `/`, staff at `/equipe` (the final path may change when the English interface is defined).
- **Configurable** in three modes, offered by the panel during installation:
  1. same port and address, separated by path (default);
  2. separated by hostname;
  3. staff on a dedicated port or network interface, with an optional IP allowlist.

```toml
[opac]
listen = "0.0.0.0:443"
host   = "biblioteca.palotina.exemplo"

[equipe]
listen = "192.168.0.10:8443"
host   = "equipe.biblioteca.palotina.exemplo"
permitir_ips = ["192.168.0.0/24"]
```

HTTPS is built in (Nginx, Apache, or IIS are optional), with the option to run behind a reverse proxy.

## 6. Platforms and distribution

**All production platforms are first-class:** Linux, macOS, Windows (desktop), and Windows Server, on **x86_64 and ARM64**. 64-bit only. Suggested minimums: Windows 10, Windows Server 2019, and macOS 12.

**Out of scope:** BSD and hosting on Android. (Android as a client, for example barcode scanning through the browser, remains an idea for after v1.)

| Platform | Delivery | Service |
|---|---|---|
| Linux | Static binary (musl + mimalloc) that runs on any distribution, with `.deb`, `.rpm`, `tar.gz`, and a container image | systemd and OpenRC |
| Windows and Windows Server | `.msi` | Native Windows service, firewall rule, option to exclude the data directory from Defender, and desktop power and update notices |
| macOS | `.pkg` | launchd |

- The database must be on a **local disk** (SQLite in WAL mode cannot operate safely on a network share). `init` checks this.
- **CI** builds and tests on all three OS families and both architectures. Import and indexing tests run on Windows starting in Phase 0. Tested Linux distributions: Debian/Ubuntu, the RHEL family (Rocky/Alma), and Alpine.

**ADR:** yes.

## 7. Terminal management panel

- A simple terminal panel in the spirit of the Koha Nexus panel, written **in Rust with `ratatui`** and built into the same binary: `elzevir panel`.
- It provides an interface over the same CLI subcommands, which remain usable in scripts: `init`, `status`, `backup`, `update`, `scheduler`, `domain`, administrator users, `logs`, `reindex`, `import`.
- Works the same on all four platforms without installing Python or another interpreter.

## 8. Koha Nexus features

Koha Nexus is Paulo's panel for installing and extending Koha. The features below have a planned place in Elzevir. Details will be discussed later when the Nexus repository is shared.

| Nexus feature | Where it fits in Elzevir |
|---|---|
| Advanced Z39.50 search across multiple servers | Core, Phase 4. In Phase 1, the cataloging workflow already includes a **"draft sources"** extension point, also intended for SRU and AI-assisted cataloging from photos |
| Advanced visual customization | Design *tokens* starting in Phase 0, visual editor later |
| Free subdomains (Cloudflare Worker) | Considered valuable and fits the model of several institutions per server (§4). How to include it remains for discussion |
| Cloud backups with rclone | Native SQLite backup first, rclone destinations later |
| Intuitive scheduled task list (cron) | Model for Elzevir's internal scheduler screen (Phase 3) |

## 9. External review adjustments

Three adjustments accepted from the Gemini review, already applied to docs 01 through 03:

- **A. MARC reading without `unsafe` by default.** `elzevir-marc` streams files with a reused buffer, and `RecordRef` borrows slices from that buffer. File mapping (`memmap2`) is added only when a benchmark demonstrates a gain, in a single documented `unsafe` block. The domain, application, and web crates use `#![forbid(unsafe_code)]`.
- **B. Lean Phase 0.** Prioritize the workspace, CI, `elzevir-store`, and `elzevir-marc`. The extractor starts with `$RULE_KINDS` only, the ledger starts as a small script, and the scenario runner moves to the start of Phase 1 (task 1.0 in doc 03).
- **C. Keep Askama and measure it.** Templates go in their own crate, `elzevir-web-templates`, and CI measures incremental rebuild time after a template change. If it exceeds ~10 seconds, reconsider MiniJinja for the screens.

## 10. Reference library profile

The first participating library (Biblioteca Municipal de Palotina) uses **MARC21**, **CDD** classification, and the **PHA Cutter table**. All three are included in acceptance tests starting in Phase 1 (import, display, call number, and labels).

## 11. Open issues

- How to include free subdomains (§8).
- Other Koha Nexus features when the repository is shared.
- Android as a client (barcode scanning), after v1.
- Planning details remain to be decided before implementation begins.
