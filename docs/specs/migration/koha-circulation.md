# Koha migration, part 2: checkouts, holds, accounts, and history (v0)

> Status: v0, tasks 5.2a (checkouts and holds, items 1 to 8), 5.2b (patron accounts, items 9 to 13), 5.2c (returned checkouts, items 14 to 17), and 7.7b (ended holds and cancellation reasons, items 18 to 21) of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5). Basis: [part 1](koha-patrons.md), [checkout](../circulation/checkout.md), [renewal](../circulation/renewal.md), [holds](../circulation/holds.md), [account](../circulation/account.md), [check-in](../circulation/check-in.md), and [Koha import](../catalog/universal-import.md). Acceptance criterion: **every active checkout and hold in Koha reaches the right patron and item, in queue order, and every account arrives complete, with the same balance, or appears in the report with a reason**.

After writing the patrons, the same `elzevir migrate-koha` from part 1 writes the dump's checkouts and holds, the patrons' accounts, and finally the checkouts that have already been returned. Import the collection first, with provenance and matching by `biblionumber`. That import tells Elzevir which Instance and item correspond to the Koha numbers. Koha numbers stay outside the core. The import and part 1 populate the boundary tables used for all lookups.

## 1. Behavior

### Looking up Koha numbers

1. Find the patron by the `borrowernumber` saved in part 1. Find the item by the `itemnumber` saved during import (952$9). When zero or multiple items have that number, use the barcode that `items.barcode` gives for that `itemnumber`. Find the Instance by the `biblionumber` (999$c) saved during import. Find the branch by code. A missing or ambiguous match excludes the row, with the reason recorded (item 6).

### Checkouts

2. Each `issues` row becomes an active checkout. Use `issuedate` as the checkout time and `date_due` as the due time, both in the library time zone. Use `branchcode` as the checkout branch, `renewals_count` and `lastreneweddate` for renewal details, and `onsite_checkout` for on-site checkout. A row missing an `issue_id`, patron, item, checkout time, due time, or branch is excluded as incomplete.
3. The checkout is written as it was in Koha, bypassing circulation rules such as limits, blocks, and due-date calculation. Those rules apply to new checkouts. An item checked out in Koha stays checked out. The item version is incremented so the OPAC shows it as on loan. An item with an existing Elzevir checkout cannot receive a second one. If the patron matches, the row counts as already migrated. If the patron differs, the row is excluded.

### Holds

4. Each `reserves` row becomes a hold according to `found`.

   | Koha | Elzevir |
   |---|---|
   | empty | queued for the Instance, at the `priority` position |
   | `W`, `P` | captured and waiting at the pickup branch from `waitingdate` (or `reservedate` if absent) through `expirationdate` |
   | `T` | captured and in transit to the pickup branch |

   `reservedate` is the date the hold was placed (creation time is midnight in the library time zone), `branchcode` is the pickup branch, `item_level_hold` indicates whether the patron requested that item, and `itemnumber` is the requested or captured item. A captured hold without an item is excluded as incomplete.
5. The migration writes holds in Koha order for each record. It writes captured holds first, then orders by queue position and then by hold number. It appends each queued hold to the Instance's queue, which it renumbers as for a new hold. A hold in transit opens an item transfer from its current branch to the pickup branch, as when staff capture it at the desk, unless the Item already has an open transfer; Koha's own open transfer of the Item replaces it ([transfers](../circulation/transfers.md), item 17). If the patron already has a hold on the Instance, the row counts as already migrated.
5a. A hold whose patron asked to cancel it (`hold_cancellation_requests`, by `hold_id`) arrives with the request and the time of the first one (`creation_date`), whatever its state, since Koha keeps a request when the hold goes back to the queue ([holds.md](../circulation/holds.md), items 41 to 46). A repeated request for the same hold stays behind (DEV-0010). The report counts the holds that come with a request and the repeated requests dropped.
6. A queued hold suspended in Koha (`suspend`) arrives suspended through the date in `suspend_until` (the time is discarded, as in Koha) or indefinitely ([holds.md](../circulation/holds.md), item 19). The report counts it. The report also counts deliberate deviations. The end date of a queued hold (`expirationdate` without `found`) is discarded because queued holds in Elzevir do not expire. Transfers unrelated to holds are excluded.

### Writing and reporting

7. Each write command (`patrons.migrate_koha_circulation`, recorded in `audit_log`) handles at most 500 checkouts and 500 holds, or 500 open [return claims](../circulation/return-claims.md) (item 30), which go after every checkout. Rerunning does not create duplicates (items 3 and 5).
8. The report follows part 1 and contains only counts and Koha numbers. It lists checkouts migrated and excluded, with their `issue_id` and reason, and holds migrated and excluded, with their `reserve_id` and reason. It lists the open return claims the same way, by `return_claims.id`. It includes the item 6 counts and the number of rows already migrated.

### Accounts

9. The migration brings over every line of each patron's account, whether paid or unpaid (Paulo's decision, 2026-11-26). Each `accountlines` row becomes an entry with its type (exactly one of `debit_type_code` and `credit_type_code`), `status`, `amount` and `amountoutstanding` in cents (rounded half away from zero and counted in the report), `date` as the entry date (or `timestamp` if absent), and `timestamp` as the last change in the library time zone. These are `TIMESTAMP` columns, as is `account_offsets.created_on` (item 11), so they are read as UTC, as `mysqldump` writes them (item 18). A row missing a number, patron, type, amount, or date is excluded.
10. The type is one of the types installed by every Koha installation ([account.md](../circulation/account.md), item 27). A type created locally in Koha arrives as `MANUAL` (debit) or `CREDIT` (credit), even one with the code of an Elzevir settlement ([account](../circulation/account.md), item 36). The report counts each local code, and Elzevir does not store it. The item (`itemnumber`) and branch (`branchcode`) carry over if they exist in Elzevir. Otherwise the entry arrives without them. A fine tied to an active checkout (`issue_id`) stays linked to the migrated checkout so the daily fine keeps accruing on the same entry.
10a. The `PAYMENT_TYPE` authorised values become the register of payment methods ([account](../circulation/account.md), item 50), each by its description, or by its code without one, cut to 100 characters. A name the register has already, whatever the case of the letters A to Z, stays as it is. The branches a value is limited to do not come: every desk is offered every method. An entry with a `payment_type` keeps the name of its method; a code that is no longer in the list comes as written. The report counts the methods added.
11. Account movements (`account_offsets`) come with the account and link the same entries. They include `CREATE`, `APPLY`, `OVERDUE_INCREASE`, `OVERDUE_DECREASE`, and `VOID`, with their amount and time. Movements that link to no migrated entry are excluded and counted. Each entry keeps its Koha balance. The movements provide its history.
12. A patron's account is written in full in one command (`patrons.migrate_koha_accounts`, about 500 entries per command). The migration excludes accounts of patrons it did not migrate. A patron who already has an entry in Elzevir counts as already migrated and receives no entries. The migration runs with the server stopped, immediately after migrating patrons, and creates each account from scratch.
13. The report lists counts of migrated accounts, entries, and movements, accounts already migrated, patrons whose accounts were excluded, excluded entries with their `accountlines_id`, excluded movements, rounded amounts, and local types brought over as `MANUAL` or `CREDIT` with their code and count.

### Returned checkouts

14. Each `old_issues` row becomes a returned checkout. Use `issuedate`, `date_due`, and `returndate` in the library time zone, `branchcode` as the checkout branch, `checkin_library` as the return branch (or the checkout branch if absent), and `renewals_count` and `onsite_checkout`. A row missing an `issue_id`, item, branch, checkout time, due time, or return time is excluded as incomplete. A row whose item or branch does not exist in Elzevir is also excluded.
15. The returned checkout retains the patron only if they were migrated and have chosen to keep their reading history (Koha's `privacy`, [part 1](koha-patrons.md), item 8), as on a return in Elzevir ([check-in](../circulation/check-in.md)). The others, including those Koha already anonymized, arrive without patrons and count only toward the item's history.
16. Each imported `issue_id` is stored in the `koha_keys` boundary table (kind 3, migration 65). Rerunning does not import the same checkout twice. Each write command (`patrons.migrate_koha_history`) handles at most 500.
17. The report gives the number imported, the number retaining a patron, the number already migrated, and the exclusions with their `issue_id` and reason.

### Ended holds

18. Each `old_reserves` row becomes an ended hold ([holds](../circulation/holds.md), item 22). A row with `found` `F` ends as filled; a row with a `cancellationdate` ends as cancelled, which covers holds Koha cancelled at the desk, in the OPAC, and when they expired (`Koha::Hold::cancel`). Use `reservedate` as the day it was placed, `timestamp` as when it ended (the move to `old_reserves` sets it, while `cancellationdate` keeps only the day; a `TIMESTAMP` column is in UTC in the dump, since `mysqldump`, as `koha-dump` runs it, sets `TIME_ZONE='+00:00'`), `branchcode` as the pickup branch, and `itemnumber` as its Item when there is one. A row without a `reserve_id`, `biblionumber`, pickup branch, `reservedate`, `timestamp`, or one of the two endings is excluded as incomplete. A row whose Instance, Item, or branch does not exist in Elzevir is excluded with that reason.
19. A cancelled hold keeps its `cancellation_reason` by name, as an Elzevir cancellation does: the `lib` of the `HOLD_CANCELLATION` authorised value with that code (Koha's `Koha::Hold::strings_map` shows the same), or the code itself when the dump has no such value. The ended hold keeps its patron only as a returned checkout does (item 15).
20. Each `HOLD_CANCELLATION` authorised value with a name (its `lib`, else its code, at most 100 characters) joins the library's cancellation reasons ([holds](../circulation/holds.md), item 20), unless a reason of that name already exists, ignoring case. Values that would repeat a name, or are longer, are counted and left out. Each imported `reserve_id` is stored in `koha_keys` (kind 6, migration 86), so rerunning adds nothing twice. The same write commands as item 16 carry at most 500 ended holds, and the first carries the reasons.
21. The report gives the ended holds imported, how many kept a patron, how many were already migrated, the exclusions with their `reserve_id` and reason, and the reasons added, already present, and left out.

### In-house uses

22. Each `statistics` row of type `localuse` becomes an [in-house use](../circulation/check-in.md), item 11: its Item (`itemnumber`), its branch (`branch`), and its moment (`datetime`, a `DATETIME`, so in the library time zone as written). Koha writes these rows for a check-in of an Item not on loan with `RecordLocalUseOnReturn` on, and for a checkout to a statistical patron. The patron and category of a row do not come. The other types of `statistics` are skipped as the dump is read, so they never count against the row limit. A row without an Item, branch, or moment is excluded as incomplete; a row whose Item or branch did not come is excluded with that reason.
23. `statistics` has no key, so the rows are grouped by Item, branch, and moment, and each group adds only the uses that Elzevir does not already have for that Item, branch, and moment. Rerunning adds nothing, and two uses in the same second stay two. The uses go in the same write commands as item 16, at most 500 groups each. The report gives the uses imported, already migrated, excluded because their Item or branch did not come, and incomplete, and how many more uses Koha's Items count (`items.localuse`) than their dated rows, for example after `cleanup_database.pl` purged old statistics. Those undated uses do not come, because a use needs a moment for the reports.

## 2. Tests

- `crates/elzevir-app/tests/koha_migration.rs` covers reading `issues`, `reserves`, `accountlines`, `account_offsets`, `old_issues`, and `old_reserves` from the synthetic dump, time zones, queue order, local types, amounts in cents, and batching.
- `crates/elzevir-store/tests/koha_migration.rs` covers, after importing the synthetic collection, checkouts matched by `itemnumber` and by barcode, queued, waiting, and in-transit holds (including the transfer), accounts with their movements and the fine linked to the checkout, returns and ended holds retaining patrons only with consent, cancellation reasons by name, every reason for exclusion, and a second run without duplicates.
- `crates/elzevir-app/src/koha_migration/local_uses.rs` covers grouping the `localuse` rows by moment and counting the undated uses; `crates/elzevir-store/tests/koha_migration.rs` also covers in-house uses with their exclusions and a second run that adds none.
- `crates/elzevir/tests/cli.rs` covers the command report without personal data.
- In-house uses on a copy of the oracle (2026-12-03): with `RecordLocalUseOnReturn` on, three check-ins of Items not on loan wrote 3 `localuse` rows, and 4 more uses were added to one Item's `items.localuse`. `switch-from-koha` brought the same 3 uses (Item, branch and moment equal row by row) and reported the 4 undated ones.
