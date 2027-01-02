# Policy choices: the registry

> Status: evolution roadmap card `W1-8a`, under
> [ADR 0021](../../adr/0021-single-policy-resolution.md). Pull request 1 added
> the registry and its generated code (items 1 to 5); pull request 2a gives
> circulation one point of assembly (items 6 to 8), changing no value. The
> file values (2b), the `circulation_settings` row (PR 3), the screen (PR 4)
> and the Koha switch (PR 5) extend this specification.

## 1. Behavior

1. A **policy choice** is a value that changes the result of an operation
   and that the library, not the server operator, decides. Circulation rules
   (scoped by branch, patron category and circulation policy) are not
   choices; they keep their own table and screen
   ([rules](../circulation/rules.md)).
2. The registry is the data file `data/elzevir/policy-choices.json`. It lists
   every choice. `cargo xtask codegen` validates it and writes
   `crates/elzevir-data/src/generated/policy_choices.rs`: one enumeration
   per domain (`ChoiceKey` for circulation, `CatalogChoiceKey` for the
   catalog, item 28), one variant per choice, `ChoiceKey::ALL` sorted by key,
   `ChoiceKey::info` and `ChoiceKey::from_key`. `cargo xtask codegen --check`
   fails when the generated file is stale. The types it fills are written by
   hand in `crates/elzevir-data/src/policy_choice.rs`.
3. Each entry declares:

   | Field | Meaning |
   |---|---|
   | `key` | The stable key `domain.group.column`, in `snake_case`. The domain names the settings row (`circulation` → `circulation_settings`), the last part is its column, unique across the registry. Audit entries and the switch from Koha use the key. |
   | `type`, `koha_default` | The type of the value and the value a new Koha installation has: `boolean` (Koha's `YesNo`, stored as `0` and `1`), `money_limit` (an amount or no limit, with Koha's default as Koha writes it, item 23), `options` (item 24), `whole_number` or `option_set` (item 26); a later group adds its types to `ChoiceType` first. |
   | `exceptions` | The levels (branch, patron category) allowed an exception. Item 109 says which choices have one; `codegen` refuses a level it does not know or one named twice. |
   | `koha_origin` | The Koha preferences the choice comes from, at least one; none when one of the next two fields is given. |
   | `koha_empty` | The option that Koha's empty value stands for, when it has no name of its own there, such as "disabled"; for a `boolean`, `true` or `false`, when the preference holds more than a yes or no. |
   | `koha_off` | The option that Koha's `0` stands for, where the preference answers yes or no and Elzevir's choice says more. |
   | `koha_each` | For a set whose options are each a yes or no preference of Koha: the preference of each option. |
   | `koha_job` | The option of a Koha scheduled job that decides it there, when it is no preference (item 28). The page says so in place of the preference's name. |
   | `no_koha_origin` | Fluent ID of the reason why Koha has nothing for it, neither preference nor job (item 32). |
   | `effect` | `decides`, `annotation`, `{"stored_without_effect": item}` or `{"hidden": item}`, where `item` is the roadmap card that gives the value an effect or brings its module. |
   | `moment` | When a saved value applies. Today only `next_operations`: the next operations, while what was recorded does not change. |
   | `group`, `question`, `search_words` | Fluent IDs of the screen's group, the question the choice answers and the words of the task search, in both languages. |
   | `permission` | The staff permission that changes it: `circulation_policy`, `money_policy`, `privacy_policy` or `system` ([staff profiles](staff-profiles.md), items 43d, 43g and 48a). |
   | `sensitivity` | `ordinary`, `money` or `patron_block`; the last two require a reason and an impact preview when the value changes. |
   | `consumers` | The channels whose operations it decides: `desk`, `opac`, `api`, `sip2`, `periodic_run`, `catalog` (the staff screens of the catalog), `harvest` (the OAI-PMH server). A test reads the code of the OPAC, the API and the terminals and fails when one of them reads a choice that does not name it here (audit of rules, CFG-12). |

4. Circulation rules and choices share one vocabulary of declared effects,
   `DeclaredEffect` in `elzevir-data`. A rule's effect stays the function
   `rule_effect` of the domain (`RuleEffect` is `DeclaredEffect` with the
   rules' own reasons); a choice's effect comes from the registry.
5. The registry holds no code of any institution.
6. **One point assembles circulation's options.** `CirculationPolicy` in
   `elzevir_domain::policy` builds every option structure an operation
   reads: the debt, checkout, renewal, hold, check-in, fine, suspension and
   notice settings, and the due-date context. A hold placed at the staff
   desk ignores the debt and one placed by the patron (OPAC, API) does not,
   as in Koha; the policy says which, by who places it. The structures are
   `#[non_exhaustive]` and have `Default` only in the domain's unit tests, so
   no other crate can build one: the drift of a channel building its own from
   `Default` (ADR 0021, context, fact 1) no longer compiles.
7. The store asks one function, `policy::circulation_policy`, in every write
   path that applies policy (checkout, renewal, automatic renewal, holds,
   check-in, fines, suspensions, overdue notices and the Koha parity check).
   Channels that only read, such as SIP2, ask the same resolution through the
   application port `CirculationPolicies`; the SIP2 desk no longer carries
   debt settings of its own and decides a patron's standing and fee limit
   with the debt settings of that request.
8. Today every value is Koha's default, the value each structure had as its
   `Default` before; `ReturnBeforeExpiry` takes it from the registry. The
   recorded circulation scenarios and the `koha-*` proofs are the net: none
   is re-recorded.
9. **The file values reach the resolution once, with their source.** The
   `[circulation]` keys of `elzevir.toml` that are institutional choices
   (`renewal_base`, `automatic_renewal_base`, `automatic_renewal_notices`,
   `patrons_control_automatic_renewal`, `on_site_checkouts`,
   `record_local_use`, `enrolment_renewal_base`, and `[circulation.holds]`
   `expire_waiting` and `patrons_suspend`) are read into one
   `CirculationFile` and handed to the store when it opens
   (`StoreConfig.circulation`). `CirculationPolicy::resolve` gives each one
   as a `Resolved` value with its `Source`: Koha's default when the key is
   absent, or the file, naming the key, when it is set. The refusals and the
   choices screen of PR 4 read that source; they do not recompute it.
10. Requests no longer carry these values. A renewal does not say where its
    period starts and a check-in does not say whether it records an in-house
    use: the store reads both from the policy of the operation, the same at
    the desk, in the OPAC, through the API, over SIP2 and in the periodic
    run. The automatic renewal command carries only its moment. Logged
    commands written before this change still read: the dropped fields are
    ignored.
11. The commands of the binary that run circulation operations on a data
    directory (`serve`, `desk-day`, `auto-renew-koha`, `parity-koha`,
    `due-notices-koha`) open the store with the file values; the other
    commands keep Koha's defaults, since they apply no circulation policy.
    Values that the web screens and the periodic run read before a request
    reaches the store (the on-site checkout field, the enrolment renewal
    base, the patron's hold suspension and automatic renewal switches, the
    expiry of waiting holds) come from the same `resolve` of the same file.
    `[circulation] long_overdue` stays outside: it is a schedule with
    thresholds, not one choice, and `W1-8b` owns it.
12. **The institution row.** Migration 221 creates `circulation_settings`:
    one row (`id` is always 1), a `row_version`, and one typed column per
    choice of the registry whose domain is `circulation`, with a `CHECK`
    that accepts only the values of the choice's type (`0` or `1` for a
    yes-or-no choice). An empty column means the file or Koha's default
    applies. A new installation and an upgraded one start with every column
    empty, so nothing changes until the library saves a choice. A test ties
    every circulation choice of the registry to a column of the row. The
    domain `opac` has its own row (item 36).
13. **Changing a choice.** Only the writer thread writes the row, through
    `circulation_settings` commands, each one entry in `audit_log` and in the
    History of the row (entity `Settings`, id 3):
    - `save` writes one choice at the version of the row the person read; a
      row saved in the meantime refuses it (`Stale`), so two administrators
      cannot overwrite each other;
    - `reset` empties one choice at the version read, so the file or Koha's
      default applies again;
    - `migrate_koha` writes the values Koha had, whatever the version, for
      the switch (PR 5 calls it).
    Each statement is chosen by an exhaustive match on the choice, so a
    choice added to the registry does not compile until it names its column.
    A command naming a choice of another domain, or a value of another
    type, is refused before any write. Each command
    needs the permission the registry names for its choice: money and
    patron blocks for a choice that moves money or blocks patrons, and
    circulation policy for the others.
14. **Precedence.** For each choice, the value in force is the institution
    row's, else the file's, else Koha's default (ADR 0021, item 5). A value
    from the row carries the source `Institution` with the row's version;
    who saved it and when are in its History. `ReturnBeforeExpiry` has no
    file key: Elzevir never read it from `elzevir.toml`.
15. **When it applies.** The store reads the row in the transaction of each
    operation, so a saved choice decides the next checkout or renewal at the
    desk, in the OPAC, through the API, over SIP2 and in the periodic run,
    with no restart and no cache. What was recorded does not change: a loan
    keeps its due date.
16. **`ReturnBeforeExpiry` decides.** With the choice on, a due date that
    would fall after 23:59 of the patron's enrolment end stops there, at
    checkout and at renewal ([due date](../circulation/due-date.md), item 9;
    Koha: `C4::Circulation::CalcDateDue`, which `AddIssue` and `AddRenewal`
    both call). Off, which is Koha's default, the due date ignores the
    enrolment end. The domain test of the choice gives the two due dates for
    the same loan; a store test saves, refuses a stale save, resets and
    migrates, and checks each step at the next checkout or renewal.
17. **The choices screen.** `/equipe/admin/escolhas` ("Policy choices",
    hub Administration, kind `policy`, with any permission that changes one of
    them: circulation, money and patron blocks, privacy, catalog or system,
    reached from the Administration page and the tools drawer) lists every choice
    of the registry under its group, in registry order. Each shows its
    question, a yes and a no, the value in force with its source (Koha's
    default, the `elzevir.toml` key, or the library's row at its version),
    the Koha preferences it comes from, the channels it decides in and when
    a saved value applies ("the next operations; what was recorded does not
    change"). The value comes from the same resolution the operations use
    (`CirculationPolicy::resolve`), so the screen cannot show a value the
    desk does not apply. A choice that the account may not change
    shows its value with its fields disabled, no button, and the name of the
    permission that changes it. With neither permission the page is the refusal
    page that names them; without the store it answers 404.
18. **Saving and using the default.** Each choice is its own form, with the
    version of the row read: "Save" sends `save` with the chosen value;
    "Use the default", shown only when the library saved a value, sends
    `reset`. A stale version answers 422 with the page as stored now and the
    message that another change came first, so the person sees it before
    choosing again. A form naming no known choice or no value answers 400.
19. **Impact preview.** Next to each choice the screen says, before
    anything is saved, what the other value would touch now, read in one
    read-only query (ADR 0021, item 6). For `ReturnBeforeExpiry`: turning
    it on counts the open loans due after their patron's enrolment end, and
    their patrons, whose next renewal stops at that end; turning it off
    counts the open loans due on the enrolment end, whose next renewal runs
    its whole period. Recorded loans keep their due dates either way. Each
    choice names its preview in an exhaustive match, so a new choice does
    not compile without one (it may say it has none).
20. **Last change and its reversal.** Under each choice the screen names
    its last change from the row's History: when, by whom, the value it
    replaced and the value it left (an empty column reads "nothing saved:
    the file or Koha's default"). "Undo" sends a new command that restores
    the replaced value (`save` of it, or `reset` when it replaced none), at
    the version read. Nothing is deleted from the History: the undo is one
    more entry (ADR 0021, item 7).
20a. **What the installation saved** (audit of rules, CFG-3). Three choices are
    born with a value of the library, on purpose not Koha's: staff do not open
    the reading histories (item 114), a staff session lasts eight hours
    (item 48), and there is no organization code. The migration writes it and
    the History has no entry of it, so the first change says it replaced that
    value and "Undo" saves it again, instead of going to Koha's default. "Use
    Koha's value" still goes there.
20b. **A choice of several boxes takes them all** (audit of rules, CFG-5). The
    form reads as many boxes as the largest set of the registry declares, not a
    fixed number, and one with more boxes than that is refused, so no box
    checked is dropped while the page says "Saved".
20c. **The most a number may be** (audit of rules, CFG-10). Each choice of a
    number has a most, `most` in `circulation_settings.rs`, shown beside its
    field, and a larger one is refused with it: 20 wrong passwords, because a
    door that never slows a guess is not offered (item 48); a week for a staff
    session; 365 days for the lines of an offline desk (item 75) and for the
    end of a course (item 106); 32 characters for a card number; and, against a
    digit too many, ten years for the other periods and a thousand for the
    counts. Koha has none, so what the switch or the file brings is saved as it
    is.
21. **History.** `/equipe/admin/escolhas/historico` is the History of the
    row (entity `Settings`, id 3), linked from the screen, newest first,
    with the generic History page. Each line names the choice and the value
    it got: "Choice saved: <question> Yes", "Choice back to the default:
    <question>", and for the switch from Koha every choice it brought.
22. **The switch from Koha.** For each choice whose Koha preference the
    dump has, `switch-from-koha` saves the value Koha applied, default
    included, with one `migrate_koha` command, whatever the row's version,
    and its report says "policy choices: `<key>` = yes from `<preference>`".
    A yes-or-no preference reads as Perl reads it in Koha: empty and `0` are
    no, anything else is yes (Koha: `C4::Context->preference` in a boolean
    context, as `CalcDateDue` does). The preference is listed as applied,
    never written to `elzevir.toml` or `[koha_legacy]`
    ([Koha preferences](../migration/koha-preferences.md), item 13). The
    triage gives every origin of the registry the destination `escolha`,
    and a test ties the two. Proof against the oracle:
    `tools/koha-parity/return_before_expiry.pl` runs Koha's own
    `CalcDateDue` with `ReturnBeforeExpiry` at 0 and at 1 (through
    `OVERRIDE_SYSPREF_ReturnBeforeExpiry`, so nothing is written) on a
    fictional branch closed on weekends and on one holiday: an enrolment
    end after the due date, before it, on the holiday, on a Saturday, on the
    start day, in the past and absent; in the modes `Calendar`, `Datedue`
    and `Days`; at checkout and at renewal (84 lines, recorded on Koha
    26.05.06 on 2026-12-21, in `America/Sao_Paulo`). The domain test replays
    them through `CirculationPolicy::resolve` with the institution row at
    the same value: the 78 lines an Elzevir patron can produce give Koha's
    due date to the second, an enrolment end in the past included (the due
    date is then that past day at 23:59, as in Koha). The 6 others are the
    absent enrolment end with the choice on (edge cases below).

23. **The group "Debt and fines"** (evolution roadmap item `W1-8b`). Its
    choices have the type `money_limit`: an amount above which something
    stops, or no limit. Koha keeps them as free text that Perl reads as true
    or false before comparing it (`CanBookBeIssued`, `CanBookBeRenewed`,
    `Koha::Patron::can_place_holds`, `C4::Overdues::UpdateFine`): empty and
    `0` are false, so they mean no limit, while `0.00` is true and is a limit
    of zero, which stops at any debt or charges no fine at all. Elzevir keeps
    the three values apart: "No limit", a limit of 0.00, and an amount. The
    registry writes Koha's default as Koha installs it (`"5"`, `""`), and
    codegen checks it against the inventory and turns it into cents.
    - Migration 224 adds one column per ceiling of the group to
      `circulation_settings`, in cents: empty means the file or Koha's
      default applies, `-1` is the library's "No limit", and any other value
      is the amount, zero included; the `CHECK` refuses anything below `-1`.
      An empty column, "No limit" and a limit of zero are three different
      things: resetting a saved "No limit" gives Koha's 5.00 back, and a
      limit of zero refuses a patron who owes one cent. A negative amount is
      refused (`NegativeAmount`).
    - The switch reads a comma in a Koha amount as the decimal point, because
      a library whose language writes `20,00` types it so, and `20,00` is 20
      in Koha too. In `20,50` Perl stops at the comma and Koha's limit was
      20; Elzevir takes the 20.50 the library wrote. A text with both a point
      and a comma, or with a currency, is not brought, and the report says
      which value holds ([preferences](../migration/koha-preferences.md),
      item 11a).
    - `circulation.debt.hold_debt_limit` (Koha: `maxoutstanding`, 5.00):
      above it, a patron who owes more, counting debits and credits
      (`Koha::Account::balance`), places no hold in the OPAC or the API
      ([holds](../circulation/holds.md), item 3). A debt exactly at the limit
      does not refuse. The desk never looks at the debt.
    - `circulation.debt.overdue_fine_cap` (Koha: `MaxFine`, no limit): the
      most a patron owes in overdue fines at one time; a new fine or an
      increase stops at what remains under it
      ([account](../circulation/account.md), item 6), at check-in at the
      desk and over SIP2 and in the periodic run.
    - `circulation.debt.checkout_debt_limit` (Koha: `noissuescharge`,
      5.00): above it, what the patron owes in debits, credits apart
      (`Koha::Account::non_issues_charges`), makes a checkout impossible at
      the desk and over SIP2, and the SIP2 patron answers say the patron is
      blocked ([checkout](../circulation/checkout.md), item 26;
      [SIP2](../circulation/sip2.md), item 20). A debt exactly at the limit
      does not stop the checkout; any debt still asks to confirm while
      `AllFinesNeedOverride` is on. The SIP2 fee limit (`BV`) reports the
      limit in force, or 5 when there is none, as Koha's `limit || 5`. The
      limits of a patron category for guarantees and families keep reading
      zero as off: they are integer columns of the category in Koha, where
      zero is false ([guarantors](../circulation/guarantors.md), item 10).
    - `circulation.debt.renewal_debt_limit` (Koha: `FineNoRenewals`,
      100.00): above it, the patron's balance, debits less unused credits
      (`FineNoRenewalsIncludeCredits` on), refuses a renewal with
      `too_much_owing` at the desk, in the OPAC, through the API, over SIP2
      and in the automatic renewals ([renewal](../circulation/renewal.md),
      item 3). The staff may still renew with the limit override.
    - The checkout, renewal and hold questions in both languages say that
      the debt or balance must be **above** the limit. Equality alone
      triggers none of these three blocks.
    - Both refusals carry the limit and its source (`W1-14`), so the desk
      line says "the library's saved choice" with the version of the
      choices once one is saved, and Koha's default before. The preview of
      both counts the patrons above the limit now and above the amount
      typed, each measured as its operation measures it.
    - **The reason.** A choice whose sensitivity is `money` or
      `patron_block` is saved, emptied or undone only with a reason of 1 to
      500 characters (`ReasonRequired` otherwise, before any write). An
      ordinary choice may carry one. The reason is kept in the logged
      command, so the last change on the screen and the History line show
      it ("Reason: ..."). The switch from Koha carries Koha's values, not a
      decision, and gives none.
    - **The screen** shows a money choice as two options, "No limit" and
      "Limit of" an amount typed with a comma or a point (at most two
      decimals), a reason field, and "Preview", which shows what the amount
      typed would touch without saving it, keeping what was typed: for a
      debt limit, the patrons whose debt is above the limit in force now and
      above the amount typed; for the fine cap, the patrons whose overdue
      fines already reach the cap now and with the amount typed, whose fines
      would stop growing. A refusal (no reason, an amount that is not one)
      answers 422 with the page and what was typed kept, the reason
      included. The undo of a money choice posts the value it restores in
      cents and needs the reason too.
    - **Proof against the oracle.** `tools/koha-parity/debt_ceilings.pl`
      runs Koha's own code with each preference at `""`, `0`, `0.00`, `5`,
      `5.99`, `6` and `100` (through `OVERRIDE_SYSPREF_<name>`, so nothing is
      written, on a fictional branch, patron, Item and loan inserted in one
      transaction that is undone): `is_patron_inside_charge_limits`
      (`noissuescharge`), `CanBookBeRenewed` (`FineNoRenewals`) and
      `can_place_holds` (`maxoutstanding`) for debts of 0, 0.01, 5.99, 6.00
      and 6.01, and `UpdateFine` (`MaxFine`) for a fine of 2.00 or 5.00 with
      0, 3.00 or 10.00 owed in other overdue fines and the loan's own fine at
      none or 2.00 (189 lines, recorded on Koha 26.05.06 on 2026-12-21). The
      domain tests replay `maxoutstanding` (35 lines) and `MaxFine` (84
      lines) through `CirculationPolicy::resolve` with the institution row at
      the value the switch saves for each text: every answer is Koha's, the
      fine to the cent. `noissuescharge` (35 lines) replays through the
      checkout's debt check and `FineNoRenewals` (35 lines) through the
      renewal check, the same way: the checkout is impossible exactly where
      Koha's patron is over the limit, and the renewal is refused exactly
      where Koha answers `too_much_owing`.
24. **The group "Desk blocks"** (evolution roadmap item `W1-8c`). Its
    choices are the rows of the block matrix
    ([desk exceptions](../circulation/desk-exceptions.md)); each blocks
    patrons, so a change needs its reason. This item adds the debt rows:
    `circulation.desk_blocks.allow_fine_override` (Koha: `AllowFineOverride`,
    default no) and `circulation.desk_blocks.all_fines_need_override` (Koha:
    `AllFinesNeedOverride`, default yes), boolean columns of the institution
    row (migration 226), read at the desk and over SIP2. The switch from Koha
    saves them like every boolean choice (item 22). Their effect and their
    proof against the oracle are in desk exceptions, items 8 to 15. Pull
    request 3 adds the overdue-renewal row,
    `circulation.desk_blocks.overdues_block_renewing` (Koha:
    `OverduesBlockRenewing`, default `allow`), the first choice of the type
    `options`: a closed list of words, declared in the registry with Koha's
    default among them, kept as a text column whose `CHECK` holds the same
    list (migration 229). The screen offers them as one radio button each;
    the command refuses any other word (`WrongType`); the switch from Koha
    saves the value only when Koha's text is exactly one of the words. Its
    preview counts the open loans whose renewal the overdues refuse now and
    with the value previewed. Its effect and proof are in desk exceptions,
    items 16 to 18. Item `W2-25` adds one more choice about blocking a
    patron, `circulation.desk_blocks.restrict_failed_notices` (Koha:
    `RestrictPatronsWithFailedNotices`, default no), whether a notice that
    fails for want of a good address restricts its patron. Its preview
    counts the patrons who asked for notices and have no address for one of
    them ([notices](../circulation/notices.md), items 17a to 17e).
25. **The group "Closed days"** (evolution roadmap item `W1-8d`). Its
    choices decide how closed days count in fines, suspensions and notice
    deadlines; all change what patrons pay or how long they are blocked, so
    a change needs its reason. One migration (230) adds the six columns of
    the group to the institution row, each nullable (empty means the file
    or Koha's default): `fines_calendar` and `suspensions_calendar` (text,
    `options`), `fines_include_grace_period`,
    `charge_fines_on_closed_days`, `cumulative_restriction_periods` and
    `overdue_notice_calendar` (boolean). Pull request 1 declares and uses
    the three fine choices ([overdue fines](../circulation/fines.md), items
    12 and 13); pull request 2 the two suspension choices,
    `circulation.closed_days.suspensions_calendar` and
    `circulation.closed_days.cumulative_restriction_periods`
    ([suspension](../circulation/suspension.md), item 13), which block
    patrons; pull request 3 the notice choice,
    `circulation.closed_days.overdue_notice_calendar`
    ([notices](../circulation/notices.md), item 9), read by the daily
    notices run. With the three pull requests every Koha preference of the
    group is a choice; `CalculateFinesOnReturn` and
    `NoRenewalBeforePrecision` stay fixed, as decision F-01 says. The type `options` now also takes Koha's own
    words as they are written (`noFinesWhenClosed`): a word of ASCII
    letters and digits that starts with a letter. The switch from Koha
    saves each choice like the others of its type (item 22). These choices
    have no impact preview: which loans a change touches depends on future
    closed days, so the screen shows no count for them.

26. **The group "Holds and loan period"** (evolution roadmap item `W2-20`,
    PR 3; [shorter loan when holds wait](../circulation/high-holds.md),
    items 7 to 11). Its five choices come from the five
    `decreaseLoanHighHolds` preferences and bring two types. A **whole
    number** (`whole_number`, Koha's `integer` preferences) is kept as an
    integer column whose `CHECK` holds it between 0 and 4294967295; Koha's
    empty default is read as 0; the screen offers one text field and refuses
    anything but digits, saying so. A **set of options** (`option_set`,
    Koha's `multiple` preferences) declares one to 16 words, like `options`,
    and Koha's default among them; it is kept as Koha's text, the words of
    the set joined by commas in the declared order, empty for none; the
    screen offers one checkbox each, and no box checked saves the empty set,
    which differs from "Use the default". The History logs a set as the list
    of its words. Migration 231 adds the five columns. These choices have no
    impact preview: which loans a change shortens depends on the holds at
    each future checkout. Item `W2-26` adds a set of its own to the group,
    `circulation.holds.patron_changes_pickup` (Koha:
    `OPACAllowUserToChangeBranch`, default none): the states in which a
    patron moves their own hold to another pickup branch, on the OPAC and
    through the API ([patron account](../opac/patron-account.md), item 25b).
    Its preview counts the holds there are now that their patrons may move,
    with the value in force and with the one previewed. Its migration adds
    its column. Item `W4-13` adds `circulation.holds.any_edition` (no
    preference of Koha decides it; default no): whether holds are taken on any
    edition of a Work, at the desk, on the OPAC and through the API
    ([any edition](../circulation/any-edition.md), item 18). The same item adds `circulation.loans.patron_loan_notes`
    (Koha: `AllowCheckoutNotes`, default no): whether patrons write notes
    about their loans, on the OPAC and through the API
    ([notes about loans](../circulation/loan-notes.md), item 1). It has no
    preview, since what patrons will write is not known; turning it off
    leaves the notes already written to the staff. Its migration adds its
    column.

26b. **A second choice in the group "Loans and due dates"** (item `W2-26`):
    `circulation.loans.loan_count_fields` (Koha: `StatisticsFields`), the
    fields that split the loan counts of the patron record
    ([loan counts](../circulation/loan-counts.md), items 5 and 6). Koha joins
    the names by bars, and an empty preference is its default. It has no
    impact preview: it changes how a page counts.

27. **The group "Enrolment"** (evolution roadmap item `W2-24`, PR 1;
    [the notice that an enrolment is about to end](../circulation/expiry-notices.md),
    items 1 and 8). Its choice, `membership_expiry_days_notice`, comes from
    `MembershipExpiryDaysNotice`: a whole number of days, zero for no
    notice. Its impact preview counts the patrons whose enrolment ends that
    many days from today, and how many of them the run would tell; a preview
    is asked with the moment the screen was opened, never the store's clock.
    `notify_borrower_departure`, from `NotifyBorrowerDeparture` (30 by
    default), is how many days before the end the record, the patron's
    account and the terminal warn about it (the same document, items 11 to
    15); its preview counts who has the warning now and would have it.
    `cardnumber_shortest` and `cardnumber_longest` both come from
    `CardnumberLength` ([patrons](../circulation/patrons.md), items 53 to
    57) and have no preview: no number on file changes.
    `dependent_prefill_fields`, from `PrefillGuaranteeField`, names the
    fields a dependent's form copies from the guarantor
    ([guarantors](../circulation/guarantors.md), items 16 to 20). Koha lists the parts of an address as columns:
    the entry keeps `address` as the option and the others under
    `koha_always`. It has no preview: it fills in a form and writes nothing.
    `update_expiry_date_on_category_change` and
    `update_messaging_prefs_on_category_change` say what a patron who changes
    category takes from the new one ([patrons](../circulation/patrons.md),
    items 58 to 62). They have no preview:
    a change writes on no patron.
    `patron_age_restriction` and `patron_self_registration_age_restriction`
    are the greatest age at which someone is registered, at the desk and on
    the portal ([patrons](../circulation/patrons.md), items 63 to 67). They have no preview: no patron on file changes.
    `show_patron_first_name` says whether a patron search also shows the first
    name of who uses a preferred name ([patrons](../circulation/patrons.md),
    item 71). It has no preview: it changes
    what a list says, not a record.
    `category_change_by_age` says whether who grew past the ages of their
    category goes to the next one by itself ([ages of a
    category](../circulation/category-ages.md), items 16 to 21), in the column
    of migration 306. Koha has a scheduled job in its place. Its preview counts
    the patrons the next run would change.
    `fee_on_category_change`, from `FeeOnChangePatronCategory`, says whether a
    patron who changes category pays the enrolment fee of the new one ([the
    enrolment fee](../circulation/enrolment-fee.md), item 6). It has no
    preview: it posts nothing on an account by itself.
    `patron_folded_fields` says which fields the desk form keeps folded
    ([patron form](../circulation/patron-form.md), items 11 to 14), from Koha's
    `CollapseFieldsPatronAddForm` and `PatronQuickAddFields`. It has no preview: it changes how a form is drawn.
    `notice_email` says which of a patron's two addresses the notices go to,
    from Koha's three preferences on the same question
    ([patrons](../circulation/patrons.md), items 75 to 81). It has no preview: it changes the next notices, not a
    record.
    PR 4 adds [the library's patron form](../circulation/patron-form.md): two
    sets of patron fields, `patron_required_fields` and
    `patron_hidden_fields`, from `BorrowerMandatoryField` and
    `BorrowerUnwantedField`. Koha joins those by bars and by default names the
    surname and the card number, which Elzevir always requires: the entry
    lists them under `koha_always`, and they are no option. Migration 252 adds
    the columns. They have no impact preview: a change writes on no patron.
28. **The domain "catalog"** (evolution roadmap item `W3-02`). Its row is
    `catalog_settings`, which already holds the barcode format. Its choices
    have an enumeration of their own, so the exhaustive matches of
    circulation do not answer for them, nor the other way round. Its first
    choice is `catalog.bin.bin_days`: how long the bin keeps a deletion
    before listing it for review
    ([the bin](../catalog/record-bin.md), items 47 to 51). In Koha it is no
    preference, but the option `--deleted-catalog` of the job
    `cleanup_database.pl`, which a new installation does not schedule: the
    default is 0, for ever. The switch from Koha brings nothing for it,
    because the dump does not say how the server's jobs are scheduled.
    Its second is `catalog.bin.bin_auto_purge`: whether what is past that
    period is deleted for good by itself, once a day, off by default
    (the same specification, items 55 and 56).
    Its third is `catalog.portal.opac_on_order` (item `W3-22`): whether the
    OPAC says how many copies of a title are on the way
    ([orders](../acquisitions/orders.md), item 24a), from Koha's
    `OPACAcquisitionDetails`, off by default. The switch saves the value
    Koha had.
    Its fourth is `catalog.portal.missed_search_days` (item `W4-09`): for
    how many days the searches of the public without a result are kept
    ([searches without a result](../opac/searches-without-result.md), items
    19 to 22), 180 by default and none at 0. Koha has nothing like it.
    Its fifth is `catalog.portal.harvest_items` (item `W4-17`): whether the
    Items go out with the records other catalogs harvest
    ([OAI-PMH](../opac/oai-pmh.md), items 15a and 15b), off by default. In
    Koha it is `include_items` in the file `OAI-PMH:ConfFile` names. The dump
    does not have that file, so the switch saves nothing and asks the library
    to choose.
    Its sixth is `catalog.portal.record_reports` (item `W4-11`): who may
    report a mistake in a record of the OPAC
    ([mistakes reported](../opac/record-reports.md), item 1), from Koha's
    `OpacCatalogConcerns`, nobody by default. The switch saves `patrons`
    where Koha had it on.
    Its seventh is `catalog.portal.popular_titles` (item `W4-11`): whether the
    OPAC has the page of the most borrowed and most held titles
    ([showcases of use](../opac/showcases-of-use.md), item 5), from Koha's
    `OpacTopissue`, off by default.
    Its eighth is `catalog.portal.next_shelf` (item `W4-11`): whether the
    OPAC shows what stands beside an Item, and how far a shelf goes
    ([next shelf](../opac/next-shelf.md), item 1), from Koha's
    `OPACShelfBrowser` and the three `ShelfBrowserUses…`, all on by default.
    Its ninth is `catalog.portal.page_problems` (item `W4-11`): who may
    report a problem in a page of the OPAC
    ([page problems](../opac/page-problems.md), item 1), from Koha's
    `OPACReportProblem`, nobody by default.
    Its ninth is `catalog.portal.own_searches` (item `W4-12`): whether a
    visitor finds again in the OPAC what they searched for in the visit
    ([own searches](../opac/own-searches.md), item 1), from Koha's
    `EnableOpacSearchHistory`, on by default.
29. **Its command and its screen.** `catalog_settings.choose` saves one
    choice, or empties it, over the version of the row the person read, and
    refuses a stale one like item 13. The screen is
    `/equipe/admin/lixeira`, apart from the circulation choices, with the
    same parts: the value in force with its source, the preview, the last
    change with its undo. The copies on the way have a form of their own on
    `/equipe/admin/visibilidade`, where the library says what the public
    sees; in place of a preview it says how many titles it is about now.
    Sending the Items has its own on `/equipe/admin/coleta`, beside the sets,
    with the number of records it is about.
30. **Its History** is the catalog settings' (entity `Settings`, id 1), with
    the lines of item 21.

31. **The group "Messages about the account"** (evolution roadmap item
    `W2-25`, PR 2; [messages about the account](../circulation/account-messages.md),
    item 1). Its three yes-or-no choices come from `AutoEmailNewUser`,
    `NotifyPasswordChange` and `AutomaticEmailReceipts`. They have no
    impact preview: which patrons are told depends on what happens to
    their accounts from then on.

32. **The group "Privacy", and a choice Koha does not have** (evolution
    roadmap item `W2-05`, PR 4; interaction specification, §24.4, item 5).
    `service_idle` is how long a service in progress at the desk lasts
    without a request of its session: 5, 10, **15** (the default), 30 or 60
    minutes. It is a closed list on purpose. The service points at a patron
    from a screen that may be unattended, so the library picks how long that
    may last and cannot turn the end off.

    Koha keeps no service in progress, so it has no preference to tie the
    choice to, and no scheduled job either. The registry accepts a choice
    with neither `koha_origin` nor `koha_job` only with `no_koha_origin`,
    the reason, which the screen shows where it names the origin of the
    others. In that case `koha_default` holds Elzevir's own
    default, and the screen calls it so, never Koha's. The switch from Koha
    brings nothing for it.

    A saved value applies from the next record opened at the desk; a service
    already in progress keeps the time it began with, and the preview says
    this in place of a count, because each service lives only in the memory
    of its session. When the choices cannot be read, the default stands: the
    service always ends. The choice needs the permission **privacy policy**
    and no reason. The migration that adds the column gives that permission
    to whoever holds the system.

    Item `W2-26` adds `circulation.privacy.policy_consent` to the group
    (Koha: `PrivacyPolicyConsent`, default no): whether patrons are asked
    to accept the library's privacy policy, and whether the account closes
    until they do ([privacy policy](../opac/privacy-policy-consent.md),
    item 2). It needs the same permission. Its preview counts the patrons
    who can sign in and have not accepted.

33. **The group "Notices of renewals and new holds"** (evolution roadmap
    item `W2-25`, PR 4; [its specification](../circulation/renewal-and-hold-placed-notices.md),
    item 1). Its three yes-or-no choices come from `RenewalSendNotice`,
    `EmailPatronWhenHoldIsPlaced` and `emailLibrarianWhenHoldIsPlaced`.
    The last one has an impact preview: how many branches have no e-mail
    address, and so would receive nothing.

34. **The group "Printed notices"** (evolution roadmap item `W2-25`,
    PR 5; [notices](../circulation/notices.md), items 33a to 33f). From
    `PrintNoticesMaxLines`, a whole number: the most items a printed
    overdue notice lists, zero for all of them. Its impact preview says
    how many overdue notices wait to be printed and how many would be
    cut. From `EmailOverduesNoEmail`, yes or no: whether the library is
    told of the overdue notices that wait on paper for want of an e-mail
    address. Its preview says how many branches have no address.

35. **The group "Search at the desk"** (evolution roadmap item `W2-10`, PR 3;
    [from the barcode box to the catalog](../circulation/desk-search.md)).
    Its choice, `item_barcode_fallback_search`, comes from
    `itemBarcodeFallbackSearch`: whether a code no Item has is looked for in
    the catalog at the checkout. Migration 262 adds the column. It has no
    impact preview, because it changes no loan and no record.
36. **The group "Returns the patron claims"** (evolution roadmap item
    `W3-19`, part 2; [return claims](../circulation/return-claims.md), items
    3, 5 and 19). `claim_returned_charge_fee`, from
    `ClaimReturnedChargeFee`, is one of `ask` (the default), `charge` and
    `no_charge`: whether the patron is charged for the loss when the claim
    is made. Saving it asks for a reason, as every choice about money does.
    `claim_returned_lost_value`, from `ClaimReturnedLostValue`, is
    the lost status a claimed Item gets; zero, the default, uses
    number 1, Lost. Neither has a preview: what patrons will claim is not known,
    and no open claim changes. Its migration adds the two columns.
    Part 4 adds three: `claim_returned_term_days`, with no Koha origin, the
    days an open claim waits before the Item is given up as lost;
    `claim_returned_warning_threshold`, from
    `ClaimReturnedWarningThreshold`, above which the patron record warns;
    and `clean_up_return_claims_days`, from `CleanUpDatabaseReturnClaims`,
    the days a settled claim is kept. Zero is the default of each: no term,
    a warning at the first claim, and claims kept always. The first and the
    last have a preview of the claims the next run gives up or erases.
    Saving the term asks for a reason, because giving an Item up may charge
    for it.
37. **The group "Lost items"** (evolution roadmap item `W3-19`;
    [lost items](../circulation/lost-items.md), item 21).
    `update_item_lost_status_when_paid`, from
    `UpdateItemLostStatusWhenPaid`, and
    `update_item_lost_status_when_writeoff`, from
    `UpdateItemLostStatusWhenWriteoff`, are the lost status an Item gets
    once its loss is paid in full, or written off. Zero, the default, leaves
    the one it has. Neither has a preview: they change nothing until a
    payment. Their migration adds the two columns.
38. **An Item not on the shelf** (evolution roadmap item `W3-19`;
    [holds to pull](../circulation/holds-to-pull.md), item 10), in the group
    "Holds and loan period". `can_mark_holds_to_pull_as_lost`, from
    `CanMarkHoldsToPullAsLost`, is one of `do_not_allow` (the default),
    `allow` and `allow_and_notify`. `update_item_when_lost_from_hold_list`,
    from `UpdateItemWhenLostFromHoldList`, is the lost status the Item gets;
    zero, the default, uses number 1. The switch reads the number
    from the line `itemlost` of Koha's list. Neither has a preview: which
    Items will not be found is not known. Their migration adds the two
    columns.

28. **`require_payment_method`** (evolution roadmap item `W2-13`;
    [the patron's account](../circulation/account.md), item 54), in the group
    "Debt and fines", comes from `RequirePaymentType`: yes or no, no by
    default. Saving it asks for a reason, as every choice about money does.
    It has no impact preview: it changes no loan, hold or debt, only
    what the desk must say from then on.
29. **The loan and enrolment choices the file could already set** (evolution
    roadmap item `W2-28`, first group). Seven keys of `[circulation]` in
    `elzevir.toml` become choices: `renewal_base`, `automatic_renewal_base`,
    `automatic_renewal_notices`, `patrons_control_automatic_renewal`,
    `on_site_checkouts` and `record_local_use` in the group "Loans and due
    dates", and `enrolment_renewal_base` in the group "Enrolment". Migration
    247 adds one column each, empty at first, so updating Elzevir changes
    no value in force: the file keeps deciding until someone saves here. The
    order is the saved value, then the file, then Koha's default (ADR 0021,
    item 4). The values are Koha's words: `date_due` or `now`; `now`,
    `dateexpiry` or `combination`; and for `AutoRenewalNotices`,
    `preferences` (each patron's choice) or `never`. The switch from Koha
    saves them in the row and no longer writes them to the file; `cron`
    is saved as `never`, because it sends a notice only when the daily run
    is given `--send-notices`, which Koha's packaged run is not. They change
    no debt and block no one, so saving asks for no reason, and they have no
    impact preview: nothing recorded changes. The desk, the patron's account
    and the enrolment renewal read the policy at each request, so a saved
    choice applies without a restart; the periodic run reads it when it runs.
30. **What the server's file says.** For a choice that the file sets and
    the library has not saved, the source line names the key (item 17). When
    the library's saved value differs from the file's, the screen says which
    value the file has and that it is not in use. A group with
    values of the file still in force has the button "Bring from the
    server's file", with the choices and values it will save: one
    `circulation_settings.take_file` command, over the version read, that
    saves them all or none, in the History like any change, each undone on
    its own. It brings only what the account may change and never replaces a
    saved value. The writer refuses values changed with different
    permissions (`OtherPermission`), and one that needs a reason
    (`ReasonRequired`), since the file gives none. A group with nothing to
    bring answers 422 and says so.
31. **The group "Holds"** (evolution roadmap item `W2-28`, second group).
    Migration 290 adds three columns, empty at first:
    - `circulation.holds.patrons_suspend_holds` (Koha: `SuspendHoldsOpac`,
      yes): whether patrons suspend and resume their own holds in the OPAC
      and the API ([patron account](../opac/patron-account.md), item 25a).
      The file's `patrons_suspend` decides while nothing is saved.
    - `circulation.holds.expire_waiting_holds` (Koha:
      `ExpireReservesMaxPickUpDelay`, no): whether the hourly run cancels a
      hold whose last day to pick up has passed
      ([holds](../circulation/holds.md), item 18). The file's
      `expire_waiting` decides while nothing is saved. The run reads the
      choice each hour, so it applies without a restart.
    - `circulation.holds.total_holds_limit` (Koha: `maxreserves`, 50): the
      most holds a patron has at one time, at the desk, in the OPAC and in the
      API ([holds](../circulation/holds.md), item 3). Zero, and Koha's empty
      value, are no limit. It has no key in the file. The limits by category
      and policy stay rules ([rules](../circulation/rules.md)) and apply on
      top of it.

    None asks for a reason. Item 30 applies to the two the file sets. The
    switch from Koha saves the three and no longer writes the first two to
    the file. Proof against the oracle for the total:
    `tools/koha-parity/total_holds.pl` runs `Koha::Patron::can_place_holds`
    with `maxreserves` empty, `0`, `1`, `2` and `50` for a fictional patron
    with 0 to 3 holds; the domain test replays each line through
    `CirculationPolicy::resolve` with the value the switch saves.
32. **The checkout rows of the group "Desk blocks"** (evolution roadmap item
    `W2-28`, third group). Migration 292 adds three columns, empty at first:
    `circulation.desk_blocks.allow_too_many_override` (Koha:
    `AllowTooManyOverride`, yes),
    `circulation.desk_blocks.allow_not_for_loan_override` (Koha:
    `AllowNotForLoanOverride`, no) and
    `circulation.desk_blocks.lost_item_checkout` (Koha: `IssueLostItem`,
    `confirm`, `alert` or `nothing`; `alert`). They have no key in the file,
    a change needs its reason, and the switch from Koha saves them. Their
    effect and their proof against the oracle are in
    [desk exceptions](../circulation/desk-exceptions.md), items 21 to 24.
33. **The check-in rows of the group "Desk blocks"** (evolution roadmap item
    `W2-28`, fourth group). Migration 292 adds two columns, empty at first:
    `circulation.desk_blocks.block_withdrawn_returns` (Koha:
    `BlockReturnOfWithdrawnItems`, yes) and
    `circulation.desk_blocks.block_lost_returns` (Koha:
    `BlockReturnOfLostItems`, no). They have no key in the file, a change
    needs its reason, and the switch from Koha saves them. Their effect at
    the desk and over SIP2 and their proof are in
    [desk exceptions](../circulation/desk-exceptions.md), items 25 to 27.
34. **The patron rows of the group "Desk blocks"** (evolution roadmap item
    `W2-28`, fifth group). Migration 292 adds two columns, empty at first:
    `circulation.desk_blocks.overdues_block_checkout` (Koha:
    `OverduesBlockCirc`, `noblock`, `confirmation` or `block`; `noblock`) and
    `circulation.desk_blocks.restriction_blocks_renewing` (Koha:
    `RestrictionBlockRenewing`, no). They have no key in the file, a change
    needs its reason, and the switch from Koha saves them. Their effect and
    their proof are in
    [desk exceptions](../circulation/desk-exceptions.md), items 28 to 30.
35. **The row of an Item on loan to another patron** (evolution roadmap item
    `W2-28`, sixth group). Migration 292 adds one column, empty at first:
    `circulation.desk_blocks.auto_return_checked_out` (Koha:
    `AutoReturnCheckedOutItems`, no). It has no key in the file, a change
    needs its reason, and the switch from Koha saves it. Its effect and its
    proof are in [desk exceptions](../circulation/desk-exceptions.md), items
    31 and 32.
36. **The patron's account in the OPAC, a second row** (evolution roadmap
    item `W2-28`, seventh group). The domain `opac` has its own row,
    `opac_account_settings` (migration 303), with one column per choice, empty at
    first:
    - `opac.account.patron_details` (Koha: `OPACPatronDetails`, yes):
      whether patrons ask to change their details;
    - `opac.account.approve_details` (Koha:
      `AutoApprovePatronProfileSettings`, no): whether those changes apply
      without the staff;
    - `opac.account.password_change` (Koha: `OpacPasswordChange`, yes):
      whether signed-in patrons change their own password.

    They were keys of `[opac]` in `elzevir.toml`, which still give the value
    while nothing is saved, as in item 29; "Bring what the file says" (item
    30) saves them. No value in force changes when Elzevir is updated. The
    account's pages read the policy at each request, so a change applies
    without a restart. The permission is "circulation policy": these choices
    move no money and block no patron.
    - **One version per row.** Each form and each "bring" button carries the
      version of the row that keeps its choice, so saving a choice about the
      account does not make a circulation form stale. Values of two rows are
      never taken together (`OtherRow`).
    - **One History.** Both rows are changed by the same commands and show in
      the History of the choices page.
    - Password recovery and list sharing followed in item 89.
      Self-registration followed in item 90.
37. **The money of a lost Item, in the group "Debt and fines"** (evolution
    roadmap item `W2-28`, eighth group). Migration 304 adds four columns,
    empty at first: `circulation.debt.charge_lost_items` (Koha:
    `WhenLostChargeReplacementFee`, yes),
    `circulation.debt.forgive_lost_item_fine` (Koha: `WhenLostForgiveFine`,
    no), `circulation.debt.lost_refund_days` (Koha:
    `NoRefundOnLostReturnedItemsAge`, no term) and
    `circulation.debt.paid_lost_refund_days` (Koha:
    `NoRefundOnLostFinesPaidAge`, no term). None has a key in the file, a
    change needs its reason, and the switch from Koha saves them. Their
    effect and their proof are in
    [lost Items](../circulation/lost-items.md), items 4, 12, 16 and 20.
38. **Credits that pay by themselves** (evolution roadmap item `W2-28`,
    ninth group). Migration 304 adds one column, empty at first:
    `circulation.debt.auto_use_credits` (Koha: `AccountAutoReconcile`, no),
    in the group "Debt and fines". It has no key in the file, a change needs
    its reason, and the switch from Koha saves it. Its effect is in
    [account](../circulation/account.md), item 40.
39. **The row of a title already on loan to the patron** (evolution roadmap
    item `W2-28`, tenth group). Migration 310 adds one column, empty at
    first: `circulation.desk_blocks.allow_several_copies` (Koha:
    `AllowMultipleIssuesOnABiblio`, yes). It has no key in the file, a change
    needs its reason, and the switch from Koha saves it. Its effect and its
    proof are in [desk exceptions](../circulation/desk-exceptions.md), items
    33 and 34.
40. **Holds filled at check-in** (evolution roadmap item `W2-28`, eleventh
    group). Migration 310 adds one column, empty at first:
    `circulation.holds.fill_holds_at_checkin` (Koha: `HoldsAutoFill`, no). It
    has no key in the file, and the switch from Koha saves it. Its effect is
    in [holds](../circulation/holds.md), item 14a.
41. **What may be held** (evolution roadmap item `W2-28`, twelfth group).
    Migration 310 adds two columns, empty at first:
    `circulation.holds.holds_on_damaged_items` (Koha:
    `AllowHoldsOnDamagedItems`, yes) and
    `circulation.holds.holds_on_own_loans` (Koha:
    `AllowHoldsOnPatronsPossessions`, yes). They have no key in the file, and
    the switch from Koha saves them. Their effect is in
    [holds](../circulation/holds.md), item 6a, proved by
    `tools/koha-parity/hold_subjects.pl`, recorded on Koha 26.05.06 on
    2026-12-22, and `crates/elzevir-domain/src/policy_hold_subjects_oracle.rs`.
42. **Staff and access, a third row** (evolution roadmap item `W2-28`,
    thirteenth group). The domain `staff` has its own row, `staff_settings`
    (migration 311), as item 36 gave the domain `opac` one, with two columns,
    empty at first:
    - `staff.accounts.protect_system_accounts` (Koha:
      `ProtectSuperlibrarianPrivileges`, yes);
    - `staff.accounts.record_sign_ins` (Koha: `AuthSuccessLog`, no).

    They have no key in the file, and the switch from Koha saves them. The
    permission is **system**, a third one a choice may name, so an account
    that has only it also opens the choices page. Their effect is in
    [staff profiles](staff-profiles.md), items 25a and 48a. They decide in
    the staff interface alone: the OPAC, the API and SIP2 change no staff
    account and sign no staff member in by password.
43. **Closed days in the pickup of a hold, in the group "Closed days"**
    (evolution roadmap item `W2-28`, fourteenth group). Migration 317 adds two
    columns, empty at first:
    `circulation.closed_days.pickup_skips_closed_days` (Koha:
    `ExcludeHolidaysFromMaxPickUpDelay`, no) and
    `circulation.closed_days.expire_holds_on_closed_days` (Koha:
    `ExpireReservesOnHolidays`, yes). They have no key in the file, and the
    switch from Koha saves them. Their effect is in
    [holds](../circulation/holds.md), items 12a and 18a, proved by
    `tools/koha-parity/hold_closed_days.pl` and
    `crates/elzevir-domain/src/policy_hold_closed_days_oracle.rs`.
44. **The end of an overdue suspension and the automatic renewal of who owes**
    (evolution roadmap item `W2-28`, fifteenth group). Migration 317 adds two
    columns, empty at first:
    `circulation.desk_blocks.overdue_restriction_end` (Koha:
    `AutoRemoveOverduesRestrictions`, `no`), in the group "Desk blocks and
    exceptions", and `circulation.debt.debt_blocks_automatic_renewal` (Koha:
    `FineNoRenewalsBlockAutoRenew`, no), in the group "Debt and fines". Both
    need the money permission and a reason, have no key in the file, and are
    saved by the switch from Koha. Their effect is in
    [notices](../circulation/notices.md), item 17a, and
    [automatic renewal](../circulation/automatic-renewal.md), item 5a, proved
    by `tools/koha-parity/overdue_restrictions.pl` and
    `crates/elzevir-domain/src/policy_overdue_ends_oracle.rs`.
45. **Renewal when other copies fill the holds, in the group "Holds"**
    (evolution roadmap item `W2-28`, sixteenth group). Migration 317 adds one
    column, empty at first: `circulation.holds.renew_when_copies_fill_holds`
    (Koha: `AllowRenewalIfOtherItemsAvailable`, no). It has no key in the file
    and is saved by the switch from Koha. Its effect is in
    [renewal](../circulation/renewal.md), item 2a, proved by
    `tools/koha-parity/renewal_other_copies.pl` and
    `crates/elzevir-domain/src/policy_other_copies_oracle.rs`.
46. **What keeps an Item from being withdrawn, in the group "Desk blocks and
    exceptions"** (evolution roadmap item `W2-28`, seventeenth group).
    Migration 317 adds one column, empty at first:
    `circulation.desk_blocks.block_withdrawing_when` (Koha:
    `PreventWithdrawingItemsStatus`, nothing), a set of `checkedout` and
    `intransit`. It has no key in the file and is saved by the switch from
    Koha. The block matrix shows it in two rows, one for each situation. Its
    effect is in [lost items](../circulation/lost-items.md), item 6, proved
    by `tools/koha-parity/withdrawal_blocks.pl`.
47. **Lending an Item held for another patron, in the group "Desk blocks and
    exceptions"** (evolution roadmap item `W2-28`, eighteenth group).
    Migration 325 adds one column, empty at first:
    `circulation.desk_blocks.allow_held_item_checkout` (Koha:
    `AllowHoldCheckoutOverride`, yes). It needs the money permission and a
    reason, has no key in the file, and is saved by the switch from Koha.
    Its effect is in [desk exceptions](../circulation/desk-exceptions.md),
    item 36.
48. **Wrong passwords and the length of a staff session, in the group "Staff and
    access"** (evolution roadmap item `W2-28`, nineteenth group). Migration 325
    adds two columns to `staff_settings`:
    - `staff.accounts.wrong_passwords_before_wait` (Koha:
      `FailedLoginAttempts`, empty), empty at first. Koha counts nothing
      without a number; here zero, which is what empty means, is the usual
      five, because a door that never slows a guess is not offered. It
      decides for the staff sign-in ([staff profiles](staff-profiles.md),
      item 22) and for the patron's, in the OPAC, in the API
      ([patron account](../opac/patron-account.md), item 7) and at the
      self-check terminals ([SIP2](../circulation/sip2.md), items 18a and
      21b).
    - `staff.accounts.session_minutes` (Koha: `timeout`, one day), in minutes.
      The registry entry has `"unit": "minutes"`, and Koha's text is read as
      Koha reads it: `1d`, `8h`, or seconds, rounded up to the minute. Its
      effect is in [staff profiles](staff-profiles.md), item 26a. The
      migration saves the eight hours that every session had, as the
      library's own value: Koha's one day would leave a shared desk open
      overnight. "Use Koha's value" goes to one day, and the switch from Koha
      saves the time a library changed there.

    Both need the system permission and have no key in the file. The counts
    and the sessions are in memory, so the web layer is given the two values
    when it starts, after each change on the choices page, and at each staff
    sign-in that works, which also brings what another process saved. Open
    sessions follow the new time at once.
49. **What is done to a scanned barcode, in the group "Loans and due dates"**
    (evolution roadmap item `W2-28`, twenty-first group). Migration 325 adds one
    column, empty at first: `circulation.loans.barcode_filter` (Koha:
    `itemBarcodeInputFilter`, nothing). Koha leaves the preference empty until
    someone chooses, and its list calls that `OFF`, so the registry reads an
    empty default as `OFF` where a list has it. It has no key in the file and
    is saved by the switch from Koha. Its effect is in
    [checkout](../circulation/checkout.md), item 12a.
50. **The pickup branch a hold starts with, in the group "Holds"** (evolution
    roadmap item `W2-28`, twenty-fourth group). Migration 334 adds one column,
    empty at first: `circulation.holds.default_pickup` (Koha:
    `DefaultHoldPickupLocation`, the branch of the staff member). It has no key
    in the file and is saved by the switch from Koha. Its effect is in
    [holds](../circulation/holds.md), item 3a.
50a. **Whether the library issues discharges, in the group "Discharge"** (evolution
    roadmap item `Q-01`). Migration 337 adds one column for it, empty at first:
    `circulation.discharges.use_discharge` (Koha: `useDischarge`, no). It has no
    key in the file and is saved by the switch from Koha. Its effect is in
    [discharge](../circulation/discharge.md), item 11.
    The same migration added the column of
    `circulation.discharges.discharge_on_date_at_once` (no at first, with nothing
    like it in Koha): whether a request "on the date" is issued without waiting
    for a person (item 22 there).
51. **The day a hold ends by itself, in the group "Holds"** (evolution roadmap
    item `W2-28`, twenty-fifth group). Migration 339 adds three columns, empty
    at first, and the last day asked for to each hold:

    1. `circulation.holds.default_end` (Koha: `DefaultHoldExpirationdate`, off):
       whether a hold nobody gave a last day to ends after a time.
    2. `circulation.holds.default_end_after` (Koha:
       `DefaultHoldExpirationdatePeriod`, 0): how many units of time, with zero
       for never.
    3. `circulation.holds.default_end_unit` (Koha:
       `DefaultHoldExpirationdateUnitOfTime`, days): days, weeks, months or
       years.

    They have no key in the file and are saved by the switch from Koha, which
    also brings the last day of each hold. Their effect is in
    [holds](../circulation/holds.md), item 9a.
52. **Holds for a later day, in the group "Holds"** (evolution roadmap item
    `W2-28`, twenty-sixth group). Migration 339 adds five columns, empty at
    first, and the first day asked for to each hold:

    1. `circulation.holds.later_day` (Koha: `AllowHoldDateInFuture`, off):
       whether a hold may enter the queue on a later day.
    2. `circulation.holds.patrons_choose_later_day` (Koha:
       `OPACAllowHoldDateInFuture`, off): whether patrons may choose it too,
       where the first one is on.
    3. `circulation.holds.required_days` (Koha: `OPACMandatoryHoldDates`,
       none): the days a patron must give, `OFF`, `start`, `end` or `both`.
       Koha leaves the first one empty.
    4. `circulation.holds.count_days_ahead` (Koha: `ConfirmFutureHolds`, 0):
       how many days before its first day such a hold already counts.
    5. `circulation.holds.later_day_blocks_renewal` (Koha:
       `FutureHoldsBlockRenewals`, off): whether it also stops a renewal then.

    They have no key in the file and are saved by the switch from Koha, which
    also brings the first day of each hold. Their effect is in
    [holds](../circulation/holds.md), item 3b, and
    [renewal](../circulation/renewal.md), item 2b.
53. **The patron whose enrolment ended, and credits in the renewal debt**
    (evolution roadmap item `W2-28`, twenty-seventh group). Migration 344 adds
    two columns, empty at first:

    1. `circulation.enrolment.expired_patron_may_not` (Koha:
       `BlockExpiredPatronOpacActions`, none), in the group "Enrolment": which
       of `hold` and `renew` a patron whose enrolment ended no longer does on
       their own. Koha's third action, `ill_request`, has no counterpart while
       there are no interlibrary loans, and the switch from Koha leaves it out.
    2. `circulation.debt.credits_lower_renewal_debt` (Koha:
       `FineNoRenewalsIncludeCredits`, on), in the group "Debt and fines":
       whether unused credits lower the debt that stops a renewal.

    They have no key in the file and are saved by the switch from Koha. Koha
    also lets a patron category replace the first one; that waits for the
    exceptions by level (`R-03`), and the switch reads the library's value.
    Their effect is in [patron account](../opac/patron-account.md), item 23a,
    [renewal](../circulation/renewal.md), item 2, and
    [automatic renewal](../circulation/automatic-renewal.md), item 5.
54. **Marking one loan to renew itself, in the group "Loans and due dates"**
    (evolution roadmap item `W2-28`, twenty-eighth group). Migration 344 adds
    `circulation.loans.staff_set_automatic_renewal` (Koha:
    `AllowSetAutomaticRenewal`, on), empty at first: whether the desk may mark
    one loan for automatic renewal when the rule does not. It has no key in the
    file and is saved by the switch from Koha. Its effect is in
    [automatic renewal](../circulation/automatic-renewal.md), item 1.
55. **Renewing a loan when its fine is paid, in the group "Loans and due
    dates"** (evolution roadmap item `W2-28`, twenty-ninth group). Migration 344
    adds `circulation.loans.renew_when_fine_is_paid` (Koha:
    `RenewAccruingItemWhenPaid`, off), empty at first. It has no key in the file
    and is saved by the switch from Koha. Its effect is in
    [renewal](../circulation/renewal.md), item 6d. `RenewAccruingItemInOpac`
    waits for a payment in the OPAC.
56. **Picking a hold up where the title is on the shelf, in the group
    "Holds"** (evolution roadmap item `W2-28`, thirtieth group). Migration 351
    adds `circulation.holds.pickup_where_on_shelf` (Koha:
    `OPACHoldsIfAvailableAtPickup`, on), empty at first, and a mark on each
    patron category for those the rule leaves out (Koha:
    `OPACHoldsIfAvailableAtPickupExceptions`). The choice has no key in the
    file and is saved by the switch from Koha. Its effect, in the OPAC and the
    API only, is in [holds](../circulation/holds.md), item 4.10.
57. **The note of a hold, in the group "Holds"** (evolution roadmap item
    `W2-28`, thirty-first group). Migration 351 adds
    `circulation.holds.patron_notes` (Koha: `OpacHoldNotes`, off), empty at
    first, and a note to each hold. The choice has no key in the file and is
    saved by the switch from Koha, which also brings the notes the holds have.
    Its effect, in the OPAC and the API, is in
    [holds](../circulation/holds.md), item 7a; the staff write notes whatever
    it says.
58. **The closed OPAC** (evolution roadmap item `W4-07`). The row of the domain
    `opac` has one more column (migration 355), empty at first:
    `opac.portal.maintenance` (Koha: `OpacMaintenance`, no), in the group "OPAC".
    It has no key in the file, and its permission is **system**. The switch brings
    it only when it is off. Its effect is in
    [maintenance](../opac/maintenance.md).
59. **A hold filled at a terminal, in the group "Holds"** (evolution roadmap item
    `W2-28`, thirty-fourth group). Migration 357 adds
    `circulation.holds.terminal_holds_wait` (Koha: `HoldsNeedProcessingSIP`,
    off), empty at first. It has no key in the file, and the switch from Koha
    saves it. Its effect is in [holds](../circulation/holds.md), item 14b.
60. **How long the results of reports are kept** (evolution roadmap item
    `RS6-03`; [report studio](reports.md#kept-results), item 5), two
    choices in the group "Privacy", for whoever keeps the **privacy
    policy**, without a reason. `kept_patron_reports` is for a result with
    something personal of a patron: 7, 15, **30** (the default), 60, 90,
    180, or 365 days. Koha deletes such results only by a job nobody has to
    schedule, and tells neither kind apart, so this choice has no origin
    there and says why. It has no option without a limit on purpose.
    `kept_reports` is for the others: **without limit** (the default), 30,
    90, or 365 days, 2 or 5 years; its origin is the job
    `cleanup_database.pl --reports`. The validity counts from the day the
    report ran, so a shorter time ends older results as well. The preview
    says how many results are kept and how many of them the time looked at
    would end.
61. **The sounds of the desk, in the group "Staff interface"** (evolution
    roadmap item `W4-08`). Migration 362 adds one column to `staff_settings`,
    empty at first: `staff.interface.desk_sounds` (Koha: `AudioAlerts`, no).
    It needs the system permission, has no key in the file, and is saved by
    the switch from Koha. It holds for the accounts that chose nothing about
    sounds. The web layer is given it as the values of item 48. Its effect is
    in [account preferences](../interface/account-preferences.md), item 31.
62. **A hold the rules refuse, in the group "Desk blocks and exceptions"**
    (evolution roadmap item `W2-28`, thirty-sixth group). Migration 363 adds
    `circulation.desk_blocks.allow_hold_policy_override` (Koha:
    `AllowHoldPolicyOverride`, off), empty at first. It has no key in the
    file, a change needs its reason, and the switch from Koha saves it. Its
    effect and its proof are in
    [desk exceptions](../circulation/desk-exceptions.md), items 37 and 38.
63. **The Item of an expired hold, in the group "Holds"** (evolution roadmap item
    `W2-28`, thirty-seventh group). Migration 363 adds
    `circulation.holds.pass_expired_hold_on` (Koha: `ExpireReservesAutoFill`,
    off), empty at first, and to each hold the day it was passed on. It has no
    key in the file, and the switch from Koha saves it. Its effect is in
    [holds](../circulation/holds.md), item 18b.
64. **The slip of a hold printed at once, in the group "Holds"** (evolution roadmap item
    `W2-28`, thirty-eighth group). Migration 363 adds
    `circulation.holds.print_slip_when_set_aside` (Koha:
    `HoldsAutoFillPrintSlip`, off), empty at first. It has no key in the file,
    and the switch from Koha saves it. It acts only where the check-in sets
    Items aside by itself. Its effect is in
    [holds](../circulation/holds.md), item 50a.
65. **Holds on several titles at once, in the group "Holds"** (evolution roadmap item
    `W2-28`, thirty-ninth group). Migration 370 adds
    `circulation.holds.several_titles` (Koha: `DisplayMultiPlaceHold`, on),
    empty at first. It has no key in the file, and the switch from Koha saves
    it. Its effect is in [the patron's account](../opac/patron-account.md),
    item 23b, and in [holds](../circulation/holds.md), items 62 to 66.
66. **Holds on several Items at once, in the group "Holds"** (evolution roadmap item
    `W2-28`, forty-first group). Migration 370 adds
    `circulation.holds.several_items` (Koha: `DisplayMultiItemHolds`, off),
    empty at first. It has no key in the file, and the switch from Koha saves
    it. Its effect is in [holds](../circulation/holds.md), item 67, and in
    [the patron's account](../opac/patron-account.md), item 23c.
67. **The first day of the week, in the group "Staff interface"** (evolution
    roadmap item `W4-08`). Migration 371 adds one column to `staff_settings`,
    empty at first: `staff.interface.first_weekday` (Koha:
    `CalendarFirstDayOfWeek`, Sunday), a number from 0, Sunday, to 6. The rest
    is as in item 61. Its effect is in
    [account preferences](../interface/account-preferences.md), item 31, and
    [calendar](../circulation/calendar.md), item 11.
68. **The fields of an Item a limited account changes, in the group "Staff and
    access"** (evolution roadmap item `W2-28`).
    `staff.accounts.limited_item_fields` (Koha:
    `SubfieldsToAllowForRestrictedBatchmod` and
    `SubfieldsToAllowForRestrictedEditing`, empty). It decides for accounts with
    the permission `change_item_fields` and without cataloguing
    ([item batches](../catalog/item-batches.md), items 40 to 44). With nothing
    marked, they change every field, as in Koha.
69. **The Items of one's own branch, in the group "Staff interface"**
    (evolution roadmap item `W4-08`). Migration 379 adds one column to
    `staff_settings`, empty at first: `staff.interface.own_branch_items`
    (Koha: `FilterSearchResultsByLoggedInBranch`, no). The rest is as in item
    61. Its effect is in [listing](../catalog/listing.md), item 23b.
70. **Where a staff session starts, in the group "Staff and access"** (evolution
    roadmap item `R-02`, third part). Migration 380 adds three columns to
    `staff_settings`, empty at first:
    - `staff.accounts.ask_branch` (Koha: `ForceLibrarySelection`, no);
    - `staff.accounts.branch_by_network` (Koha: `StaffLoginLibraryBasedOnIP`,
      yes);
    - `staff.accounts.branch_only_from_network` (Koha:
      `StaffLoginRestrictLibraryByIP`, no).

    They need the system permission, have no key in the file, and are saved by
    the switch from Koha. Their effect is in [staff profiles](staff-profiles.md),
    items 57 to 60. With no network typed for any branch, nothing changes.
71. **The fee of a hold, in the group "Holds"** (evolution roadmap item `W2-33`).
    `circulation.holds.hold_fee_mode` (Koha: `HoldFeeMode`, `not_always`) says
    when the patron pays it, and `circulation.holds.title_hold_fee` (Koha:
    `TitleHoldFeeStrategy`, `highest`) which of the Items' fees a hold on the
    title has. The amount is the circulation rule `hold_fee`, so with no such
    rule neither changes anything. Both move money, so a change states its
    reason. Their effect is in [hold fees](../circulation/hold-fees.md), items 3
    to 7.
72. **The branch the screens of rules open at, in the group "Staff and access"**
    (evolution roadmap item `R-02`, third part). Migration 384 adds two columns
    to `staff_settings`, empty at first: `staff.accounts.loan_rules_at_session_branch`
    (Koha: `DefaultToLoggedInLibraryCircRules`, no) and
    `staff.accounts.overdue_notices_at_session_branch` (Koha:
    `DefaultToLoggedInLibraryOverdueTriggers`, no). They need the system
    permission, have no key in the file, and are saved by the switch from Koha.
    Their effect is in [staff profiles](staff-profiles.md), item 61.
73. **Suggestions in the search of patrons, in the group "Staff interface"**
    (evolution roadmap item `W4-20`). Migration 385 adds one column to
    `staff_settings`, empty at first: `staff.interface.patron_suggestions`
    (Koha: `PatronAutoComplete`, yes). It holds for every account. Its effect
    is in [suggestions while typing](../interface/bar-suggestions.md), items
    16 to 19.

74. **When a hold queue is long, in the group "Holds"** (evolution roadmap item
    `W4-01`). Migration 386 adds `circulation.holds.holds_per_item` (Koha:
    `HoldRatioDefault`, 3), empty at first: past that many holds for each Item
    in circulation, a queue calls for buying more. Zero counts as one. It has
    no key in the file, and the switch from Koha saves it. Its preview counts
    the titles whose queue is long now and with the number typed. Its effect is
    in [holds](../circulation/holds.md), item 61.
75. **How old an operation made without the server may be, in the group "Offline
    operations"** (evolution roadmap item `W6-02`). Migration 387 adds two columns to
    `circulation_settings`, empty at first. The first is
    `circulation.offline.offline_oldest_days`, from 0 to 365 (30): a line older than
    that waits for a person. Koha has no preference for it and takes a line of any age.
    The group belongs to a module, so the page and the matrix show it only while the
    module is on ([modules](modules.md), item 20). Its effect is in
    [offline circulation](../circulation/offline.md), items 21 and 36.
76. **Payments from a file, in the same group.** `circulation.offline.offline_payments`
    (yes). With "no", a payment that a file brings waits for a person, who records it
    or discards it. Koha has no preference for it and always records it. Its effect is
    in [offline circulation](../circulation/offline.md), items 21 and 36.
77. **On-site loans in the loan limit, in the group "Loans and due dates"**
    (evolution roadmap item `W2-29`). Migration 390 adds
    `circulation.loans.on_site_counts_in_limit` (Koha:
    `ConsiderOnSiteCheckoutsAsNormalCheckouts`, on), empty at first. It has no
    key in the file, and the switch from Koha saves it. Its effect is in
    [checkout](../circulation/checkout.md), item 4.
78. **From on-site to regular in one step, in the group "Loans and due dates"**
    (evolution roadmap item `W2-29`). Migration 390 also adds
    `circulation.loans.switch_on_site` (Koha: `SwitchOnSiteCheckouts`, off),
    empty at first, with no key in the file; the switch from Koha saves it. Its
    effect is in [checkout](../circulation/checkout.md), item 23.
79. **The fee of a loan** (evolution roadmap item `W2-33`). In the group "Closed
    days", `circulation.closed_days.rental_skips_closed_days` (on) says whether
    the days the library is closed cost nothing in a fee by the day or by the
    hour. Koha asks it of each item type (`rentalcharge_daily_calendar`,
    `rentalcharge_hourly_calendar`), so it has no preference as its origin. In
    the group "Debt and fines", `circulation.debt.confirm_rental_fee` (Koha:
    `RentalFeesCheckoutConfirmation`, off) asks the desk to confirm a loan with
    a fee, and `circulation.debt.list_asks_debt_once` (Koha:
    `IssuingInProcess`, off) stops asking the patron's debt after the first
    loan of a list. The amounts are circulation rules, so with no such rule
    none of them changes anything but the third, which any debt can meet. They
    move money, so a change states its reason. Their effect is in [fees of
    loans](../circulation/rental-fees.md), items 5, 11 and 12.
80. **What is kept to the branches of an account, in the group "Staff and
    access"** (evolution roadmap item `R-02`, third part). Migration 391 adds
    two columns to `staff_settings`, empty at first:
    `staff.accounts.requests_of_own_branches` (Koha:
    `IndependentBranchesPatronModifications`, no) and
    `staff.accounts.transfers_need_every_branch` (Koha:
    `IndependentBranchesTransfers`, no). They need the system permission, have
    no key in the file, and are saved by the switch from Koha. Their effect is
    in [staff profiles](staff-profiles.md), item 42d.
81. **On-site loans of who cannot borrow, in the group "Loans and due dates"**
    (evolution roadmap item `W2-29`). Migration 394 adds
    `circulation.loans.on_site_when_blocked` (Koha: `OnSiteCheckoutsForce`,
    off), empty at first. It has no key in the file, and the switch from Koha
    saves it. Its effect is in [checkout](../circulation/checkout.md), item
    23b.
82. **The box of on-site loans kept, in the group "Loans and due dates"**
    (evolution roadmap item `W2-29`). Migration 394 also adds
    `circulation.loans.keep_on_site` (Koha: `OnSiteCheckoutAutoCheck`, off),
    empty at first, with no key in the file; the switch from Koha saves it. Its
    effect is in [checkout](../circulation/checkout.md), item 23c.
83. **Who enters the OPAC, in the group "OPAC"** (evolution roadmap item
    `W4-18`, group 1). Migration 395 adds two columns to
    `opac_account_settings`, empty at first:
    `opac.portal.public_catalog` (Koha: `OpacPublic`, yes) and
    `opac.portal.patron_accounts` (Koha: `opacuserlogin`, yes), both of the
    permission system. Turning either off shows in the preview how many
    patrons sign in and how many could not. Their effect is in
    [closed catalog](../opac/closed-catalog.md).
84. **The Items of each branch, in the group "Staff and access"** (evolution
    roadmap item `R-02`, third part). Migration 396 adds the column
    `branches_kept_apart` to `staff_settings`, empty at first:
    `staff.accounts.branches_kept_apart` (Koha: `IndependentBranches`, no).
    It needs the system permission, has no key in the file, and is saved by
    the switch from Koha. Its effect is in
    [staff profiles](staff-profiles.md), item 42e.
85. **The age the audience of a work starts at, in the group "Desk blocks and
    exceptions"** (evolution roadmap item `W2-29`). Migration 397 adds
    `circulation.desk_blocks.younger_than_audience` (Koha:
    `AgeRestrictionMarker`, empty, and `AgeRestrictionOverride`, off), empty at
    first: lend, ask to confirm, or refuse. It has no key in the file, and the
    switch from Koha makes one value of the two preferences: no marker lends, a
    marker refuses, and a marker with the override asks. Its effect is in
    [checkout](../circulation/checkout.md), items 23d to 23f, and it is a row of
    the [block matrix](../circulation/desk-exceptions.md).
86. **The largest difference closed alone, in the group "Cash register"**
    (evolution roadmap item `W7-02`). Migration 398 adds
    `circulation.cash.difference_closed_alone`, empty at first, which means no
    limit. It is an amount, moves no money by itself, and Koha has no such
    choice. It is on the page only while the module `cash` is on
    ([modules](modules.md), item 19). Its effect is in [cash
    register](../circulation/cash-register.md), item 33.
87. **An open register for every payment, in the group "Cash register"**
    (evolution roadmap item `W7-02`). Migration 398 also adds
    `circulation.cash.require_cash_session` (Koha: `RequireCashRegister`,
    off), empty at first and with the module too. The switch from Koha saves it.
    Its effect is in [cash register](../circulation/cash-register.md), item 34.
88. **What patrons do in their account, in the group "Patron account"** (evolution roadmap
    item `W4-18`, second part). Migration 399 adds two columns to
    `opac_account_settings`, empty at first: `opac.account.renewals` (Koha:
    `OpacRenewalAllowed`, yes) and `opac.account.hold_requests` (Koha:
    `OPACHoldRequests`, yes). Turning one off shows in the preview how many
    patrons have a password. Their effect is in
    [patron account](../opac/patron-account.md), items 20a and 23d.
89. **The question of a title the patron already borrowed, in the group "Desk
    blocks and exceptions"** (evolution roadmap item `W2-29`). Migration 400
    adds `circulation.desk_blocks.ask_previous_loan` (Koha: `CheckPrevCheckout`,
    `hardno`), empty at first: no, or yes of the patrons who keep a reading
    history. It has no key in the file. The switch from Koha brings `hardyes`
    and `softyes` as yes and `hardno` as no; `softno` stays in the report for
    the library to choose. Its effect is in
    [checkout](../circulation/checkout.md), items 23g to 23i, and it is a row of
    the [block matrix](../circulation/desk-exceptions.md).
90. **How far back that question looks, in the same group** (evolution roadmap
    item `W2-29`). Migration 400 also adds
    `circulation.desk_blocks.previous_loan_days` (Koha:
    `CheckPrevCheckoutDelay`, 0), empty at first, with no key in the file; the
    switch from Koha saves it. 0 looks at the whole history kept.
91. **How receipts are numbered, in the group "Debt and fines"** (evolution
    roadmap item `W7-02`). Migration 403 adds
    `circulation.debt.receipt_numbering` (Koha: `AutoCreditNumber`), with the
    four ways of [receipts](../circulation/receipts.md), item 7. Koha's empty
    preference is the first one, by the line of the account.
92. **Which credits take a number.** Migration 403 also adds
    `circulation.debt.numbered_credits`, a set of the thirteen credit types,
    with payments alone at first. Koha has no preference for it: the switch
    reads the mark of each type (receipts, items 8 and 12).
93. **The receipt printed by itself after a payment.** Migration 403 also adds
    `circulation.debt.open_receipt_after_payment` (Koha:
    `FinePaymentAutoPopup`, off). Its effect is in receipts, item 13.
94. **Whose rules decide a loan, in the group "Rules between branches"**
    (evolution roadmap item `R-03`, second part). Migration 405 adds two
    columns to `circulation_settings`, empty at first:
    `circulation.branches.loan_rules_of` (Koha: `CircControl`, the Item's
    branch) and `circulation.branches.item_branch` (Koha:
    `HomeOrHoldingBranch`, where the Item is). They have no key in the file,
    and are saved by the switch from Koha. Their effect is in
    [which branch supplies the rule](../circulation/branch-rules.md), items 2
    to 5.
95. **What patrons type to sign in, in the group "Patron account"** (evolution
    roadmap item `W4-18`, group 1). Migration 406
    adds the column `sign_in_with` to `opac_account_settings`, empty at first:
    `opac.account.sign_in_with` (Koha: `OPACLoginLabelTextContent`, the card
    number), with the permission `system`. The preview counts the patrons who
    could sign in with an e-mail of their own, those whose only e-mail others
    have too, and those with an ID number. Its effect is in
    [patron account](../opac/patron-account.md), item 5a.
96. **Whose rules decide a hold, in the same group** (evolution roadmap item
    `R-03`, third part). Migration 409 adds a column to
    `circulation_settings`, empty at first:
    `circulation.branches.hold_rules_of` (Koha: `ReservesControlBranch`, the
    patron's branch; the other value is the branch the Item belongs to). It
    has no key in the file, and is saved by the switch from Koha. Its effect is
    in [which branch supplies the rule](../circulation/branch-rules.md), item 6.
97. **The group "Self-service terminals"** (evolution roadmap item `W4-16`).
    Migration 411 adds five columns to `circulation_settings`, empty at first,
    read only over SIP2: `circulation.terminals.terminal_lends_held_items`
    (Koha: `AllowItemsOnHoldCheckoutSIP`, whose 0, 1 and 2 are `none`, `queue`
    and `all`), `terminal_lends_lent_items` (Koha:
    `AllowItemsOnLoanCheckoutSIP`, off), `terminal_asks_to_cancel` (Koha:
    `HoldCancellationRequestSIP`, whose 0 and 1 are `no` and `set_aside`;
    `every` is of Elzevir),
    `terminal_tells_messages` (Koha:
    `SIP2AddOpacMessagesToScreenMessage`, on) and `terminal_tells_location`
    (Koha: `UseLocationAsAQInSIP`, off). None has a key in the file, and the
    switch from Koha saves them. Their effect is in
    [SIP2](../circulation/sip2.md), items 44 to 48.
98. **The card on the telephone and what the loans would have cost** (evolution roadmap
    item `W4-18`, fourth part). Migration 412 adds three columns to
    `opac_account_settings`, empty at first: `opac.account.virtual_card` (Koha:
    `OPACVirtualCard`, no) and `opac.account.virtual_card_code` (Koha:
    `OPACVirtualCardBarcode`, Code 39), whose previews say how many card
    numbers the kind of code cannot carry
    ([virtual card](../opac/virtual-card.md)); and `opac.account.savings` (Koha:
    `OPACShowSavings`, nowhere), the pages that tell patrons what their loans
    would have cost ([patron account](../opac/patron-account.md), item 72a).
99. **Where an Item is returned and where it goes then, in the same group**
    (evolution roadmap item `R-03`, fourth part). Migration 414 adds three
    columns to `circulation_settings`, empty at first:
    `circulation.branches.return_at` (Koha: `AllowReturnToBranch`, any
    branch), `circulation.branches.return_rules_of` (Koha:
    `CircControlReturnsBranch`, the branch the Item belongs to) and
    `circulation.branches.send_back_at_once` (Koha: `AutomaticItemReturn`,
    yes). They have no key in the file, and are saved by the switch from Koha.
    Their effect is in
    [which branch supplies the rule](../circulation/branch-rules.md), items 7
    and 8.
100. **Where patrons pick their holds up, in the group "Holds"** (evolution roadmap
    item `W4-18`,
    fifth part). Migration 416 adds
    `circulation.holds.patrons_choose_pickup` (Koha:
    `OPACAllowUserToChooseBranch`, yes) to `circulation_settings`, empty at
    first. Turning it off shows in the preview how many holds patrons have
    placed, and how many of them are for a branch other than their own: these
    stay as they are. Its effect is in [holds](../circulation/holds.md), item
    5a.
101. **The group "Reading lists"** (evolution roadmap item `W6-01`, third part).
    Migration 419 adds two columns to `opac_account_settings`, empty at first:
    `opac.reading_lists.public_reading_lists` (anyone sees them, as in Koha; the
    other value is only who signs in) and
    `opac.reading_lists.reading_list_instructors` (they say who teaches, as in
    Koha). Koha has no preference for either: it always does both. Neither has
    a key in the file, nothing of them comes in the switch from Koha, and they
    have no preview, since no record or patron on file changes. Their effect is
    in [course reserves](../circulation/course-reserves.md), item 26c.
102. **Whose rules charge a lost Item and give the charge back, in the same
    group** (evolution roadmap item `R-03`, fourth part). Migration 420 adds
    two columns to `circulation_settings`, empty at first:
    `circulation.branches.loss_rules_of` (Koha: `LostChargesControl`, the
    Item's branch) and `circulation.branches.refund_rules_of` (Koha:
    `RefundLostOnReturnControl`, the branch where it is found). They have no
    key in the file, and are saved by the switch from Koha. Their effect is in
    [which branch supplies the rule](../circulation/branch-rules.md), item 9.
103. **The computers of the library, in the group "OPAC"** (evolution roadmap
    item `W4-18`, group 1). Migration 422 adds one column to
    `opac_account_settings`, empty at first: `opac.portal.library_networks`
    (Koha: `RestrictedPageLocalIPs`, none), of the permission system. It is
    the first choice of type `text`: a text with a `format`, which says how it
    is read and is written back in one way. The only format is `networks`, the
    addresses of a branch's network. The page shows one field with how to fill
    it, refuses a text that cannot be read, and keeps what was typed. Its
    effect is in [restricted pages](../opac/restricted-pages.md), items 7 to
    9.
104. **The branch a renewal of the patron is counted for,
    in the group "Rules between branches"**
    (evolution roadmap item `R-03`, fourth part). Migration 423 adds two
    columns to `circulation_settings`, empty at first:
    `circulation.branches.opac_renewals_for` (Koha: `OpacRenewalBranch`, the
    branch that lent the Item) and `circulation.branches.api_renewals_for`
    (Koha: `RESTAPIRenewalBranch`, the one of the account that asks). It also
    adds to each renewal kept the branch it is counted for, which for those
    from before is the one written with them. They have no key in the file,
    and are saved by the switch from Koha. Their effect is in
    [which branch supplies the rule](../circulation/branch-rules.md), item 10.
105. **New passwords by e-mail and shared lists, in the group "Patron
    account"** (evolution roadmap item `W4-18`, group 1). Migration 425 adds
    two columns to `opac_account_settings`, empty at first:
    `opac.account.password_reset` (Koha: `OpacResetPassword`, no) and
    `opac.account.list_sharing` (Koha: `OpacAllowSharingPrivateLists`, no).
    Their keys in `[opac]` go on giving the value while nothing is saved, as
    in item 36. Each needs something that stays in the file: the address of
    the OPAC, and for the passwords the mail server too. While a choice is on
    and something is missing, the OPAC does not offer it, and the page says
    what is missing and who sets it. The address and the mail server are read
    when the server starts; the choices hold from the next request.
106. **When a period of a course is said to be ending, in the group "Courses"**
    (evolution roadmap item `W6-01`, fourth part). Migration 426 adds
    `circulation.courses.course_end_notice_days` to `circulation_settings`,
    empty at first: from 0 to 365 days (14), and 0 says nothing. Koha has no
    preference for it, since a course has no last day there. It has no key in
    the file, nothing of it comes in the switch from Koha, and it has no
    preview: it changes what a list says, and no loan or Item. Its effect is in
    [course reserves](../circulation/course-reserves.md), item 26a.
107. **Holds between branches kept apart, in the same group** (evolution
    roadmap item `R-03`, fourth part). Migration 427 adds a column to
    `circulation_settings`, empty at first:
    `circulation.branches.hold_other_branches` (Koha:
    `canreservefromotherbranches`, yes). As in Koha, it decides only while
    `staff.accounts.branches_kept_apart`, of the group "Staff and access", is
    on. It has no key in the file, and is saved by the
    switch from Koha. Its effect is in
    [which branch supplies the rule](../circulation/branch-rules.md), item 11,
    where that other choice also keeps lending to each branch.
108. **Accounts people create themselves, in the group "Patron account"**
    (evolution roadmap item `W4-18`, group 1). Migration 428 adds three
    columns to `opac_account_settings`, empty at first:
    `opac.account.self_registration` (Koha: `PatronSelfRegistration`, no),
    `opac.account.self_registration_verify` (Koha:
    `PatronSelfRegistrationVerifyByEmail`, no) and
    `opac.account.self_registration_waiting_days` (Koha:
    `PatronSelfRegistrationExpireTemporaryAccountsDelay`, `0`, never). Their
    keys in `[opac]` go on giving the value while nothing is saved. The first
    needs the category new patrons wait in, the second the address of the
    OPAC and the mail server, and the page says what is missing, as in item
    89. The days hold from the next daily run, which reads the choice.
    Migration 431 adds the mark of that category to `patron_categories` and
    the mark of the branches offered to `branches`: they are marks of those
    registers, not choices, because each names a row of the register. The
    switch from Koha saves the three choices and the marks ([patron
    account](../opac/patron-account.md), items 35, 41 and 45).
109. **Exceptions for a branch or a patron category** (evolution roadmap item
    `R-03`, fifth part; ADR 0021, item 5). A choice whose registry entry
    allows it has, beside the value of the library, a value for a branch or
    for a patron category:

    | Choice | Branch | Patron category |
    |---|---|---|
    | `circulation.debt.checkout_debt_limit` | yes | yes |
    | `circulation.closed_days.fines_calendar` | yes | no |
    | `circulation.closed_days.charge_fines_on_closed_days` | yes | no |
    | `circulation.closed_days.suspensions_calendar` | yes | no |

    The first is the limit that Koha keeps in the patron category too (item
    113). The other three follow the calendar, which already is of each
    branch. The value in force is the one of the branch, then the one of the
    category, then the library's, the file's and Koha's default. Two
    exceptions never add up.

    Example: the library stops at 20.00, the category "Professor" at 50.00
    and the branch "Infantil" at 0.00. A teacher who owes 30.00 borrows at
    the main branch and does not borrow at "Infantil".

    Migration 430 adds the table `circulation_exceptions`: the choice, one
    branch or one category, the value as the column of the choice would keep
    it, and the version that saved it. A branch or a category with an
    exception is in use, so it is not deleted before the exception is
    removed. No exception comes with a new library, and `elzevir.toml` has
    none.
110. **Saving and removing.** The section "Exceptions to" of the choice lists
    them, each with a button that removes it, and has one form: for whom, the
    value and the reason. The permission and the need of a reason are those of
    the choice (items 3 and 19). The version read is the one of the choices of
    circulation: saving an exception raises it, and a screen opened before is
    refused and shows what is saved now. Refused as well, with nothing
    changed: a level the choice does not allow, a branch or a category that is
    no longer there, and the removal of an exception that is gone. The History
    of the choices keeps each one with the level, the value and the reason.
111. **Which operation reads which exception.** The branch is the one that
    supplies the circulation rules of the operation
    ([which branch supplies the rule](../circulation/branch-rules.md), items
    2 to 5), and the category is the patron's:

    | Operation | Branch |
    |---|---|
    | Checkout, at the desk and at a terminal | The one of the loan being made. |
    | The patron's situation at the desk and the patron answers of SIP2 | The one an Item of the desk's branch would give, since no Item was read. |
    | Renewal of the enrolment by the patron | The same, at the branch of the patron. |
    | Fine, at the return and in the daily run | The one that supplies the fine. |
    | Suspension at a late return | The one that supplies the suspension. |

    A checkout that first returns the Item somebody else has keeps the two
    apart: the return follows the branch of the loan it ends. The refusal
    says "with the exception of branch Infantil", or of the patron category,
    in place of who saved the choice.
112. **Preview.** For the debt limit, how many patrons owe more than the limit
    in force for that level now, and than the one typed: the patrons of the
    category or, for a branch, all, because any patron may borrow there. The
    preview of the library's own limit leaves out the patrons of a category
    with a limit of its own, whom it does not reach.
113. **Koha's limit by category.** Koha has `categories.noissuescharge`, which
    wins over the preference, also where the preference is empty or zero. An empty or a zero
    limit of the category leaves the preference to decide, so in Koha a
    category cannot be the one that lends with no debt at all; here a limit of
    0.00 for a category stops at any debt, since only a value on purpose is
    kept. The 84 cases of `tools/koha-parity/category_debt_limit.pl` are in
    `crates/elzevir-domain/tests/data/koha-category-debt-limit-oracle.tsv`.
    The switch brings each limit above zero as an exception of the category,
    before the first operation, and the report counts them. A category that a
    former run already brought keeps what the library changed since.
114. **What of a patron the staff see, in the group "Privacy"** (evolution
    roadmap item `W4-18`, group 2). Migration 434 adds two columns to
    `staff_settings`: `staff.privacy.hide_patron_contacts` (Koha:
    `HidePersonalPatronDetailOnCirculation`, no), empty at first, and
    `staff.privacy.staff_see_history` (Koha: `intranetreadinghistory`, yes).
    The second starts at no, saved as the library's own value, as the length
    of a session did in item 48: staff do not open reading histories today,
    and Koha's default would open them without anyone deciding it. They need
    the permission of the privacy policy, have no key in the file, and are
    saved by the switch from Koha, which brings the value the library had
    there. Their effect is in [patrons](../circulation/patrons.md), item 8a,
    and in [LGPD](../circulation/lgpd.md), item 55.
115. **Who pulls for a hold.** `circulation.holds.pull_by` has two values: every
    branch with a copy, the starting one, or one branch for each hold
    ([holds to pull](../circulation/holds-to-pull.md), items 11 to 20). It has
    no Koha preference, because Koha keeps a page for each and no choice. The
    lists follow it from the next reading; the branches are chosen in the
    seconds after, and until then every branch shows the hold. Going back
    needs nothing else.
116. **Who returned an Item last, in the group "Privacy"** (evolution roadmap
    item `W4-18`, group 2). Migration 437 creates `item_last_borrowers` and
    adds two columns to `circulation_settings`, empty at first:
    `circulation.privacy.last_borrowers` (Koha: `StoreLastBorrower`, 0, none)
    and `circulation.privacy.last_borrowers_days` (Koha:
    `AnonymizeLastBorrower`, no, with `AnonymizeLastBorrowerDays`, 0): one
    number in place of two, where zero is never. They need the permission of
    the privacy policy and have no key in the file. The switch from Koha
    saves both. The preview of each counts the names the next daily run
    erases. Their effect is in [LGPD](../circulation/lgpd.md), items 56 to
    60.
117. **How that branch is chosen.** `circulation.holds.pull_shuffled` (Koha:
    `RandomizeHoldsQueueWeight`) and `circulation.holds.pull_skips_closed`
    (Koha: `HoldsQueueSkipClosed`), both no at first, as in Koha, and both
    brought by the switch. They decide only where one branch pulls (item 115),
    and are explained in [holds to pull](../circulation/holds-to-pull.md),
    items 22 and 23. The order itself is on a page of its own (item 21 there).
118. **What counts as a patron being active, in the group "Privacy"** (evolution roadmap
    item `W4-18`, third part). Migration 439 adds the column `patron_activity` to
    `circulation_settings` and `last_active_on` to `patrons`, both empty at
    first: `circulation.privacy.patron_activity` (Koha:
    `TrackLastPatronActivityTriggers`, empty) is a set of activities, and
    with none the day is not kept. It needs the permission of the privacy
    policy and has no key in the file. The switch from Koha saves it without
    `article`. Its effect is in [LGPD](../circulation/lgpd.md), items 61 to
    65.
119. **The order a search starts in, in the new group "Catalog and search"**
    (evolution roadmap item `W4-18`, group 3). Migration 441 adds
    `staff_search_order` to `staff_settings` and `opac_search_order` to
    `opac_account_settings`, empty at first:
    `staff.catalog.staff_search_order` (Koha: `defaultSortField` with
    `defaultSortOrder`, relevance) and `opac.catalog.opac_search_order`
    (Koha: `OPACdefaultSortField` with `OPACdefaultSortOrder`, relevance).
    They need the permission of the catalog policy and have no key in the
    file. Their effect is in [advanced
    search](../catalog/advanced-search.md), item 10a.
120. **The order of a host's parts, in the group "Catalog and search"** (evolution roadmap
    item `W4-18`, second part). Migration 443 adds `part_order` to `staff_settings`,
    empty at first: `staff.catalog.part_order` (Koha: `ComponentSortField`
    with `ComponentSortOrder`, title ascending). It needs the permission of
    the catalog policy and has no key in the file. Its effect is in [parts and
    host](../catalog/parts-and-host.md), item 20a.
121. **When a transfer is late.** `circulation.transfers.late_after_days`
    (Koha: `TransfersMaxDaysWarning`, 3): the days an Item may travel between
    two branches before the desk sees it as late
    ([transfers](../circulation/transfers.md), item 7). The switch brings it.
122. **The code the library signs its records with, in the group "Catalog and
    search"** (evolution roadmap
    item `W4-18`, third part). Migration 446 adds `organization_code`
    to `staff_settings` and saves it empty, no code, which is what every
    library had: `staff.catalog.organization_code` (Koha: `MARCOrgCode`,
    `OSt`). Its text is of the format `organization_code`: up to 40
    characters, without parentheses or control characters. It needs the
    permission of the catalog policy and has no key in the file. Its effect
    is in [authority export](../catalog/authority-export.md), item 4a.
123. **Suggestions of others and without an account, in the group "Purchase
    suggestions"** (evolution roadmap item `W4-18`, group 4). Migration 448
    adds two columns to `opac_account_settings`, empty at first:
    `opac.suggestions.others_suggestions` (Koha: `OPACViewOthersSuggestions`,
    no), whose preview counts the titles the OPAC would show, and
    `opac.suggestions.visitor_suggestions` (Koha: `AnonSuggestions`, no),
    brought as on only where `AnonymousPatron` names a patron. They have no
    key in the file; while `[suggestions]` is off there the page says that
    they have no effect. Their effect is in [purchase
    suggestions](../acquisitions/suggestions.md), items 5a and 6a.
124. **Who hears of a new suggestion, in the same group** (evolution roadmap
    item `W4-18`, second
    part). Migration 451 adds two columns to `opac_account_settings`, empty
    at first: `opac.suggestions.new_suggestion_mail` (Koha:
    `EmailPurchaseSuggestions`, nobody), whose preview counts the branches
    without an address, and `opac.suggestions.suggestion_mail_address` (Koha:
    `EmailAddressForSuggestions`, empty), a text of the format `email`: one
    address or nothing. They have no key in the file. While the server has no
    mail server the page says so. Their effect is in [purchase
    suggestions](../acquisitions/suggestions.md), item 24b.
125. **The rules of the patrons' suggestions, in the same group** (evolution roadmap
    item `W4-18`,
    third part). Migration 452 adds 15 columns to `opac_account_settings`,
    empty at first, and one to `patron_categories`.
    `opac.suggestions.purchase_suggestions` (Koha: `suggestion`, yes) has a
    preview that counts the suggestions waiting. Eleven choices,
    `opac.suggestions.suggestion_author` to
    `opac.suggestions.suggestion_branch`, say what the form does with each
    field (`optional`, `required`, `hidden`); together they hold Koha's two
    lists, `OPACSuggestionMandatoryFields` and `OPACSuggestionUnwantedFields`.
    `opac.suggestions.max_open_suggestions` (Koha: `MaxOpenSuggestions`), whose
    preview counts the patrons already there,
    `opac.suggestions.max_total_suggestions` (Koha: `MaxTotalSuggestions`) and
    `opac.suggestions.suggestion_period_days` (Koha:
    `NumberOfSuggestionDays`) are whole numbers, zero for no limit; Koha's
    zero, which lets nobody suggest, is not brought. All have their key in
    `[suggestions]`, which holds until the library saves its own. Their effect
    is in [purchase suggestions](../acquisitions/suggestions.md), items 4 to 5.
126. **The branch an overdue notice is of, in the group "Rules between
    branches"** (evolution roadmap item `R-05`, second part). Migration 454
    adds `circulation.branches.overdue_notice_of` (Koha: `OverdueNoticeFrom`,
    `cron`), empty at first. The rules of that branch may restrict the patron,
    so a change needs its reason. It has no key in the file, and the switch
    from Koha saves it. Its effect is in
    [notices](../circulation/notices.md), item 6.
127. **Where the texts of the notices open, in the group "Staff and access"**.
    The same migration adds `staff.accounts.notice_texts_at_session_branch`
    to `staff_settings` (Koha: `DefaultToLoggedInLibraryNoticesSlips`, no),
    beside the two of item 72. Its effect is in
    [staff profiles](staff-profiles.md), item 61.
128. **Requests to other libraries, in the group "Books from other libraries"**
    (evolution roadmap item `W6-03`), shown while the module `interlibrary_loan`
    is on. Migration 455 adds two columns to `opac_account_settings`, empty at
    first: `opac.interlibrary.approved_at_once` (Koha: `ILLModuleUnmediated`,
    no) and `opac.interlibrary.over_limit_waits` (yes, as Koha always does; no
    Koha origin). They have no key in the file. Their effect is in [interlibrary
    loan](../circulation/interlibrary-loan.md), item 52.
129. **The group "Acquisitions", first of the domain `technical`** (evolution
    roadmap item `W4-18`, group 4, fourth part). Migration 456 creates
    `technical_settings`, one row for the institution's technical services, empty
    at first. `technical.acquisitions.create_items` (Koha: `AcqCreateItem`) has a
    preview that counts the open baskets it reaches.
    `technical.acquisitions.fund_values_include_tax` (Koha:
    `CalculateFundValuesIncludingTax`) and
    `technical.acquisitions.price_rounding` (Koha: `OrderPriceRounding`) change
    what the funds show and nothing stored; they count as money, so a change
    needs the permission of the money policy and a reason, and their preview
    counts the funds in use. `technical.acquisitions.orders_from` (Koha:
    `AcquisitionsDefaultEmailAddress`) and
    `technical.acquisitions.orders_reply_to` (Koha: `AcquisitionsDefaultReplyTo`)
    are texts of the format `email`, which from here on also takes a name before
    the address, as in `Purchases <purchases@library.example>`, without what a
    message would need quotes for. All have their key in `[acquisitions]`,
    which holds until the library saves its own; an empty address saved is the
    library's own, whatever the file says. The numbers of
    `received_item_status` and `undone_receipt_item_status` and the fields of
    `[acquisitions.marc_order]` stay in the file. Their effect is in
    [orders](../acquisitions/orders.md), items 3 and 8, and
    [budgets](../acquisitions/budgets.md), item 19.
130. **The group "Serials", of the domain `technical`** (evolution roadmap item
    `W4-18`, group 5). Migration 458 adds nine columns to `technical_settings`.
    Yes or no: `technical.serials.carry_notes` (Koha: `PreserveSerialNotes`),
    `previous_issue_loanable` (`makePreviousSerialAvailable`),
    `renewal_adds_suggestion` (`RenewSerialAddsSuggestion`), `routing_lists`
    (`RoutingSerials`), whose preview counts the lists that would no longer be
    shown, and `routing_adds_holds` (`RoutingListAddReserves`). Whole numbers
    from 1 to 100, anything else refused with the reason: `staff_issue_count`
    (`StaffSerialIssueDisplayCount`) and `opac_issue_count`
    (`OPACSerialIssueDisplayCount`), which a subscription's own count wins over.
    Texts of the format `email`: `claims_from` (`SerialsDefaultEmailAddress`) and
    `claims_reply_to` (`SerialsDefaultReplyTo`). Their keys are in `[serials]`,
    and `serial_issue_count` in `[opac]`, which hold until the library saves its
    own. The daily run that marks late issues reads `carry_notes` when it runs.
    Their effect is in [receiving](../serials/receiving.md), items 20 and 23,
    [renewal and expiry](../serials/renewal-and-expiry.md), item 10,
    [routing lists](../serials/routing-lists.md), items 7 and 14,
    [history and alerts](../serials/history-and-alerts.md), item 5, and
    [late issues](../serials/late-issues.md), item 18.
131. **The messages to the library about requests, in the group "Books from other
    libraries"** (evolution roadmap item `W6-03`, sixth part), shown while the
    module `interlibrary_loan` is on. Migration 459 adds
    `opac.interlibrary.request_mails` (Koha: `ILLSendStaffNotices`, none) and
    `opac.interlibrary.request_mail_address` (Koha: `ILLDefaultStaffEmail`,
    empty, which is the e-mail of the branch of the request) to
    `opac_account_settings`, empty at first. They have no key in the file. The
    preview of the first says how many branches have no e-mail, while no address
    is chosen. Their effect is in [interlibrary
    loan](../circulation/interlibrary-loan.md), item 64.
132. **The group "Printing and identification", of the domain `technical`** (evolution
    roadmap item `W4-18`, group 6). Migration 461 adds two columns to
    `technical_settings`. `technical.printing.order_columns` (Koha:
    `OrderPdfFormat`) is `with_taxes`, what each of Koha's five layouts prints, or
    `plain`; the language and the number of pages of Koha's layouts are not
    choices, because the order prints in the library's language and on as many
    pages as it needs. `technical.printing.order_text` (Koha:
    `1PageOrderPDFText`) is a text of the format `paragraph`: up to 2,000
    characters in one or more lines, typed in a larger field. Koha prints it only
    in its one-page layout, and installs one in English, so the switch brings it
    only from a library that used that layout. Neither has a key in the file. The
    templates of `[printing]` and the librarian of the catalog card stay in the
    file, since they name files of the server. Their effect is in
    [orders](../acquisitions/orders.md), item 9.
134. **Where a copy is, in the group "Portal"** (evolution roadmap item
    `R-05`, third part). Migration 457 adds `opac.portal.copies_show` (Koha:
    `OpacLocationBranchToDisplay`) and `opac.portal.branch_facets` (Koha:
    `DisplayLibraryFacets`) to `opac_account_settings`, empty at first, which
    is `holding`. They have no key in the file, and the switch from Koha
    saves them. Their effect is in
    [the branches in the OPAC](../opac/branches.md), items 1 and 2.
135. **Where a search looks, in the same group.** Migration 460 adds
    `opac.portal.place_looks_at` (Koha: `SearchLimitLibrary`, `homebranch`)
    and `opac.portal.own_branch_first` (Koha: `SearchMyLibraryFirst`, no) to
    the same table, empty at first, as in item 134. Their effect is in items
    7 and 9 of that document.
136. **The branches and their news, in the same group.** Migration 462 adds
    `opac.portal.branch_pages` (Koha: `OPACShowLibraries`, yes) and
    `opac.portal.news_of_any_branch` (Koha: `OpacNewsLibrarySelect`, no) to
    the same table, empty at first, as in item 134. Their effect is in items
    10 and 13 of that document.
133. **The terms of a request to another library, in the group "Books from other
    libraries"** (evolution roadmap item `W6-03`, eighth part), shown while the
    module `interlibrary_loan` is on. Migration 466 adds four texts to
    `opac_account_settings`, empty at first, which ask nothing:
    `opac.interlibrary.loan_terms` and `opac.interlibrary.copy_terms`, of the
    format `paragraph`, and `opac.interlibrary.loan_terms_answers` and
    `opac.interlibrary.copy_terms_answers`, of the format `lines`: up to 20
    answers of 200 characters, one in each line, none of them twice. None names
    a Koha origin yet, for Koha writes the terms of every kind in one YAML
    preference (`ILLModuleDisclaimerByType`), which the ninth part brings. They
    have no key in the file. Their effect is in [interlibrary
    loan](../circulation/interlibrary-loan.md), items 75 to 77.
137. **The last two choices of a network** (evolution roadmap item `R-05`, sixth
    part). Migration 468 adds `opac.portal.results_show` (Koha:
    `OPACResultsLibrary`, `homebranch`), in the group "Portal", to
    `opac_account_settings`, and `circulation.holds.send_when_cancelled`
    (Koha: `TransferWhenCancelAllWaitingHolds`, no), in the group "Holds", to
    `circulation_settings`, empty at first. They have no key in the file, and
    the switch from Koha saves them. Their effect is in
    [the branches in the OPAC](../opac/branches.md), item 1a, and in
    [holds](../circulation/holds.md), item 35.
138. **What a desk exception renews past, in the group "Desk blocks and
    exceptions"** (evolution roadmap item `W2-17`). Migration 469 adds
    `circulation.desk_blocks.allow_renewal_limit_override` (Koha:
    `AllowRenewalLimitOverride`, off),
    `circulation.desk_blocks.allow_renewal_debt_override` (Koha:
    `AllowFineOverrideRenewing`, off) and
    `circulation.desk_blocks.allow_renewal_on_hold_override` (Koha:
    `AllowRenewalOnHoldOverride`, off), empty at first. They have no key in
    the file, a change needs its reason, and the switch from Koha saves them.
    It also adds `circulation.desk_blocks.renewal_exception_passes_rest` (off;
    Koha has no preference for it), which a library turns on to renew in
    silence past the other reasons. Their effect and proof are in
    [desk exceptions](../circulation/desk-exceptions.md), items 44 to 47.
139. **The library's own names for where a request is, in the group "Books from
    other libraries"** (evolution roadmap item `W6-03`, eleventh part), shown
    while the module `interlibrary_loan` is on. Migration 470 adds
    `opac.interlibrary.status_names`, of the format `lines`, empty at first:
    one name in each line, and after a vertical bar what the patron reads. It
    names no Koha origin, for in Koha these are the authorised values of
    `ILL_STATUS_ALIAS`, which the switch brings. It has no key in the file.
    Its effect is in [interlibrary loan](../circulation/interlibrary-loan.md),
    items 96 to 98.
140. **The copy of a patron's notices to their guarantors, in the group
    "Enrolment"** (evolution roadmap item `W2-25`). Migration 471 adds
    `circulation.enrolment.copy_to_guarantors` (Koha: `RedirectGuaranteeEmail`,
    off), empty at first, changed with the permission `privacy_policy`. It has
    no key in the file, and the switch from Koha saves it. The same migration
    adds to each notice how many guarantors it went to. Its effect is in
    [guarantors](../circulation/guarantors.md), items 21 to 26.
141. **What a return tells of the patron** (evolution roadmap item `W2-15`).
    Migration 473 adds `circulation.holds.tell_waiting_holds_at_checkin`, in the
    group "Holds" (Koha: `WaitingNotifyAtCheckin`, off), and
    `circulation.loans.tell_debt_at_checkin`, in the group "Loans and due
    dates" (Koha: `FineNotifyAtCheckin`, off), empty at first. They have no key
    in the file, and the switch from Koha saves them. Their effect is in
    [check-in](../circulation/check-in.md), item 33.
142. **The registrations on the OPAC, in the group of the patron's account**
    (evolution roadmap item `W2-24`). Migration 474 adds three columns to
    `opac_account_settings`, empty at first:
    `opac.account.self_registration_unique_email` (Koha:
    `PatronSelfRegistrationEmailMustBeUnique`, no),
    `opac.account.registration_mail` (Koha: `EmailPatronRegistrations`,
    nobody), whose preview counts the branches without an address, and
    `opac.account.registration_mail_address` (Koha:
    `EmailAddressForPatronRegistrations`, empty), a text of the format
    `email`. They have no key in the file, and the switch from Koha saves
    them. While the server has no mail server the page says so. Their effect
    is in [patron account](../opac/patron-account.md), items 37a and 40e.
143. **The parts of an Item, in the group "Loans and due dates"** (evolution
    roadmap item `W2-15`). Migration 475 adds
    `circulation.loans.confirm_parts` (Koha: `CircConfirmItemParts`, off) to
    `circulation_settings`, empty at first. It has no key in the file, and the
    switch from Koha saves it. Its effect is in
    [check-in](../circulation/check-in.md), item 34,
    [checkout](../circulation/checkout.md), item 23j, and
    [SIP2](../circulation/sip2.md), item 53.
144. **What the public does not see, in the group "Portal"** (evolution
    roadmap item `W3-16`). Migration 476 adds two choices to
    `opac_account_settings`, empty at first: `opac.portal.hidden_notes`
    (Koha: `NotesToHide`, none), a set of kinds of note, and
    `opac.portal.hidden_records_networks` (Koha:
    `OpacSuppressionByIPRange`, none), a text of the format `networks`. They
    have no key in the file, and the switch from Koha saves them. Their
    effect is in [OPAC visibility](../catalog/opac-visibility.md), items 30
    to 32.
145. **What the library asks of who catalogs, in the group "Cataloging"**
    (evolution roadmap item `W3-15`). Migration 477 adds two choices to
    `technical_settings`, empty at first, changed with the permission
    `catalog_policy`: `technical.cataloging.unique_inventory_number` (Koha:
    `UniqueItemFields`, off) and `technical.cataloging.existing_headings_only`
    (Koha: `RequireChoosingExistingAuthority`, off). They have no key in the
    file. The switch from Koha saves them: the first is on when Koha's list
    names `stocknumber`, and the other columns of the list have no equivalent.
    Koha installs that list with `barcode`, which is unique here in every
    library, so `koha_defaults` records it. A new library starts with the first
    on, saved by the installation. Their effect is in
    [quality rules](../catalog/quality-rules.md), items 34 to 40.
146. **What the copy of a subscription leaves empty, in the group "Serials"**
    (evolution roadmap item `W3-21`). Migration 478 adds
    `technical.serials.copy_leaves_empty` to `technical_settings` (Koha:
    `SubscriptionDuplicateDroppedInput`, none), a set of fields of the
    subscription form, empty at first, changed with the permission
    `catalog_policy`. It has no key in the file, and the switch from Koha
    saves it. Its effect is in [subscriptions](../serials/subscriptions.md),
    item 23.11.

147. **Content warnings in the files and the help for a field, in the group
    "Cataloging"** (evolution roadmap item `W3-09`). Migration 479 adds two
    texts to `technical_settings`, both empty at first and changed with the
    permission `catalog_policy`:
    `technical.cataloging.content_warning_field` (Koha: `ContentWarningField`,
    empty), in the format `marc_field`: three digits of a field with
    subfields; and `technical.cataloging.field_help_address` (Koha:
    `MarcFieldDocURL`, empty), in the format `term_page`: an `http` or `https`
    address with `{TERM}` and `{LANG}` and no other name in braces. Neither
    has a key in the file. The switch from Koha saves the first before it
    reads the catalog, so the warnings of the Koha enter as warnings, and the
    second when it names no MARC tag. Their effect is in
    [editing](../catalog/editing.md), items 69 and 70, and in the
    [MARC21 mapping](../catalog/marc21-mapping.md), section 1.6.

148. **The tree of terms and the search by it, in the group "Cataloging"**
    (evolution roadmap item `W3-13`). Migration 480 adds two flags to
    `technical_settings`, both off at first and changed with the permission
    `catalog_policy`: `technical.cataloging.authority_hierarchy` (Koha:
    `AuthDisplayHierarchy`, off) and
    `technical.cataloging.related_terms_in_search` (Koha:
    `IncludeSeeAlsoFromInSearches`, off). Neither has a key in the file, and
    the switch from Koha saves both. A change of the second queues again the
    records it reaches. Their effect is in
    [authorities](../catalog/authorities.md), items 78 to 80.

149. **What an authority record says, in the groups "Cataloging" and "Portal"**
    (evolution roadmap item `W3-13`). Migration 481 adds the three, changed with
    the permission `catalog_policy`. `technical.cataloging.consider_heading_use`
    (Koha: `ConsiderHeadingUse`, off) leaves out of the forms' suggestions and of
    the linking of headings the authorities whose record says another use.
    `technical.cataloging.show_heading_use` (Koha: `ShowHeadingUse`, off) says
    what each heading is for. `opac.portal.author_information` (Koha:
    `OPACAuthorIdentifiersAndInformation`, nothing) is what the record in the OPAC
    tells of its authors. The rules are in
    [authorities](../catalog/authorities.md), items 81 to 89.
150. **Going back to where the work was, in the group "Staff interface"**
    (evolution roadmap item `W2-10`). Migration 482 adds the two to
    `staff_settings`, empty at first. `staff.interface.browse_results` (Koha:
    `BrowseResultSelection`, off) gives an open record of the catalog the
    previous and the next result ([listing](../catalog/listing.md), items 51 to
    55). `staff.interface.last_patrons` is how many of the last patrons opened a
    session goes back to, one number for Koha's `showLastPatron` (off) and
    `showLastPatronCount` ([patron data](../circulation/lgpd.md), items 66 to
    69).

151. **What an import does to each field of a stored record, in the group "Cataloging"**
    (evolution roadmap item `W3-06`). Migration 483 adds four lists of groups of
    fields to `technical_settings`, empty at first and changed with the permission
    `catalog_policy`: `technical.cataloging.import_protected`,
    `technical.cataloging.import_fills`, `technical.cataloging.import_joins` and
    `technical.cataloging.import_keeps_missing`. Koha has one preference,
    `MARCOverlayRules` (off), and a table of rules by tag, so none of the four has
    a preference of its own: the switch from Koha reads the table. The names of the
    set choices no longer fit 128 places, so a set keeps 256. The rules are in
    [record matching](../catalog/record-matching.md), items 18 to 25.
152. **The debts that do not count to the limit, in the group "Debt and fines"**
    (audit of rules, KOH-11). Migration 488 adds
    `circulation.debt.debts_not_counted` to `circulation_settings`, a set of the
    fourteen kinds of debt a patron can owe, empty at first: every debt counts.
    Koha has no preference for it: the switch reads the mark of each type
    (`restricts_checkouts`). The preview says how many patrons are over the limit
    of loans now and how many would be. Its effect is in
    [account](../circulation/account.md), item 8a.
153. **When the dates of an agreement warn, in the group "Online collection"**
    (evolution roadmap item `W7-04`, first part), of the domain `technical`,
    while the module `electronic_resources` is on. Migration 491 adds
    `technical.online.online_notice_days` to `technical_settings`, empty at
    first: from 0 to 365 days (60). Koha has no preference for it: it keeps the
    last day to give notice and warns of nothing. It has no key in the file. Its
    effect is in [electronic
    resources](../acquisitions/electronic-resources.md), item 13.
154. **A recall goes first, in the group "Recalls"** (evolution roadmap item
    `H-01a`, ADR 0042), shown while the module `recalls` is on. Migration 495
    adds `circulation.recalls.recall_goes_first` to `circulation_settings`, off
    at first. It has no Koha preference: Koha always looks at a recall before
    the holds. Its effect is in [recall](../circulation/recall.md), item 9.
155. **Loans by the hour and the opening hours, in the group "Loans and due
    dates"** (evolution roadmap item `U-03`). Migration 501 adds
    `circulation.due_date.opening_hours` (Koha:
    `ConsiderLibraryHoursInCirculation`, `close`), empty at first. Its fourth
    value, `next_opening`, is of Elzevir. It has no key in the file, and the
    switch from Koha saves it. Its effect is in
    [due dates](../circulation/due-date.md), items 5 to 7a.
156. **Which sites of the library have recordings that play, in the group
    "Cataloging"** (evolution roadmap item `W7-16`), of the domain `technical`.
    The choice `technical.cataloging.player_sites` is a column of
    `technical_settings`, empty at first: up to five names of servers, a text of
    the format `sites`. Koha plays any address that ends in an extension of
    `HTML5MediaExtensions` where `HTML5MediaEnabled` says, so no preference
    names the sites, and the switch leaves the choice to the library. It has no
    key in the file. Its effect is in [deposits](../repository/deposit.md),
    "Audio and video on the record", item 6.
157. **Holds by volume, in the group "Holds"** (evolution roadmap item `W7-14`).
    Migration 513 adds `circulation.holds.hold_by_volume` (Koha:
    `EnableItemGroupHolds`, `0`), empty at first. It has no key in the file.
    Its effect is in [holding one volume](../circulation/volume-holds.md),
    item 2.
158. **Only the institution's login** (card `U-01`), two choices, both off at
    first and both needing the system permission. Migration 515 adds
    `staff.accounts.staff_by_institution_only` (Koha: `staffShibOnly`) to
    `staff_settings`, in the group of the staff's access, and
    `opac.account.patrons_by_institution_only` (Koha: `OPACShibOnly`) to
    `opac_account_settings`, in the group of the patron's account. The first is
    refused while no account counts as an emergency access. The preview of each
    says how many passwords stop opening. Neither has a key in the file. Their
    effect is in [institution's login](institutional-login.md), items 33 to 35.
159. **Holds for an Item in a kit, in the group "Holds"** (evolution roadmap item
    `W7-13`). Migration 517 adds `circulation.holds.hold_item_in_kit`, off,
    empty at first. It has no Koha preference: Koha always accepts such a hold
    (DEV-0108). It has no key in the file. Its effect is in
    [kits](../circulation/kits.md), item 17a.
160. **The second factor of the staff** (card `U-02`), two choices of the group
    "Staff and access" that need the system permission. Migration 520 adds
    `staff.accounts.second_factor` (Koha: `TwoFactorAuthentication`, with its
    three values, `disabled` at first) and
    `staff.accounts.second_factor_after_institution` (Koha always asks: yes) to
    `staff_settings`. The preview says how many accounts would be asked for a
    code and how many would have to turn it on first. Neither has a key in the
    file. Their effect is in [second factor](second-factor.md), items 1 to 3
    and 13.
161. **How long the calls of other systems stay on record** (card `U-04`), of the
    domain `technical`, while the module `staff_api` is on. Migration 522 adds
    `technical.staff_api.staff_api_call_days` to `technical_settings`, empty at
    first: from 30 to 730 days (90). Koha has no preference for it. It has no
    key in the file. Its effect is in [staff API](staff-api.md), item 29.
162. **Borrowing on the patron's own device, in the group "Self-service terminals"**
    (evolution roadmap item `H-02`). Migration 524 adds
    `circulation.self_service.own_device_loans`, off, empty at first: no, at the
    branch of the Item, or at the patron's branch (Koha: `OpacTrustedCheckout`,
    `0`; its `1` is the last one). It also adds
    `circulation.self_service.own_device_with_debt`, no, empty at first: whether who
    owes more than the limit may borrow there by confirming it. Koha has no
    preference for it and always lets them confirm (Paulo, 2027-01-01). Neither has a
    key in the file. Their effect is in
    [self-service](../circulation/self-service.md), items 18 to 21.
163. **The limits of Items by branch, in the group "Branches"** (evolution roadmap
    item `W7-09`). Migration 520 adds `circulation.branches.item_limits` (Koha:
    `UseLibraryFloatLimits`, `0`), empty at first. It has no key in the file. Its
    effect is in [balancing the collection](../circulation/rotation.md), items 19
    to 24.
164. **The copies of articles on the OPAC** (evolution roadmap item `W7-11`).
    Migration 521 adds the six choices of `opac.copies`: what the patron must
    fill in, for a title, for an Item and for both (Koha:
    `ArticleRequestsMandatoryFields`, `ArticleRequestsMandatoryFieldsRecordOnly`
    and `ArticleRequestsMandatoryFieldsItemOnly`), the formats
    (`ArticleRequestsSupportedFormats`), whether a part leads to its host
    (`ArticleRequestsOpacHostRedirection`), and when the link shows
    (`ArticleRequestsLinkControl`). None has a key in the file. Their effect is in
    [article copies](../circulation/article-copies.md).
165. **Home delivery, a group of its own** (evolution roadmap item `W7-12`).
    Migration 539 adds `circulation.home_delivery.consent_months`, 12, and
    `circulation.home_delivery.past_visit_days`, 30, empty at first: for how long
    an agreement is worth and a past visit is kept. Koha has neither, and keeps
    both with no end. None has a key in the file. Their effect is in
    [home delivery](../circulation/home-delivery.md), items 5 to 12.
166. **The prices of Items in an import, in the group "Cataloging"**. Migration 548
    adds `technical.cataloging.koha_item_prices` to `technical_settings`, off,
    empty at first, changed with the permission `catalog_policy`. It has no Koha
    preference: Koha always does as with it on (DEV-0115). It has no key in the
    file, and the switch from Koha neither saves it nor follows it. Its effect is
    in [items](../catalog/items.md), item 54a.
167. **The call number an Item comes without, in the group "Cataloging"**. Migration
    549 adds `technical.cataloging.call_number_from` to `technical_settings`:
    `dewey` at first, `udc` or `nothing`, changed with the permission
    `catalog_policy`. It has no Koha preference: Koha leaves such an Item without
    a call number. It has no key in the file. Its effect is in
    [items](../catalog/items.md), item 56.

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
installation and every recorded scenario behave as before: the row starts
empty. A saved `ReturnBeforeExpiry` follows the domain port of
`CalcDateDue`, covered by the due-date edge case 11 of
[due date](../circulation/due-date.md), and is shown against the oracle at
both values by the recording of item 22
(`crates/elzevir-domain/tests/data/koha-return-before-expiry-oracle.tsv`).

## 4. Edge cases

`codegen` refuses, naming the entry and the field:

- a key that is not `domain.group.column` in `snake_case`, or whose domain
  has no settings row;
- two choices with the same last part, which would be two columns of one
  name;
- a Koha origin that is not a preference of the pinned inventory
  (`data/koha-<series>/sysprefs.json`), or neither an origin nor a
  `koha_job`, or both;
- a `koha_default` that differs from the default Koha installs for an origin;
- a type it does not know;
- a `whole_number` default that is neither empty nor digits;
- an `option_set` with no word, more than 16, a word twice, or a default
  word it does not list;
- an exception for a level it does not know, or for the same one twice;
- an effect without effect that names no roadmap card;
- a channel named twice, an unknown channel, or no channel;
- a permission that does not change choices;
- a Fluent ID missing from the English or the Portuguese file.

Unit tests of `elzevir-data` check that every key round-trips through
`from_key`, that keys are sorted and unique, that every origin's Koha default
matches, and that only the choices of item 109 allow an exception. Another checks
that a choice names money and patron blocks exactly when a change of it needs a
reason.

With `ReturnBeforeExpiry` on and a patron without an enrolment end, Koha
caps the due date at 23:59 of the current day, because
`dt_from_string(undef)` reads the empty date as now (its comment says the
empty date is skipped). The recording keeps the 6 lines that show it. No
Elzevir patron lacks an enrolment end: `patrons.expires` is required, and
the switch derives an empty `dateexpiry` from the patron category
([Koha patrons](../migration/koha-patrons.md), item 10), so the input never
reaches a due date here and no deviation applies. The domain function skips
the cap when it is given no end, as Koha's comment intends.

## 5. Deviations

None: the registry decides nothing by itself.

## 6. Out of scope

- The Koha test replays of `elzevir-scenarios` keep building their own
  due-date context: they reproduce Koha's tests with the preferences each
  test sets, which is their purpose.
- Exceptions of the other choices: each enters the table of item 109 when a
  library needs it. Patron-block choices: `W1-8c`.
- `[circulation] long_overdue` stays in `elzevir.toml`: it is a schedule of
  thresholds, not one ceiling, and `W1-8b` names only the four ceilings. The other groups: `W2-28`.
