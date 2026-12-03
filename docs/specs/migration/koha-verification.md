# Verifying Koha migration (v0)

> Status: v0, task 6.2 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 6, approved by Paulo on 2026-11-27). Items 1 to 12 in 6.2a (branches, categories, patrons, records, and items, PR #277). Items 13 to 17 in 6.2b (checkouts, holds, accounts, and history, PR #278). Item 18 in 6.3a (circulation rules). Item 19 in 6.3b (calendar). Basis: Koha [cutover](koha-cutover.md), [patrons](koha-patrons.md), and [circulation](koha-circulation.md). Acceptance criterion: **zero unexplained differences and no personal data in the report**.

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

## 2. Edge cases

1. A dump without `borrowers` or `biblio_metadata` is rejected, as with cutover.
2. In a directory where cutover has never run, each number from the dump becomes an unexplained difference and the command exits with an error.
3. If two items in the dump have the same barcode, the imported item is compared and the other is excluded with an explanation.
4. Run the verifier immediately after cutover. A checkout, hold, or payment recorded in Elzevir afterward appears as an unexplained difference because it is absent from the dump.

## 3. Koha sources

- The `branches`, `categories`, `borrowers`, `biblio_metadata`, `items`, `issues`, `reserves`, `accountlines`, `old_issues`, `circulation_rules`, `repeatable_holidays`, and `special_holidays` tables in `installer/data/mysql/kohastructure.sql`, read with the same readers as migration.
- The patron balance as computed by `Koha::Account::balance`, the sum of `amountoutstanding`.

## 4. Parity

`livre` (migration). Evidence includes:

- comparison unit tests in `elzevir-app::koha_verify` for every explanation and field difference (card number, barcode, due time, balance, queue order, patron in history, rule value, calendar title and exception), an extra number, and an anonymized patron;
- a binary test (`crates/elzevir/tests/cli.rs`) in which, after cutover from the synthetic dump, the verifier reports zero unexplained differences and explains the record with an unknown branch. In a directory without cutover, it exits with an error;
- the [cutover rehearsal](koha-cutover.md#5-rehearsal-procedure), which runs verification after cutover. Paulo brings back the report, which contains no personal data.
