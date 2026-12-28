# Elzevir: Koha system preference triage

> Status: v0 on 2026-11-12 (task 0.11); reviewed entry by entry by evolution item `T-E10`, approved with the v7.5 roadmap on 2026-12-19: every preference has its destination and its reason. Based on Koha 26.05.06.

Koha 26.05.06 has **916 system preferences**. Elzevir gives each one a **destination** and the **reason** for it. The aim is not to have few options: it is that each institutional choice a library makes in Koha has a place in Elzevir, and that each one Elzevir does not offer says why.

- Inventory extracted from Koha: [`data/koha-26.05/sysprefs.json`](../../data/koha-26.05/sysprefs.json) (name, default value, tab, and section of the preferences screen).
- Destination of each preference: [`tools/sysprefs-triage.json`](../../tools/sysprefs-triage.json).
- The same, as a page for people who administer a Koha: [`koha-sysprefs.md`](../specs/migration/koha-sysprefs.md), written by `cargo xtask codegen`.
- `cargo xtask check-sysprefs` (in CI) fails if a preference has no destination or is still to be decided, for example when a new Koha version adds preferences, or if the fields of an entry do not fit it.
- `cargo xtask sysprefs-rate` prints the counts and what each roadmap card creates. They are not copied here, because they change with every item.

## Destinations

| Destination | Meaning |
|---|---|
| `config` | A typed `elzevir.toml` key: installation, operation, or a setting not yet under Administration |
| `escolha` | A policy choice of the registry (`data/elzevir/policy-choices.json`), saved by the library under Administration (ADR 0021) |
| `planejada` | A choice the library will have. A roadmap card, named in `item`, creates it |
| `regra` | Data the library edits (circulation rule, calendar, patron category or field, list) in place of a global option |
| `interface` | The need is served by the interface in another way, which the note names |
| `fixo` | One declared behavior, with no option |
| `fora-v1` | Deferred with its module, until the condition in `retomada` |
| `plataforma` | Out by architecture: Koha needs it for something Elzevir does not have (Perl templates, Zebra, MARC frameworks) or that the platform does itself |
| `revisar` | Still to be decided. Used only while an entry is being studied: `check-sysprefs` refuses it |

## Planned choices and the stable version

> The coordination thread's reading of RC-2 (2026-12-27), not a decision of Paulo, who may change it.

RC-2 ([doc 03](03-reconstruction-strategy.md#evolution-roadmap-v75-audit), "Release candidate") accepts a preference that ended as a choice, a declared fixed value, deferred with its condition, or out by architecture. The same section says that the stable version does not require enabler U, wave 6, the conditional items or the horizon.

- **`planejada` under a card that comes after the stable version** (`U-`, `W6-`, `W7-`, `H-`, `X-`, but for `W7-01`, `W6-02` and `W7-02`, which Paulo put before it) counts as deferred with its condition: the condition is the card in `item`.
- **`planejada` under any other card does not meet RC-2.** The stable version requires that card, so the choice must exist first. `cargo xtask check-sysprefs` refuses it.
- The counts do not change: such a preference is planned in `cargo xtask sysprefs-rate`, and never offered.

## Fields of an entry

| Field | Taken by | Content |
|---|---|---|
| `destino` | every entry | One of the destinations above |
| `nota` | every entry | The reason, for this preference, with the specification it comes from |
| `campo` | `config` | The `elzevir.toml` key that `import-koha-prefs` fills |
| `chave` | `config` | An `elzevir.toml` key that exists and that the import does not fill, so the library sets it by hand |
| `item` | `planejada` (required), `regra` | The roadmap card ([doc 03](03-reconstruction-strategy.md#evolution-roadmap-v75-audit)) that creates the choice, or that gives the data its effect |
| `retomada` | `fora-v1` (required) | What makes the module resume, completing "resumes when …" |
| `segredo` | any | A password or a key, never copied |

## How to decide

1. **Read what the preference does** in Koha's source, not only its name or its description, and what Elzevir does today in the code and its specification.
2. **Money, patron blocks, deadlines, and whatever institutions legitimately decide differently presume a choice** (decision D2). When in doubt between `fora-v1` or `fixo` and a choice, it is a choice.
3. **`fixo` needs a concrete technical or library-science reason**: the other value would break an invariant, expose a patron, or lose nothing that some library uses. "As in Koha by default" is not a reason by itself.
4. **`interface` names where the need is served.** If the need is not served today, it is `planejada` or `fora-v1`.
5. **A delivered item wins.** An entry that an item already on `main` fixed changes only with that behavior.

## Approved recommendations (Paulo, 2026-12-22)

The review ended with four recommendations, and Paulo approved all of them:

1. **More choices for the library.** `W2-28` (holds, lost items, patron blocks, desk, and staff session) and `W4-18` (the OPAC and the patron account, among others) take in the choices this review assigned to them. Those about money and patron blocks come first. `cargo xtask sysprefs-rate` lists them by card.
2. **Reader comments, ratings, and tags** stay deferred until a library asks for them and says who will moderate.
3. **Contracted outside services** (covers, reviews, e-books) and **self-service in the browser** stay deferred until a library in use has the contract or the need. SIP2 terminals are already served.
4. **What protects the reader stays fixed:** the reading history only with each person's consent, no record of the links a reader opens, no social network buttons, a patron password of at least 8 characters with no expiry and no rule about symbols, and a lock after 5 wrong passwords that ends by itself after 15 minutes.

> **Changed on 2026-12-24 (Paulo).** With the [Koha modules brought back](03-reconstruction-strategy.md#koha-modules-brought-back-2026-12-24), self-service in the browser left item 3 and has its card (`H-02`), and readers' tags left item 2 and are out. Comments, ratings, and contracted services stay as decided.

## The counting rule

Paulo's directive of about 95% of Koha's functional richness is a direction, not a coverage target ([doc 03](03-reconstruction-strategy.md#standing-product-directives-paulo-2026-12-19)). The count below only says where the preferences stand, and `cargo xtask sysprefs-rate` computes it from the triage:

- **Applicable:** every preference except `plataforma`. It is the base of every percentage.
- **Offered today:** `config` with `campo` or `chave`, `escolha`, `regra` without `item`, and `interface`.
- **Planned:** `planejada`, `regra` with `item`, and `config` without a key yet.
- **Declared fixed**, **deferred** and **to be decided:** `fixo`, `fora-v1` and `revisar`. A fixed behavior is never counted as offered, even when it equals Koha's default.
- **Out by architecture:** `plataforma`, listed apart.

Each preference counts once, with the same weight. The count says nothing about how much a preference matters, so it never closes an item: the entry's reason does.
