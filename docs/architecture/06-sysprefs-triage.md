# Elzevir: Koha system preference triage (v0)

> Status: proposal (task 0.11), for Paulo to review. Date: 2026-11-12. Based on Koha 26.05.05.

Koha 26.05.05 has **915 system preferences**. Elzevir assigns each one a **destination** and adds an option to `elzevir.toml` only when justified (v1 target: fewer than 100 options, doc 02, §1 item 5).

- Inventory extracted from Koha: [`data/koha-26.05/sysprefs.json`](../../data/koha-26.05/sysprefs.json) (name, default value, tab, and section of the preferences screen).
- Destination for each preference: [`tools/sysprefs-triage.json`](../../tools/sysprefs-triage.json).
- `cargo xtask check-sysprefs` (in CI) fails if any preference has no destination, for example when a new Koha version adds preferences.

## Destinations

| Destination | Meaning | Count |
|---|---|---|
| `config` | Becomes a typed `elzevir.toml` key | 14 |
| `escolha` | Becomes a policy choice of the registry (`data/elzevir/policy-choices.json`), saved by the library under Administration (evolution items `W1-8a` and `W1-8b`, ADR 0021) | 5 |
| `regra` | Becomes editable data (circulation rule or calendar) rather than a global option | 2 |
| `fixo` | Elzevir adopts one behavior and offers no option | 29 |
| `interface` | Redesigned interface: becomes a design *token* or is removed | 36 |
| `plataforma` | Handled by the platform (panel, server, sessions, SMTP, internal state) | 55 |
| `fora-v1` | Module excluded from v1 | 129 |
| `revisar` | Decided individually in the module specification | 648 |

## By tab on the preferences screen

| Koha tab | Preferences | Default destination | When the rest is decided |
|---|---|---|---|
| Circulation | 241 | `revisar` (2 already assigned `regra`: `useDaysMode`, `finesCalendar`) | Circulation spec, Phase 3. Parity is required: check each preference against the oracle |
| OPAC | 153 | `revisar` | OPAC spec: appearance goes into *tokens*, behavior into `config` or `fixo` |
| Patrons | 79 | `revisar` | Patron spec, Phase 2 |
| Enhanced content | 66 | `fora-v1` | Covers and reviews from external services, after v1 |
| Cataloging | 63 | `revisar` | Cataloging spec, Phase 1 |
| Searching | 56 | `revisar` | Search spec, Phase 1 (search uses Tantivy, so many should become `fixo`) |
| Administration | 44 | `plataforma` | — |
| Staff interface | 36 | `interface` | — |
| Acquisitions | 29 | `fora-v1` | — |
| Logging | 26 | `fixo` | The `audit_log` records every write |
| Authorities | 23 | `revisar` | Authority spec |
| (hidden) | 17 | `plataforma` | — |
| Tools | 16 | `revisar` | Per tool |
| Interlibrary loans, Serials | 14 each | `fora-v1` | — |
| Web services | 13 | `revisar` | OAI-PMH, SRU, and API specs |
| I18N/L10N | 10 | `config` | — |
| Accounting | 8 | `revisar` | Fines and payments spec, Phase 3 |
| E-resource management, Preservation | 4 and 3 | `fora-v1` | — |

## Remaining work

This is v0. Whole groups already have a destination and CI ensures none are overlooked, but **649 preferences** are decided individually in the corresponding module specification. A preference goes into `config` only with a written justification. The values that Biblioteca Municipal de Palotina changed from the defaults are the best starting point for that review. They can be read from the test instance when it is ready (preferences contain no patron data).
