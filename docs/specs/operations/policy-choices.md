# Policy choices: the registry

> Status: evolution roadmap card `W1-8a`, pull request 1 of 5, under
> [ADR 0021](../../adr/0021-single-policy-resolution.md). This slice adds the
> registry and its generated code; nothing reads them yet. The single
> resolution (PR 2), the `circulation_settings` row (PR 3), the screen
> (PR 4) and the Koha switch (PR 5) extend this specification.

## 1. Behavior

1. A **policy choice** is a value that changes the result of an operation
   and that the library, not the server operator, decides. Circulation rules
   (scoped by branch, patron category and circulation policy) are not
   choices; they keep their own table and screen
   ([rules](../circulation/rules.md)).
2. The registry is the data file `data/elzevir/policy-choices.json`. It lists
   every choice. `cargo xtask codegen` validates it and writes
   `crates/elzevir-data/src/generated/policy_choices.rs`: the enumeration
   `ChoiceKey`, one variant per choice, `ChoiceKey::ALL` sorted by key,
   `ChoiceKey::info` and `ChoiceKey::from_key`. `cargo xtask codegen --check`
   fails when the generated file is stale. The types it fills are written by
   hand in `crates/elzevir-data/src/policy_choice.rs`.
3. Each entry declares:

   | Field | Meaning |
   |---|---|
   | `key` | The stable key `domain.group.column`, in `snake_case`. The domain names the settings row (`circulation` → `circulation_settings`), the last part is its column, unique across the registry. Audit entries and the switch from Koha use the key. |
   | `type`, `koha_default` | The type of the value and the value a new Koha installation has. Today the only type is `boolean` (Koha's `YesNo`, stored as `0` and `1`); a later group adds its types to `ChoiceType` first. |
   | `exceptions` | The levels (branch, patron category) allowed an exception. It stays empty until roadmap card `R-03` turns exceptions on (decision F-03). |
   | `koha_origin` | The Koha preferences the choice comes from, at least one. |
   | `effect` | `decides`, `annotation`, `{"stored_without_effect": item}` or `{"hidden": item}`, where `item` is the roadmap card that gives the value an effect or brings its module. |
   | `moment` | When a saved value applies. Today only `next_operations`: the next operations, while what was recorded does not change. |
   | `group`, `question`, `search_words` | Fluent IDs of the screen's group, the question the choice answers and the words of the task search, in both languages. |
   | `permission` | The staff permission that changes it, by its `snake_case` name. |
   | `sensitivity` | `ordinary`, `money` or `patron_block`; the last two require a reason and an impact preview when the value changes. |
   | `consumers` | The channels whose operations it decides: `desk`, `opac`, `api`, `sip2`, `periodic_run`. |

4. Circulation rules and choices share one vocabulary of declared effects,
   `DeclaredEffect` in `elzevir-data`. A rule's effect stays the function
   `rule_effect` of the domain (`RuleEffect` is `DeclaredEffect` with the
   rules' own reasons); a choice's effect comes from the registry.
5. The registry holds no code of any institution.

## 2. Koha origins

Koha keeps its preferences as rows of one key and value table,
`systempreferences`, read by name at each use
(`C4::Context->preference`). The registry does not copy that form (ADR 0021,
item 4). It ties each choice to the preferences it replaces, by name, so the
switch from Koha and the triage report of `docs/specs/migration/koha-sysprefs.md`
can find them.

The first choice is `circulation.due_date.return_before_expiry`, from
`ReturnBeforeExpiry` (decision D1): whether a due date stops at the end of
the patron's enrolment. Koha installs `0`. Its effect is declared as
`decides`, the effect it has from PR 3 on, which applies it in
`C4::Circulation::CalcDateDue` terms ([due date](../circulation/due-date.md),
item 9) at the desk, in the OPAC, through the API, over SIP2 and in the
periodic run.

## 3. Parity

The registry changes no behavior. Every default is Koha's, so a new
installation and every recorded scenario behave as before.

## 4. Edge cases

`codegen` refuses, naming the entry and the field:

- a key that is not `domain.group.column` in `snake_case`, or whose domain
  has no settings row;
- two choices with the same last part, which would be two columns of one
  name;
- a Koha origin that is not a preference of the pinned inventory
  (`data/koha-<series>/sysprefs.json`), or no origin at all;
- a `koha_default` that differs from the default Koha installs for an origin;
- a type it does not know;
- an exception by level before `R-03`;
- an effect without effect that names no roadmap card;
- a channel named twice, an unknown channel, or no channel;
- a permission that is not a `snake_case` name;
- a Fluent ID missing from the English or the Portuguese file.

Unit tests of `elzevir-data` check that every key round-trips through
`from_key`, that keys are sorted and unique, that every origin's Koha default
matches, and that no choice allows an exception. A test of `elzevir-app`
checks that every permission name is a staff permission.

## 5. Deviations

None: the registry decides nothing by itself.

## 6. Out of scope

- Reading the choices, their storage and their screen: PRs 2 to 5 of
  `W1-8a`.
- The impact preview query of each choice arrives with the screen (PR 4).
- Exceptions by level: `R-03`. Money and patron-block choices: `W1-8b` and
  `W1-8c`. Closed days: `W1-8d`. The other groups: `W2-28`.
