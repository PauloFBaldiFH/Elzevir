# Circulation rules

> Status: task 3.2, parts a (resolution, command, and persistence) and b (screen). Based on Koha 26.05.05 and [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 3 table, row 3.2; §3.4, "a resolution function that explains where each value came from").

## 1. Behavior

1. A rule is a value of one **kind** (66: Koha's 57 in `$RULE_KINDS` and nine of Elzevir's own, `enrolment_fee`, those of the [fees of loans](rental-fees.md) and the five of the [requests to other libraries](interlibrary-loan.md), all generated in `elzevir-data`) in a **scope** with three dimensions: branch, patron category, and circulation policy. Each dimension is a registry entry or "any." The policy takes the place of Koha's item type, which Elzevir does not have.
2. There is at most one rule per kind and scope. The value is text up to 32 characters, and **empty text is a value**. A more specific empty rule hides a number from a less specific rule.
3. **Resolution.** The effective rule for a branch, category, and policy is selected from rules with a scope that covers the request. A rule dimension covers the request when it is "any" or equals the requested value. If the request says "any," only rules with "any" in that dimension qualify. Among covering rules, a specific branch takes precedence, then a specific category, then a specific policy. Thus a branch rule for any patron and any policy takes precedence over an all-branches rule for the exact category and policy.
4. Resolution returns the rule itself with its scope, indicating where the value came from. It is a pure domain function (`effective_rule`) and the only one that resolves rules.
5. **Writes** use `circ.set_rules` with the circulation policy permission, and with money and patron blocks for a rule that charges or suspends, so a command with both kinds needs both ([staff profiles](../operations/staff-profiles.md), item 43d) (Koha: `manage_circ_rules` for all). The command accepts one scope and several kinds with their values, and writes all or nothing:
   - a value replaces the previous one;
   - no value deletes the rule;
   - an empty value deletes the rule when the kind cannot be blank (`can_be_blank` false);
   - unknown or duplicate kinds are rejected;
   - a scope with a dimension the kind does not use is rejected (for example, `max_holds` by policy);
   - a value longer than 32 characters is rejected. For new staff entries, counts and durations take whole numbers from zero, switches take `0` or `1`, dates take a calendar date in `YYYY-MM-DD`, and each choice takes one of its supported codes. The note remains free text. Each refusal names the rule and gives the accepted format or codes.
   - new staff entries for loan periods (`issuelength`, `renewalperiod`), shorter loans (`decreaseloanholds`), renewal windows (`norenewalbefore`, `noautorenewalbefore`, `no_auto_renewal_after`), pickup (`holds_pickup_period`), the days of a recalled loan (`recall_due_date_interval`) and those on the shelf of the hold that asked (`recall_shelf_time`) take 0 through 3,650 in the unit of the rule. This single limit also applies when the unit comes from a different scope. Existing and imported values keep their text and blank handling ([DEV-0055](../../known-deviations.md)).
   - amounts and rental discounts take digits with an optional fractional part. Staff may use a dot or a comma for money. Store a dot, including for the expired hold and lost item processing fees. The amount must fit in signed 64-bit cents after rounding. A discount can reach or exceed 100%.
   - an unknown branch, category, or policy in the scope is rejected.
6. A branch, patron category, or policy in use by a rule cannot be deleted.
7. Rules are excluded from the import summary (they are outside catalog content).

### Screen (`/equipe/admin/regras`)

8. The screen opens with either permission of item 5, and each rule has its field only for the account that may change it; for another account it shows the value that applies and the name of the permission. With neither permission, or for a form that sends a rule the account may not change, return 403.
9. **Overview.** One row per scope with rules, ordered by branch, category, and policy ("any" first), with registry names, five main kinds (loan period, simultaneous checkouts, renewals, fines, holds), and the number of rules in the scope. Each row opens its scope.
10. **Scope.** Three lists select branch, patron category, and policy, each with "any." For the selected scope, each kind appears in a row in the groups checkout, renewal, fines and suspension, holds, check-in, fees, recalls, bookings, and article requests, with:
    - the stored value for this scope, which can be edited;
    - the effective value, resolved by `effective_rule`, and its origin: "this scope," the scope of another rule with registry names, or "no rule."
11. A kind the scope does not permit (for example, `max_holds` with a policy selected) has no input. It shows only the effective value and the dimension the kind does not use.
12. **Save** sends just the kinds changed from stored values in one `circ.set_rules`. An empty field deletes the rule. To store empty text on purpose (hiding a less specific rule), check "blank" beside the field. The checkbox is hidden for kinds that cannot be blank.
12a. **Two people at the same page** (audit of rules, CFG-4). Each field also sends what the page showed (`w.<rule>`). Only what differs from that is a change, so whoever saves an older page does not put back what someone else changed meanwhile in another rule. When both changed the same rule, nothing is saved (status 409): the page names each such rule with the value it has now and the one typed, keeps what was typed, shows the saved value of every other rule, and a second save puts the typed value in place. Two forms sent at the same instant with the same rule keep the last one. Koha (`admin/smart-rules.pl`) always keeps the last save, without a word: a deviation, on purpose, of the screen alone.
13. A rejection shows the reason and redisplays the screen with the entered values, with no writes. The name of each kind and each rejection comes from Fluent.

### Declared effect of each kind (W1-4)

16. Every kind has a **declared effect**, a pure domain function with an exhaustive `match` (`rule_effect`), so a kind added to `$RULE_KINDS` without one does not compile. The effect is not "some code reads it": it is whether a stored value changes a result (Pass 3, document 10, section 3, and decision D3 of the v7.5 audit).
    - **Decides** (59 kinds): a value changes a checkout, renewal, fine, suspension, hold, check-in or enrolment.
      `finedays` changes nothing where the rules lend by the hour, and its row says so beside the value that applies ([suspension](suspension.md), item 2a; DEV-0058).
    - **Note** (1, `note`): the text that goes with a rule line; it decides nothing and promises nothing.
    - **Stored, no effect yet** (none since W2-33): legitimate Koha rules a version keeps but does not apply. Each names the roadmap item that gives it effect.
    - **Hidden** (6): rules of modules this version does not have. Each names the module.
16a. **A value that another one empties** (audit of rules, CFG-11). The row says so, and how to correct it, where `fine` has an amount and no loan of the scope has a charging interval (`chargeperiod` empty or zero), and where `finedays` has days and the longest suspension (`maxsuspensiondays`) is zero for every loan of the scope. And where recalls are allowed and `fine` has an amount but `recall_overdue_fine` has none, which makes the delay of a loan asked back free. A narrower scope with the missing value counts: the row is silent when some loan is charged. The calculation is Koha's in both, which says nothing.
17. The screen shows the 60 kinds that decide or annotate and does not show the 6 hidden kinds. A stored kind would be shown with an editable value and the mark "Stored, no effect yet", with a line saying that Elzevir keeps the value and does not apply it in this version. A group left with no kind (bookings, article requests) is not shown. The three fees of loans and their discount are in the group "Fees", with the enrolment fee. The five of the requests to other libraries have their own group, shown while that module is on, and so have the six of the recalls. 60 + 6 = 66.
18. **No value is lost.** Hidden kinds keep their stored values: the Koha migration still writes them (`patrons.migrate_koha_rules`, decision D3), the overview still counts them, and the cutover report lists them (W1-3). They come back on the screen when their module arrives.
19. `circ.set_rules` refuses a hidden kind (`HiddenRule`), so a form posted by hand to `/equipe/admin/regras` cannot change one. The refusal says which rule, that its module does not exist in this version, and that its value is kept. The Koha migration does not go through the command's check, so migrated values are still written.

| Kind | Effect | Why, and when it changes |
|---|---|---|
| `onshelfholds` | Decides | Whether an Item on the shelf may be held: 1 always, 0 (and no rule) only an Item that is out, 2 only when every Item the patron could hold is out ([holds](holds.md), item 4.8; W2-20, PR 1). Without a rule its effective cell says that 0 applies and what it means |
| `opacitemholds` | Decides | Whether the patron may (Y, and no rule) or must (F) choose the Item, or may not (N), on the OPAC and the API; the desk is not held to it ([holds](holds.md), item 4.9; W2-20, PR 2). Without a rule its effective cell says that the patron may choose |
| `decreaseloanholds` | Decides | The shorter loan, in days, when more patrons wait than the library allows; a value, even 0, wins over `decreaseLoanHighHoldsDuration`, an empty one does not ([high holds](high-holds.md); W2-20, PR 3) |
| `waiting_hold_cancellation` | Decides | Whether the patron may ask, on the OPAC and the API, to cancel a hold waiting for pickup: any value but 0 and empty; without a rule, no ([holds](holds.md), items 41 and 42; W2-22, PR 3) |
| `enrolment_fee` | Decides | The fee of an enrolment and of its renewal, by patron category; no rule, blank or zero is no fee. Koha keeps it in the category ([the enrolment fee](enrolment-fee.md); W2-24) |
| `hold_fee`, `expire_reserves_charge` | Decides | The fee of a hold, when the library charges it, and of a hold not picked up in time; no rule, blank or zero is no fee ([hold fees](hold-fees.md); W2-33, PR 1) |
| `rental_fee`, `rental_fee_daily`, `rental_fee_hourly` | Decides | The fee of a loan: for the loan, for each day and for each hour; no rule or zero is no fee. Koha keeps them on the item type ([fees of loans](rental-fees.md); W2-33, PR 2) |
| `rentaldiscount` | Decides | The percentage taken off `rental_fee`, read at the branch of the desk ([fees of loans](rental-fees.md), item 3; W2-33, PR 2) |
| `recalls_allowed`, `recalls_per_record`, `on_shelf_recalls`, `recall_due_date_interval` | Decides, shown while the module `recalls` is on | Who may ask for a book back, and the new due date ([recall](recall.md), items 7 and 11) |
| `recall_overdue_fine` | Decides, shown while the module `recalls` is on | The fine of a late loan that somebody asked back, in place of `fine` ([recall](recall.md), item 17a) |
| `recall_shelf_time` | Decides, shown while the module `recalls` is on | The days on the shelf of a hold that asked for a loan back; without a value, those of `holds_pickup_period` ([recall](recall.md), item 18b) |
| `bookings_lead_period`, `bookings_trail_period` | Hidden | Item bookings do not exist; horizon item H-01 |
| `article_requests`, `article_request_fee`, `open_article_requests_limit` | Hidden | Article requests are out of scope (doc 03, Block B) |
| `unseen_renewals_allowed` | Hidden | Renewals counted as "unseen" (Koha's `UnseenRenewals`) do not exist, so nothing triggers it |

The proof that the stored kinds decided nothing is the Pass 2 probe `p2_rule_kinds_without_effect`: each runs with values that decide differently in Koha 26.05 and gives the same result in the store. W2-20, W2-22 and W2-33 invert it, one rule at a time: for `onshelfholds` the inverted probe is `onshelfholds_decides_since_w2_20` in `crates/elzevir-store/tests/hold_rules/on_shelf.rs`, for `opacitemholds` it is `opacitemholds_decides_since_w2_20` in `crates/elzevir-store/tests/hold_rules/opac_item.rs`, for `decreaseloanholds` it is `decreaseloanholds_decides_since_w2_20` in `crates/elzevir-store/tests/hold_rules/high_holds.rs`, and for `waiting_hold_cancellation` it is `waiting_hold_cancellation_decides_since_w2_22` in `crates/elzevir-store/tests/hold_rules/cancellation_requests.rs`. For the fees, the recorded cases of Koha are replayed: [hold fees](hold-fees.md) and [fees of loans](rental-fees.md), section 6.

### Explaining precedence (IA12a)

14. When two or more stored rules of the same kind cover the requested scope, the effective cell offers **Why this rule?**. Opening the disclosure explains the first dimension that separates the effective rule from the next matching rule in resolution order. Show the next rule's value and scope with registry names. A saved blank still takes precedence and appears as empty. A tie in values does not erase a difference in scope.
15. Use the same stored snapshot as the effective column, including on a rejected form. Typed changes have no effect until saved. With no alternative, omit the disclosure. Do not infer a loan decision or a due date. This explanation needs no reader record, additional lookup, provider or write.

### The rule a new library starts with

20. **Why.** Without any rule a loan has the limit of 0 and is due the same day, as in Koha. A library made by `elzevir init` or by the setup screens had no rule, so its first loan asked for a confirmation and was due at once. The installation now writes one starting rule. The meaning of "no rule" in items 3 and 4 does not change, and no value is built into the engine: the starting rule is stored like any other, at branch, category and policy "any", so the staff see it in the overview, change it, and any more specific rule wins over it.
21. **Values.** They are data, in `data/elzevir/library-profiles.json` ([library profiles](../operations/library-profiles.md)). The setup writes eight kinds, and a ninth, `finedays` 1, with the public, school, and university profiles: each day late suspends the patron for one day:

    | Kind | School | Any other new library | Koha's onboarding |
    |---|---|---|---|
    | `maxissueqty` | 3 | 5 | 50 |
    | `issuelength`, `lengthunit` | 14 days | 14 days | 14 days |
    | `renewalsallowed` | 3 | 3 | 10 |
    | `renewalperiod` | 14 | 14 | 14 |
    | `reservesallowed` | 3 | 5 | 10 |
    | `holds_per_record` | 1 | 1 | 1 |
    | `onshelfholds` | 1, yes | 1, yes | 1, yes |

    The loan period, the renewal period, one hold per record and holds on Items on the shelf are what Koha's onboarding offers. The three quantities are lower because they apply to every patron until the library writes rules by category, and 50 loans with 10 renewals would let one patron keep a small collection for five months. They follow published regulations of Brazilian libraries (read on 2026-12-21): 3 works for 14 days, renewed for 14 (Biblioteca Pública do Paraná); up to 10 Items, 3 renewals (Porto Alegre, public); 5 Items for 14 days for undergraduates (UFMG); 3 renewals and 3 holds (UFPel); 2 books for 7 days and 3 books for 15 days with 3 renewals (two schools). A patron may hold as many Items as they may borrow. Those of Porto Alegre, UFMG and UFPel take holds only on Items that are out; the starting rule keeps Koha's yes, so that a first hold is not refused, and a library that follows them sets `onshelfholds` to 0 or 2 (item 16).
22. **Which libraries.** Every new one: `elzevir init` with or without `--profile`, and the setup screens with any profile, "Empty" included, since a branch and a policy registered later need the rule as much. "Empty" and the command without a profile get the values of any other library. The review screen and the output of `elzevir init` give the values. Nothing changes in a library that already exists: `circ.set_starting_rules`, which only the installation sends, writes nothing where any rule is stored, and an update of Elzevir does not send it. The History of the rules shows it as written by the installation.
23. **What it leaves without a rule**, each with the meaning of its absence: fines (`fine`: none), and suspensions (`finedays`: none) without a profile and with the specialized one, as Koha's onboarding writes 0; `holds_per_day` (no daily limit; the total already limits); `opacitemholds` (the patron may choose the Item, needed for a set in volumes; Koha's onboarding writes N, which it does not show in its form); `holds_pickup_period` (the library's waiting period) and `daysmode` (the library's calendar choice), which would otherwise cover those choices; automatic renewal, limits for use inside the library and the modules this version does not have.
24. **The switch from Koha takes it out.** `switch-from-koha` may run on a library made this way, and a general rule that Koha does not have would decide loans Koha leaves to no rule. `patrons.migrate_koha_rules` removes the starting rules, in the same transaction and before writing Koha's, and the report says how many. A kind the staff saved for any branch, category and policy since is the library's own and stays, even at the starting value: the audit log tells the two apart ([Koha cutover](../migration/koha-cutover.md), item 7a). `migrate-koha`, which brings no rules, leaves it.

## 2. Origin in Koha

- `installer/onboarding.pl`, step 5, and `onboardingstep5.tt`: Koha's web installer does not finish without a circulation rule. Its form offers all libraries, categories and item types, with the values of item 21, and writes the others itself (items 21 and 23).

- `Koha::CirculationRules::get_effective_rule`: search with `branchcode`, `categorycode`, and `itemtype` equal to the request or `NULL`, sort by the three columns descending and take the first row. MySQL puts `NULL` last in descending order.
- `Koha::CirculationRules::set_rule`: required scope by kind, empty value becoming removal, decimal value validation.
- `circulation_rules.rule_value` is `varchar(32)`.

## 3. Parity

`exigida` for resolution. Evidence:

- `scenarios/circulacao/regras-efetivas.koha.json`: oracle rules and the effective rules returned by Koha (`GET /api/v1/circulation_rules?effective=true`) for 24 combinations (branch or any, two categories or any, three item types or any). `crates/elzevir-scenarios/tests/rules.rs` resolves the same rules in Elzevir. All 24 × 57 = 1,368 responses match. The kinds of Elzevir's own are not in the recording, and none of its rules sets one. Koha codes become generic IDs inside the test and do not reach the domain.
- The recorder is `tools/circ-rules-recorder/record.py`. The oracle has few actual rules, so it adds six temporary sets (branch versus category, category versus type, empty value hiding a number, general rule), records, removes them, and checks that the original rules were restored.
- Resolution and value unit tests. `crates/elzevir-store/tests/circulation_rules.rs`: save, replace, delete, preserve empty values, empty values that delete, rejections without writes, and policy in use.
- `crates/elzevir/tests/circulation_rules.rs` against the actual server: permissions, save only changes through the screen, checked blank, value origin, and rejection that preserves entered values.

Items 20 to 24 are `livre`: the values of a new installation are configuration, not a rule Koha computes. Evidence: `crates/elzevir/tests/init.rs` (each profile and none: the stored rules, the printed line, and a first loan that goes through with no confirmation and is due 14 days later), `crates/elzevir-store/tests/circulation_rules.rs` (a library with a rule is left as it is; the migration takes out the starting rules and keeps the ones the staff saved) and `crates/elzevir/tests/koha_switch_page.rs` (the switch on a library made by `init`).

For item 14, compare the explanation with normal resolution for every recorded scope and kind. Removing the winning scope in a test copy must yield the displayed alternative. The disclosure is a local view with no execution path into checkout, fines, holds or due dates. The normal circulation parity suites apply unchanged, independently of provider availability.

## 4. Edge cases

1. An empty branch rule (empty `finedays` at MAIN) takes precedence over `finedays = 2` for any branch with the exact category and type. The result is empty.
2. A request with branch "any" ignores all branch-specific rules.
3. A new policy with no rules of its own receives rules applicable to any policy.

## 5. Deviations

None in resolution. Koha stores item type in the scope, and Elzevir stores circulation policy, the same dimension under another name (ADR 0003).
