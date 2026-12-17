# Verifying Koha migration (v0)

> Status: v0, task 6.2 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 6, approved by Paulo on 2026-11-27). Items 1 to 12 in 6.2a (branches, categories, patrons, records, and items, PR #277). Items 13 to 17 in 6.2b (checkouts, holds, accounts, and history, PR #278). Item 18 in 6.3a (circulation rules). Item 19 in 6.3b (calendar). Items 20 to 28 in 10.8 (serials). Basis: Koha [cutover](koha-cutover.md), [patrons](koha-patrons.md), and [circulation](koha-circulation.md). Acceptance criterion: **zero unexplained differences and no personal data in the report**.

Cutover and migration report what they excluded according to the migrator's own decisions. The verifier independently rereads the dump and the Elzevir database. It compares them by Koha number and explains each difference from the dump and database without using the migration report. An unexplained difference is a defect to investigate.

## 1. Behavior

### The command

1. `elzevir verify-koha --data-dir DIR DUMP` reads the same dump used for cutover (the full dump, with or without gzip) and the database in the data directory. The directory is locked during the read, as with every command that opens it. The verifier makes no writes.
2. The verifier reads the dump twice, once with the patron migration reader (using the same plan and cleaning rules) and once with the cutover collection reader. It reads the database via the boundary tables that store Koha numbers (`koha_codes`, `koha_keys`, `import_identities`, `item_origins`).
3. **Output.** The command writes the report to standard output. It exits with an error if it finds an unexplained difference, allowing a script to stop at that point.

### What is compared

4. **Branches.** Every `branchcode` in `branches` must exist in Elzevir with the same name (`branchname`).
5. **Categories.** Every `categorycode` in `categories` must exist in Elzevir.
6. **Patrons.** Every `borrowernumber` in `borrowers` must occur once in Elzevir with the same card number, branch, and category. The comparison uses values after migration cleaning (items 9 and 10 in [patron migration](koha-patrons.md)). A patron anonymized in Elzevir after cutover is only counted.
7. **Records.** Every `biblionumber` in `biblio_metadata` must exist in exactly one Elzevir Instance. For a readable record the verifier compares the SHA-256 of the decoded SQL metadata cell with the SHA-256 of the retained MARCXML original on that Instance. Missing evidence (including in older catalogs), a different serialization, or different bytes produces an unexplained `metadata` difference. Reports identify the record by number and omit the bytes and digests.
8. **Items.** Every `itemnumber` in `items` must occur once in Elzevir, attached to the Instance for its `biblionumber`, with the same barcode, home branch, and current branch. If the item has a type (`itype`), the type must also match.
9. **Extra numbers.** A Koha number in Elzevir that is missing from the dump is an unexplained difference.

### Explanations

10. A difference is explained when the verifier finds its cause in the dump or database:
    - **Excluded patron.** The reason from cleaning (missing number, card, or name, or a branch or category that does not exist), determined by the same rules as migration.
    - **Excluded record.** One of its items belongs to a branch missing from `branches` or absent from Elzevir. Import rejects the entire record ([cutover](koha-cutover.md), edge case 2).
    - **Unreadable record.** Cutover excluded the record because it could not read the MARCXML ([cutover](koha-cutover.md), edge case 4). Its items are excluded with the "record excluded" reason.
    - **Excluded item.** Its record was excluded or its barcode is repeated in the dump.

    Every other difference remains unexplained, including a different value for a patron or item that was imported.

### The report

11. For each table, the report gives the number of identifiers in the dump, the number imported, the number excluded with an explanation, and the number of unexplained differences. It then lists explanations grouped by cause, with Koha numbers, followed by each unexplained difference with the Koha number and field name (`cardnumber`, `barcode`, `homebranch`...).
12. **No personal data.** The report never includes values such as names, card numbers, barcodes, or addresses. It includes only Koha numbers, branch and type codes, and field names.

### Circulation (6.2b)

13. **Checkouts**, by `issue_id`. The item, found by `itemnumber`, must be checked out in Elzevir to the same patron with the same due time (`date_due`). If an Elzevir checkout is for an item with no checkout in the dump, the report gives its `itemnumber` because Elzevir does not store the `issue_id` of active checkouts.
14. **Holds**, by `reserve_id`. A hold must be for the same patron on the Instance with the same `biblionumber`, have the same status (`found`, queued, captured, or in transit) and suspension (`suspend` and the date of `suspend_until`). For each record, the imported queued holds must be in Koha order (`priority`, then `reserve_id`). The report identifies an Elzevir hold that matches none in the dump by `biblionumber`.
15. **Accounts**, by `borrowernumber`. The balance in cents, computed as Koha computes it by summing `amountoutstanding` across the lines, and the line count must match.
16. **History**, by `issue_id` in `old_issues`. A returned checkout must occur once in Elzevir. It retains the patron only if the patron was imported and keeps reading history (`privacy`). The patron is omitted in other cases. Patrons anonymized after cutover are excluded from this comparison.
17. **Circulation explanations** in addition to item 10. A missing number, patron, item, or date can explain why migration excluded a row. Other explanations include a patron, item, or record that was excluded, a branch missing from Elzevir, an item imported as on loan under another checkout from the dump, and a duplicate hold by the same patron on the same record.

### Circulation rules (6.3a)

18. **Rules**, by `id` in `circulation_rules`. Elzevir must have a rule with the same name and value within the scope of the same Koha codes (branch, category, and item type, or "any"). A rule cutover rejects (item 7a of [cutover](koha-cutover.md)) is explained by the same reason. A rule with a branch, category, or type missing from Elzevir is explained by the code. The report identifies a rule exclusive to Elzevir by type and scope, using `*` for "any" and `#` followed by the number for an Elzevir entry without a Koha code.

### Calendar (6.3b)

19. **Calendar**, by `id` in `repeatable_holidays` and `special_holidays`. The calendar of the branch with the same `branchcode` must have an entry on the same day (weekday, day and month, or date) with the same title and description as assigned by cutover (item 7b of [cutover](koha-cutover.md)). For a date, the open or closed status must also match (`isexception`). A row cutover excludes is explained by the same reason. A row for a branch missing from Elzevir is explained by the code. The report identifies an entry exclusive to Elzevir by branch code and day (`CTR weekday 0`, `CTR annual 12-25`, `CTR 2026-12-24`).

### Serials (10.8)

Task 10.8 of doc 03 proves the whole serials switch. The verifier compares each serials table the switch brings by Koha number, against the values the switch's own reading gives (as item 6 does for patrons), so a value the switch repairs, cuts or fits is compared as repaired, cut or fitted. Routing lists (`subscriptionroutinglist`) came with task 10.7, and so did their comparison (item 29). Vendors and their contacts are compared by the acquisitions items ([vendors](../acquisitions/vendors.md), item 26).

20. **Frequencies**, by `id` in `subscription_frequencies`. The row under the Koha number must be the factory row the switch chose, or a library row with the same rule (unit, issues per unit, units per issue) ([frequencies and patterns](../serials/frequencies-and-patterns.md), item 22). Names are not compared: factory rows read theirs from the interface's language, and the switch renames library rows (item 24 there). A frequency whose rule the switch refuses is explained by that refusal.
21. **Numbering patterns**, by `id` in `subscription_numberpatterns`. The row under the Koha number must be the factory row the switch chose, or a library row with the formula and counters the switch gives it after its repairs (item 24 there).
22. **Subscriptions**, by `subscriptionid` in `subscription`. The subscription under the Koha number must be on the Instance of the same `biblionumber` and the branch of the same `branchcode`, with the frequency and pattern under the Koha numbers in `periodicity` and `numberpattern`, the vendor under `aqbooksellerid` (none when that vendor did not come), and the terms the switch brings: the first issue's date (`firstacquidate`), the start date, the length (`numberlength`, `weeklength` or `monthlength`), the typed end date, the grace period, the irregular positions, `skip_serialseq`, the counters (`lastvalue1` to `3`, `innerloop1` to `3`, `countissuesperunit`), `closed` and the last renewal day (`reneweddate`). A subscription the switch's reading refuses is explained by its reason ([subscriptions](../serials/subscriptions.md), item 25.3), and one whose record, branch, frequency or pattern is not in the Elzevir is explained by that.
23. **Issues**, by `serialid` in `serial`. The issue under the Koha number must belong to the subscription of the same `subscriptionid`, with the same state, number (`serialseq`, as the switch stores it), planned and published dates, claim count and last claim day ([receiving](../serials/receiving.md), item 24). An issue the switch's reading leaves out is explained by its reason (deleted, a state Koha does not have, an expected issue other than Koha's last, a subscription the dump lacks), and so is one whose subscription is not in the Elzevir.
24. **Issue Items**, by `itemnumber` in `serialitems`. The Item under the `itemnumber` must be linked to the issue under the `serialid`. A link is explained when its issue or its Item is not in the Elzevir, or when an earlier row of `serialitems` linked the same Item. An Item linked to a switched issue and to no row of the dump is a difference, named by its `itemnumber`.
25. **History**, by `subscriptionid` in `subscriptionhistory`. The received and missing lists, the start and end dates and the two notes must be the ones the switch brings ([history and alerts](../serials/history-and-alerts.md), item 14). A history whose subscription is not in the Elzevir is explained by that.
26. **Alerts**, by `alertid` in `alert`. The patron of `borrowernumber` must have a request for new issues of the subscription of `externalid` (item 30 there). A row the switch leaves out is explained by its reason: another type, no patron, a subscription that does not come, a patron who did not come, or a patron anonymized since (anonymizing removes the requests). A second row of the same patron on the same subscription is explained by the first. A request in the Elzevir on a switched subscription that no row of the dump makes is a difference, named by the subscription's `subscriptionid`.
27. **Serials permissions**, by the `borrowernumber` of each staff account the switch brings, found by its login (`userid`), which the report never prints. The account must hold exactly the serials permissions that the module flag and the `serials` sub-permissions in `user_permissions` give ([staff profiles](../operations/staff-profiles.md), item 17): `create_subscription`, `edit_subscription`, `delete_subscription`, `receive_serials`, `claim_serials`, `renew_subscription`, `check_expiration` and `routing` map to "Create subscriptions", "Edit subscriptions", "Delete subscriptions", "Receive issues", "Claim issues", "Renew subscriptions", "Check expiry" and "Keep routing lists" ([routing lists](../serials/routing-lists.md), item 21), and the whole module also gives the serial settings. `superserials` has no counterpart, since the Elzevir does not split subscriptions by branch. An account the switch left out (item 20 there) is not compared.
28. **The proof on the oracle.** `tools/koha-parity/serials_whole_switch.pl` builds, with Koha's own functions and inside a transaction undone at the end, a fictional set: a fictional branch, patrons, staff accounts with serials sub-permissions, vendors with a claims contact, records with Items, and subscriptions on several frequencies and patterns (a library frequency and pattern among them) with arrived, late, claimed, missing, not issued and deleted issues, Items made on receiving, a manual history, closed and renewed subscriptions, and alert requests. It records the rows of every table the switch reads, fictional rows only, as the SQL dump `crates/elzevir/tests/data/koha-serials-whole-oracle.sql`, and, for each open subscription, the number and date of the issue Koha makes when the expected one arrives. The binary test runs `switch-from-koha` on the recording and then `verify-koha`, which must report zero differences without a cause in every table above; receiving each switched subscription's expected issue must then make the same next issue as Koha. The next ids are put back afterwards, as the other recorders do. Recorded on 2026-12-15 (five subscriptions, 17 issues, 3 issue Items, 6 alert requests, 3 staff accounts with serials permissions), the switch and the verifier agreed with Koha in every table on the first run: the only rows left out are the alert request of another type and the repeated one, each with its cause. Receiving the expected issue of the four open subscriptions (monthly, a library frequency and pattern that skip an irregular issue, quarterly with a manual history, and irregular) made Koha's next number and dates. An irregular issue without a date counts as dated on the recording day, because Koha's `GetNextExpected` shows it that way and the receiving page sends what it shows.
29. **Routing lists**, by `routingid` in `subscriptionroutinglist` ([routing lists](../serials/routing-lists.md), items 20 and 22). The patron of `borrowernumber` must be on the list of the subscription of `subscriptionid`, at the position Koha's order gives among the places that came (`ranking`, an empty one first, then `routingid`); a patron at another position is a difference in `ranking`. A row the switch leaves out is explained by its reason: no patron, a subscription that does not come, past the 500 places a list holds, a patron who did not come, or a patron anonymized since (anonymizing removes the patron from every list). A patron on a switched list and on no row of the dump is a difference, named by its `subscriptionid`.

## 2. Edge cases

1. A dump without `borrowers` or `biblio_metadata` is rejected, as with cutover.
2. In a directory where cutover has never run, each number from the dump becomes an unexplained difference and the command exits with an error.
3. If two items in the dump have the same barcode, the imported item is compared and the other is excluded with an explanation.
4. Run the verifier immediately after cutover. A checkout, hold, or payment recorded in Elzevir afterward appears as an unexplained difference because it is absent from the dump.

## 3. Koha sources

- The `branches`, `categories`, `borrowers`, `biblio_metadata`, `items`, `issues`, `reserves`, `accountlines`, `old_issues`, `circulation_rules`, `repeatable_holidays`, `special_holidays`, `subscription_frequencies`, `subscription_numberpatterns`, `subscription`, `serial`, `serialitems`, `subscriptionhistory`, `alert`, `subscriptionroutinglist` and `user_permissions` tables in `installer/data/mysql/kohastructure.sql`, read with the same readers as migration.
- The patron balance as computed by `Koha::Account::balance`, the sum of `amountoutstanding`.

## 4. Parity

`livre` (migration). Evidence includes:

- comparison unit tests in `elzevir-app::koha_verify` for every explanation and field difference (card number, barcode, due time, balance, queue order, patron in history, rule value, calendar title and exception), an extra number, and an anonymized patron;
- a binary test (`crates/elzevir/tests/cli.rs`) in which, after cutover from the synthetic dump, the verifier reports zero unexplained differences and explains the record with an unknown branch. In a directory without cutover, it exits with an error;
- the [cutover rehearsal](koha-cutover.md#5-rehearsal-procedure), which runs verification after cutover. Paulo brings back the report, which contains no personal data.
