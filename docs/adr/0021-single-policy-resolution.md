# ADR 0021: Single policy resolution and the choice registry

- **Status:** proposed on 2026-12-20 for roadmap card `T-ADR-01`; awaits
  Paulo's approval. Card `W1-8a` starts only after this ADR is on `main`.
- **Roadmap:** [doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)", evolution wave 1, group 1B.1
  (`W1-8a`, and later `W1-8b`, `W1-8c`, `W1-8d`, `W2-28`, `R-03`).
- **Basis:** decisions D1 (`ReturnBeforeExpiry` becomes a library choice),
  D2 (money and patron blocks come first among the choices) and F-03 (the
  exception by level is a declared extension, born off), all approved by
  Paulo on 2026-12-19; the precedent of the
  [automatic barcodes](../specs/catalog/automatic-barcodes.md), items 16 to
  20 (one typed `catalog_settings` row, migration 178, approved on
  2026-12-12).
- **Specifications it governs:**
  [due date](../specs/circulation/due-date.md),
  [configuration](../specs/operations/configuration.md) and
  [Koha preferences](../specs/migration/koha-preferences.md), each updated
  by the `W1-8a` slice that touches it.

## Context

A circulation choice (a value that changes the result of an operation and
that the library, not the server operator, should decide) lives today in up
to seven places: the domain file `DATA_DIR/elzevir.toml`, the server file,
the screens of records the library creates, the circulation rules, a value
fixed in code, `[koha_legacy]`, and the command line. Three facts on `main`
(`435909b`) show the cost:

1. **The domain option structures are built at many points, mostly from
   `Default`.** `CheckoutSettings`, `RenewalSettings`, `HoldSettings`,
   `CheckinSettings`, `FineSettings`, `DebtSettings`, `SuspensionSettings`
   and `NoticeSettings` are built with `::default()` inside the store
   (`loans.rs`, `renewals.rs`, `holds.rs`, `returns.rs`,
   `overdue_fines.rs`, `notices.rs`), in the application
   (`self_check.rs`) and in the binary (`sip2_server.rs`). The
   `DueDateContext` is built in four places with
   `return_before_expiry: false` and `ConsiderLibraryHours::Ignore` written
   as literals. `calc_date_due` already ports the `ReturnBeforeExpiry` part
   of `C4::Circulation::CalcDateDue`, and no caller can turn it on.
2. **The file values travel channel by channel.** `[circulation]
   renewal_base` reaches the web through `WebConfig`, SIP2 through
   `DeskRules`, and the desk-day command through its own argument. A value
   that one channel forgets to carry silently becomes the Koha default in
   that channel only: SIP2 builds its `DebtSettings` from `Default`, so the
   same patron could be refused at the desk and served by a self-check
   terminal once the debt ceiling becomes a choice.
3. **The explanation can drift from the decision.** `explain_rule` on the
   rules screen recomputes the winning rule when the page is shown. Nothing
   records which value decided an operation, so a refusal explained
   tomorrow shows what would decide tomorrow.

Koha keeps its 916 preferences as rows of one key and value table
(`systempreferences`), read by name at each use. The audit inventory placed
loose preferences in Block B (out of scope, doc 03). The barcode format
already moved from the file to a typed database row with its own screen,
and that precedent was approved on 2026-12-12.

## Decision

### 1. One point assembles the operation's context

Every operation that applies circulation policy (checkout, renewal, check-in,
holds, fines, suspensions, notices, the self-check and SIP2 desk, the OPAC
account, the REST API and the periodic run) receives its domain option
structures from **one resolution**, and builds none of them itself.

- **The pure part is in the domain.** A new module
  `elzevir_domain::policy` holds the resolution: given the candidate values
  of a choice at each level, it returns the value in force together with
  its source (item 2). It reads no clock, file or database. The domain
  option structures are built from the resolved choices by functions of the
  domain, so "one rule, one place" holds for the assembly too.
- **The read is in one store function.** One function of the store,
  called inside the transaction of the operation (the writer's for a
  command, a reader's for a page), reads the institution row of the domain
  once and calls the domain resolution. Every write path of the store uses
  it, and an application port exposes the same function to the web, SIP2,
  the API and the command line for what they show. Reading in the
  operation's own transaction means a choice saved on screen applies to the
  next operation, with no cache to invalidate and no restart.
- **The file values are handed over once.** The binary loads the
  `[circulation]` keys of `elzevir.toml` once and gives them to the store
  when it opens. `WebConfig`, `DeskRules` and the command arguments stop
  carrying policy values. A channel cannot forget a value it no longer
  carries.
- **No structure is built elsewhere.** Outside tests, the domain option
  structures lose `Default`; a test helper keeps building them for unit
  tests. A structure built outside the resolution does not compile, which
  is the lock against the drift of fact 1.

`W1-8a` moves the assembly in a pull request that changes no value (its
PR 2), with the recorded circulation scenarios and the `koha-*` proofs as
the net: a scenario that changes is a bug of that pull request.

### 2. Each value carries its source

The resolution returns every choice as a value with its source, one of:

| Source | What it says |
|---|---|
| Koha default | The value Koha installs, used when nothing else is set. |
| File | The `elzevir.toml` key that gave it. |
| Institution | The row of the institution, with its version, the staff account that saved it and when. |
| Exception | The level (branch or patron category) and the record it names (item 5). |

The circulation rules keep their own source, which `effective_rule` already
knows: the scope that won and the ones that lost.

### 3. The explanation does not recompute

A refusal of the domain names the choice key whose value decided it. The
application joins the source already present in the resolved context. The
command that applies the operation stores the keys and sources it used in
its audit entry, a small map per command. The desk, the receipt, the patron
card and the History all show that stored source. There is no second
resolution "to explain" that could diverge from the first: the "Why?" of
tomorrow shows what decided today. The rules screen's `explain_rule` and the
future simulator become calls of the same resolution, without writing.

### 4. Choices are typed fields of one row per domain

- **Storage.** The choices of one domain are typed columns of a single row
  of a table for that domain, after `catalog_settings`:
  `circulation_settings` first (`W1-8a`), then `opac_settings`,
  `privacy_settings`, `acquisition_settings` and `serial_settings` as their
  groups open. The row has `id INTEGER PRIMARY KEY CHECK (id = 1)`, a
  `row_version`, and one column per choice with a `CHECK` that accepts
  exactly the values of the choice's type. An empty column (`NULL`) means
  "the file or the default applies". There is no key and value table.
- **Writes.** Only the writer thread writes the row, through a domain
  command: `Save` with the version that was read (a changed version is
  refused, so two administrators cannot overwrite each other), `Reset` to
  empty a column, and `MigrateKoha` for the switch from Koha. Each write is
  one entry in `audit_log` with the previous value, the new value, who,
  when and, for money and patron-block choices, the mandatory reason. A
  reversal saves an old value again as a new command; history is never
  rewritten.
- **Columns per group.** A wave creates the columns of a whole group in one
  migration, even if the screen turns them on in later pull requests. An
  empty column changes nothing, so this keeps the number of migrations in
  `schema.rs` low.

### 5. Precedence: exception by level, institution row, file, Koha default

For a choice, the value in force is the first that is set, in this order:

1. **Exception by level**, for a branch or a patron category, only for the
   choices whose registry entry allows it. When both match, the branch wins
   over the category, as in the circulation rules, so that staff keep one
   mental model.
2. **The institution row.**
3. **The `elzevir.toml` key**, while the row has no value. The key stays
   valid, nothing migrates by itself, and the screen says when the file is
   in use and when a row value covers a different file value.
4. **The Koha default**, so that a new installation and every recorded
   oracle scenario behave as Koha does with its installed values.

The exception by level (F-03) exists in the design and is **off**: in
evolution wave 1 no registry entry allows it and no table holds it. Card
`R-03` turns it on, key by key, with its own narrow typed table per domain
(branch and category optional, one value column, `row_version`): the table
`circulation_exceptions`, for four choices so far
([policy choices](../specs/operations/policy-choices.md), items 109 to 113).

Two institutions on one server never inherit from each other; each has its
own data directory and its own row. Copying a set of choices between them
is an explicit, audited operation of the segment profiles (`W2-28`).

The circulation rules keep Koha's precedence (`get_effective_rule`: branch,
then category, then item policy), which `effective_rule` implements. This
ADR does not change it.

### 6. The choice registry

A data file in the repository, `data/elzevir/policy-choices.json`, lists
every choice. `cargo xtask codegen` generates its Rust form in
`crates/elzevir-data/src/generated/`, by the same path as the circulation
rule kinds, and `cargo xtask codegen --check` keeps both in step. Each
entry declares:

| Field | Purpose |
|---|---|
| Stable key | Identity in code, audit and migration, such as `circulation.due_date.return_before_expiry`. |
| Type and allowed values | Validation, the column's `CHECK` and the screen control. |
| Koha default | The value used when nothing else is set. |
| Level | Institution, and whether an exception by branch or category is allowed (off in wave 1). |
| Koha origin | The preference or preferences it comes from, for the switch and the triage report. |
| Effect | `decides`, `annotation`, `stored without effect` (with the reason and the condition to resume) or `hidden` (deferred module). |
| Moment of application | What the screen says, such as "applies to the next operations; what was recorded does not change". |
| Group and question | The screen and the task search, as Fluent message IDs in both languages. |
| Search words | Task search, through Fluent. |
| Permission | Who may change it. |
| Sensitivity | Money or patron block: requires a reason and an impact preview. |
| Consumers | The channels it decides in, for the screen's "Where it applies" and the cross-channel test. |
| Impact preview | The read-only query that compares the current value with the proposed one, when there is one. |

Tests tie the registry to the rest: every key with effect `decides` has a
domain test in which its two values give different results; every key has
a column in its domain's row with the matching `CHECK`; every Koha origin
is a name of the Koha preferences inventory. The registry holds no code of
any institution.

### 7. Engine neutrality

SQLite stays the official engine. The row uses standard SQL: `INTEGER` and
`TEXT` columns with `CHECK`, an `UPDATE … WHERE row_version = ?` for
optimistic concurrency, and no triggers, generated columns, JSON functions
or extensions in the read or write path of the choices. Considered and
left out for that reason: SQLite JSON columns for the choices (they would
move validation out of the schema) and triggers to fill the audit (they
would hide a write from the writer's command). Nothing here starts a
migration to another engine.

### 8. No loss of Koha richness

A typed column must not narrow what Koha allows. Each choice keeps every
value its Koha preference accepts; where Koha takes a list or a combination
(such as the four "closed days count" preferences of `W1-8d`), the type is
a set or an enumeration that holds every combination. A Koha value that the
type does not accept is never dropped in silence: the switch report lists
it as "not brought", with the reason. Any reduction of a choice's values
needs a concrete technical or library-science reason, written in the spec
and in the pull request that makes it.

## Alternatives compared

From the Pass 3 design (configuration document, section 10), kept here so
the reason for the choice stays in the repository.

**Form of the storage.**

| Criterion | One typed row per domain (chosen) | Key and value table | Everything as a circulation rule kind |
|---|---|---|---|
| Constraint in the database | `CHECK` per column | None useful | Text of 32 characters |
| Structure in the compiler | Yes | No | No |
| One read per operation | Yes | Several, or a cache | Already exists |
| A new choice costs | A one-column migration | Only data | Only data |
| Approved architecture | Precedent of 2026-12-12 | Ruled out (loose preferences, Block B) | Adds scopes where Koha has none |
| Risk | Migrations in a hot file (`schema.rs`) | — | Semantics differ from the oracle |

The real objection to the chosen form is one migration per new choice in a
file that many pull requests touch. The mitigation is item 4: one migration
per group and wave, and only lane B opens migrations, one at a time.

**Precedence of the circulation rules.**

| Criterion | Branch, category, item policy (Koha, kept) | Most specific by count |
|---|---|---|
| Parity | Same as the oracle | Differs where a branch rule hides a category rule |
| Intuition | Surprises | More intuitive |
| Migration | No change | Migrated rules would change effect without notice |

Kept as Koha has it. The surprise is answered by the impact preview and the
simulator, which warn before saving, without changing a result.

**Where to explain.**

| Criterion | Source built in the resolution and stored with the command (chosen) | Recompute when shown |
|---|---|---|
| Can diverge from the decision | No | Yes, when a value changed between the operation and the reading |
| Faithful history | Shows what decided that day | Shows what would decide today |
| Cost | A small map per command | None on write |

**Where to resolve.**

| Criterion | One store function plus a pure domain resolution (chosen) | Each channel resolves (today) | A policy cache loaded at start |
|---|---|---|---|
| Channels agree | By construction | Only by discipline | Yes |
| A saved choice applies | To the next operation | Depends on the channel | After a reload or restart |
| Read cost | One row in the operation's transaction | Varies | None |
| Fits the layers | Domain pure, store reads, app port | Handlers decide (against "one rule, one place") | Needs invalidation across the writer and readers |

## Consequences

- `W1-8a` delivers the registry without consumers (PR 1), the move of the
  assembly without changing values (PR 2), `circulation_settings` with
  `ReturnBeforeExpiry` (PR 3), the screen with impact preview, History and
  reversal (PR 4), and the switch from Koha with the scenario recorded on
  the oracle at both values (PR 5).
- Domain refusals gain an optional field with the deciding choice key.
  SIP2 ignores it, since its protocol has no field for it.
- The import of Koha preferences stops writing policy choices into
  `elzevir.toml`: each one becomes a `MigrateKoha` command of its domain,
  and the report separates applied, stored without effect and not brought.
- The choice's card on screen says when a file key is covered by a row
  value, so the server operator can clean it. A server-side diagnostic of
  covered keys is not part of this ADR.
- Later choice groups (`W1-8b`, `W1-8c`, `W1-8d`, `W2-28`) add registry
  entries and columns; they do not reopen this decision.

## Reversal

The registry and the resolution are code and data in the repository:
reverting their pull requests restores the earlier assembly. Each settings
table has a rewind file; with an empty row every choice falls back to the
file or the Koha default, which is the behavior before this ADR.
