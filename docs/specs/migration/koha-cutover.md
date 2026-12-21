# Switching from Koha: from dump to running server (v0)

> Status: v0, task 6.1 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 6, rehearsal of the actual cutover, approved by Paulo on 2026-11-27). Basis: Koha [patrons](koha-patrons.md), [circulation](koha-circulation.md), and [preferences](koha-preferences.md), and [Koha SQL import](../catalog/universal-import.md) (§1.8). Acceptance criterion: **the procedure goes from the dump to a running server without manual steps outside it**.

Through Phase 5, switching from Koha required four commands and two files. The collection came from a MARC export (`export_records.pl`) or a partial dump, because import rejects a full database dump. Patrons and circulation came from `koha-dump` through `migrate-koha`, which had to run twice because checkouts depend on the collection. This command performs the same work in one sequence from the dump written by `koha-dump`.

## 1. Behavior

### The procedure

1. Run three commands in this order:
   1. `elzevir init --data-dir DIR --name NOME` creates the data directory and the first administrator, as for any installation.
   2. `elzevir switch-from-koha --data-dir DIR DUMP` brings everything over from Koha (items 2 to 12).
   3. `elzevir serve --data-dir DIR` starts the server.

   After the switch, use the usual backup command (`elzevir backup create`). [Section 5](#5-rehearsal-procedure) gives the rehearsal procedure with LGPD safeguards.
2. `switch-from-koha` reads `DUMP` the same way as `migrate-koha` (a full database dump, `mysqldump --databases`, with or without gzip) and locks the data directory. If the server is running, the command stops before reading.
3. **Clean directory.** The command rejects a directory whose collection already contains Instances. Its message explains that the switch starts with a new directory to keep Koha data separate from an existing collection. It also rejects a directory with patrons or circulation already migrated by an earlier `migrate-koha`.
4. **Read everything before writing.** The command reads the dump four times, once per reader (preferences, collection, migration, and what stays in Koha, item 11b). Each reader stores only the tables it needs and applies its own limits, so the full dump never has to fit in memory. Writing starts only after all four reads succeed, so a malformed dump cannot leave the directory partially migrated.

### Steps in order

5. **Preferences.** The command converts preferences to `elzevir.toml` as `import-koha-prefs` does. If the directory does not already contain `elzevir.toml`, it writes that file. Otherwise it keeps the library's file and writes `elzevir.koha.toml` beside it for review. Existing files are never overwritten. The command rejects an existing `elzevir.koha.toml`.
6. **Branches, categories, and patrons.** The first part of `migrate-koha` (items 4 to 16 of [patron migration](koha-patrons.md)). Branches are imported before the collection so items can find them by Koha code.
7. **Item types.** Item types used by items and missing from the MARC boundary are created as with `import --create-codes`, using the Koha name (`itemtypes.description`). If a type has no row in `itemtypes`, use its code as the name. The command also creates types used only by circulation rules (item 7a).
7a. **Circulation rules** (task 6.3a). Each `circulation_rules` row becomes an Elzevir rule with the same name (`rule_name`) and value (`rule_value`, preserving empty values and spaces). Koha codes resolve the scope by `branchcode` for branch, `categorycode` for category, and `itemtype` for policy. `NULL` and empty mean "any." The command validates the rule as `circ.set_rules` does ([rules](../circulation/rules.md), item 5). It excludes a rule and reports its `id` and reason when `rule_name` is missing, the type is unknown to Koha 26.05, the type does not use the scope, the value is too long, a monetary value is not decimal, the type disallows an empty value and the value is empty (Koha deletes such a rule), or a code is missing from Elzevir. Rules are imported in one write (`patrons.migrate_koha_rules`) after the item types and before the collection.
7b. **Calendar** (task 6.3b). Koha holidays go into the calendar for the branch matched by `branchcode`, as `circ.change_calendar` writes them ([calendar](../circulation/calendar.md)). They belong to the library. There are no default holidays, and a library starting from scratch has an empty calendar (Paulo, 2026-11-27). For each row:
    - In `repeatable_holidays`, a row with `weekday` closes that weekday (0 is Sunday) even when the row has a day and month. A row without `weekday` closes that day and month each year. Koha: `Koha::Calendar::_init`.
    - In `special_holidays`, a row closes that date, or opens it if `isexception` is true in Perl (anything other than `NULL`, empty, or `0`). Rows with the same branch and date count as one. The date is open if any row is an exception. Koha: `Koha::Calendar::_holidays`, `MAX(isexception)`. Use the first row by `id` with the resulting status.
    - Koha accepts empty titles. Elzevir fills them with the first line of the description, truncated to 50 characters, or `(Koha)` when there is no description. Descriptions over 2,000 characters are truncated. The report counts both cases.

    The following rows are excluded, with the table, `id`, and reason reported:
    - a row without an `id`, without a `branchcode`, or without a weekday or date;
    - a weekday greater than 6;
    - a date that does not exist, such as April 31;
    - a row that repeats a day from an earlier row for the same branch;
    - a branch that Elzevir does not have.

    Past dates also carry over because fines on active overdue checkouts take closed days into account. The calendar is written in batches of up to 5,000 entries (`patrons.migrate_koha_calendar`) after the rules.
7c. **Rules that a preference decides in Koha.** Three preferences say what a rule does or answer when no rule does, and Elzevir has no preference in their place. The switch writes their answer in the rules, in the same write as item 7a:
    - `finesMode`. Koha posts overdue fines only when it is `production`; with `off`, its default, or `test`, the `fine` values of the rules charge nothing. Elzevir charges a fine whenever its rule has a value ([account](../circulation/account.md), section 5), so outside `production` the switch leaves out each `fine` above zero, and the report lists it with its scope, its value and the reason, even with the preference at its default. The other fine rules (`chargeperiod`, `overduefinescap` and the like) come, so that a library that decides to charge later writes only the value. The suspension by days (`finedays`) does not depend on `finesMode` in Koha and comes as it is.
    - `useDaysMode` and `ReservesMaxPickUpDelay`. Koha uses them where the effective rule `daysmode` or `holds_pickup_period` is missing or blank. When the preference differs from Koha's default, the switch writes its value as the rule for any branch, category and item type, unless the dump has that rule with a value, and in each blank rule of the kind. A rule with a value stays as it is. At Koha's default nothing is written, because Elzevir has the same default. The report names each rule made of a preference, and [verification](koha-verification.md) expects it.

    A blank rule matters because Koha takes the one most specific rule, blank or not, and only then asks the preference: a blank rule of a branch hides the value of the general rule.
7d. **When overdue notices go out** (`W3-01`). Each row of `overduerules`, with its `overduerules_transport_types`, becomes the overdue notice rule ([notices](../circulation/notices.md), items 1 to 4) of its branch (blank is any branch) and patron category, in the same write as item 7a:
    - A level comes with its days, e-mail and paper, and whether it restricts the patron. A level without methods of its own takes those of the category's row for any branch, as Koha does. A level without days or without a letter does not come: Koha skips it, its restriction included.
    - Elzevir's overdue notices do not go to the phone. A level Koha sends by SMS or by a phone call comes with the methods left, possibly none, and the report names it.
    - The texts do not come. The report names the letters of each level, because Koha may have one for each branch and category and Elzevir has one text for each level (notices, item 34).
    - A row does not come, and the report gives its `overduerules_id` and the reason, when its category does not ask for overdue notices (`overduenoticerequired`), it has no days for the first notice (Koha skips the row), no level has both days and a letter, it has no category (Koha finds no method for it), its days are zero or do not rise from one level to the next, or its branch or category is not in Elzevir. A scope that already has a rule keeps it.
    - A branch with a row Koha reads does not use the rules of any branch, even when the row sends nothing. When every such row of a branch stays in Koha and there are rules for any branch, the switch gives the branch one rule with a level that does nothing, so that its patrons do not start to get those notices. The report says so.

    **The first day.** A level goes out only on the day a loan is exactly that late (notices, item 10), so a loan already late when the library switches does not get again the levels Koha sent: it goes on from the next one. The only day both could send is the day of the switch, because Koha's own run is in the morning. When a rule comes, the switch records that day's run as done, and Elzevir's first run is the next day's. The report says so.
8. **Collection.** `biblio_metadata` and `items` from the full dump go through the Koha SQL import path (universal import, §1.8). It uses the same table reader, `952` construction, MARCXML stored as the source, and writer. For the switch, the reader skips other tables without retaining values. The size limit is the full-dump limit (8 GiB). The source is `koha-dump`. If Elzevir cannot read a record's MARCXML (malformed XML, multiple records in one value, too many fields, or `999 $c` differing from `biblionumber`), the switch skips that record and its items and continues. Universal import still rejects the entire file in this case. An importer can fix and resubmit a file, while the switch lets the library proceed with valid production records.

    The standalone authority rows of `auth_header` become independent authority records before the catalog, and the catalog's fields link to them by `$9` ([authority merge](../catalog/authority-merge.md), items 36 to 46, task 9.4c5). Verification still counts them without retaining their column values.

8a. **Names of locations and collections** (`W3-01`). The Items bring the codes of their shelving locations and collections, and each code becomes a place of its branch ([complete BIBFRAME](../catalog/complete-bibframe.md), item 23b) with the code as its name. After the Items and the serial subscriptions, the switch gives each place the name Koha has for it: `authorised_values.lib` of the categories `LOC` and `CCODE` (`catalog.name_koha_places`).
    - Only a place still named by its code takes the name, so a name the library wrote stays. Where another place of the branch has the name, the place takes "name (code)", as [code tables](../catalog/code-tables.md) does.
    - A value that no Item and no subscription uses does not come, because in Elzevir a place belongs to a branch and Koha does not say to which. The report counts them.
    - A value without a name, or with a code over 64 or a name over 256 characters, leaves the code as the name, and the report counts it.
    - The OPAC's own description (`lib_opac`) does not come: Elzevir shows one name everywhere.
9. **Circulation.** The rest of `migrate-koha` covers checkouts, holds, accounts, and history, which can now find their items and Instances.
9a. **Digital files.** After the covers, the public uploaded files that records link to through `opac-retrieve-file.pl` become published deposits ([deposit](../repository/deposit.md), item 28). Their bytes come from `--koha-uploads DIR`, Koha's `upload_path` as `koha-dump --uploaded_files` archives it, and for temporary uploads from `--koha-temporary-uploads DIR`, Koha's temporary directory as `koha-dump --uploaded_temp_files` archives it. The report counts deposits, files and bytes, and the uploads left out by reason, without names or record values.
9b. **Saved searches.** After the catalog, each row of `search_filters` the staff interface showed becomes a saved search, its query and limits read as Koha's search addresses are ([advanced search](../catalog/advanced-search.md), item 57). The report names, by key and name, the filters left out (shown only in the OPAC, shown nowhere, without a name, unreadable, too long) and those whose name is already saved, which a second run finds again.
9c. **Acquisitions** (task 11.7 of doc 03). After the serials, in this order: currencies, vendors with their contacts and contracts, budgets and funds, baskets and basket groups, suggestions, order lines, claims of late lines, and invoices with their adjustments and receipts. Each table and its report are in its own specification ([budgets](../acquisitions/budgets.md), [vendors](../acquisitions/vendors.md), [suggestions](../acquisitions/suggestions.md), [orders](../acquisitions/orders.md), [receiving](../acquisitions/receiving.md), [late orders](../acquisitions/late-orders.md)); a step that needs an earlier one finds its rows by Koha number in `koha_keys`.
9d. **Notice texts** (task 11.7). After the acquisitions, the switch reads the `letter` rows that have an Elzevir notice ([notices](../circulation/notices.md), item 34) and keeps the library's wording where Elzevir can say the same thing:
    1. **Which rows.** For each notice, the row of its Koha module and code with an empty `branchcode`, `message_transport_type` `email` and `lang` `default`: `ACCEPTED`, `REJECTED`, `ORDERED` and `AVAILABLE` of `suggestions` become the four decisions on a suggestion, `ACQORDER` of `orderacquisition` the basket's order, and `ACQCLAIM` of `claimacquisition` the claim of late lines. Rows for a branch, another transport or another language, and the letters Elzevir has no notice for (`NEW_SUGGESTION`, `TO_PROCESS`, `NOTIFY_MANAGER`, `ACQ_NOTIF_ON_RECEIV`), are only counted. Elzevir keeps one text per notice for the whole library (notices, item 34).
    2. **Placeholders.** Both of Koha's syntaxes are read, `<<table.column>>` and Template Toolkit's `[% object.field %]` (spaces inside the brackets do not matter). For a suggestion, the patron's first name and surname together, separated only by spaces, become `{name}`; the branch name `{library}`; the suggestion's title, author and reason `{title}`, `{author}` and `{reason}`. For the order and the claim, the vendor's name becomes `{vendor}`, the contact's name `{contact}`, the basket's name `{basket}` (order only), and the whole `<order>...</order>` block, whatever it holds, `{lines}`, which Elzevir writes in its own line format (orders, item 8; late orders, item 12). The title becomes the subject and the content the body; line breaks are kept.
    3. **Brought or left out.** A row is brought only when its translation keeps nothing of Koha's markup: no other placeholder, no Template Toolkit directive, no `<order>` outside its block, no brace that does not open one of that notice's placeholders, not marked as HTML (`is_html`), a one-line subject of up to 200 characters and a body of up to 8,000 (notices, item 36). Every other row is left out, and the report names its module and code with the reason, and for a placeholder without a counterpart the placeholder itself (`[% branch.branchemail %]`), never a value. Koha's samples need no rule of their own: each has a placeholder without a counterpart (`[% branch.branchemail %]`, the vendor's address or phone), so a library that never edited them keeps Elzevir's own text. A notice that already has library text in Elzevir keeps it and is reported, so a second run changes nothing.
    4. The texts are written in one write (`circ.migrate_koha_notice_texts`) with administration's notice permission, as the "Notices" screen saves them (`circ.set_notice_text`), and the audit names the switch.
10. **Index.** The command builds the full search index before it exits so the first `serve` does not start with a reindex.
11. **Report.** Like `migrate-koha` reports, it contains no personal data. It lists each step's elapsed time and counts (preferences, circulation rules, calendar entries, records read and written, items, rejections by Koha number, patrons, checkouts, holds, accounts, history, index documents), followed by the reports for steps 6 and 9 as written by `migrate-koha`.
11a. **What will have no effect** (`W1-3` of the evolution roadmap). The report gives the preferences in the three lists of [preferences](koha-preferences.md), items 10 to 12, and the circulation rules of item 7a in the same three lists, rule by rule, with each rule's Koha `id`, `rule_name`, scope codes and value:
    - **applied**: a rule of a kind that decides, or the note ([rules](../circulation/rules.md), items 16 to 19);
    - **stored without effect**: a rule of a kind marked "stored, no effect yet", with the item that gives it an effect, or of a kind of a module this version does not have, which the rules screen hides; the migration keeps both values (rules, item 18);
    - **not brought**: a rule item 7a leaves out, with its reason.

    Right after the rules are written, the switch records the three lists in the audit log as one entry of kind `koha.switch_reported`, which changes nothing else. Preference values stay out of it, as in the printed report; rule values are in it. A later failure (item 12) leaves the entry in place, so the lists of what was written can still be read. **Administration > Switch from Koha** (`/equipe/admin/troca-koha`, administration permission) shows the latest entry: when the switch ran and that it ran from the command line, the three counts, and one list at a time, 50 lines to a page, with the total, sorted as printed (preferences by name, then rules by Koha `id`). Without an entry the page says that no switch from Koha was recorded in this library. A second switch on the same directory is refused before reading (item 3), so the entry is the one of the switch that wrote the directory.

    The card of `W1-3` asks for the report to be kept "with the import batch, like the other reports of the switch", on a "switch screen". Neither exists: the switch prints its reports and keeps none, and no screen shows it. The audit entry and the page above are the choice made for this item (no new table); a table of its own and the version for the library's management, said before the switch, come with `W1-8a` and `W3-01`.
11b. **What stays in Koha** (`W3-01`). The report ends with everything in the dump that none of the steps brings, group by group, with counts and the names of settings only: [What stays in Koha](koha-left-behind.md).
12. **Write failure.** Each step writes in batches, as the underlying commands do. A writer failure (for instance, a full disk) stops the procedure and names the step. Completed writes remain. The directory is no longer clean, so restart the rehearsal in a fresh directory.

## 2. Edge cases

1. A dump without `biblio_metadata`, `borrowers`, or `systempreferences` is rejected during reading, before writing any data or `elzevir.toml` (item 4).
2. An item at a branch missing from `branches` causes the record to be rejected, as with import. The report identifies it by `biblionumber` and reports the excluded checkouts and holds with their Koha numbers.
3. A record without items is imported, as with universal import.
4. For a record with unreadable MARCXML (item 8), the report counts it among the rejections and gives its `biblionumber`, reason, and each item's `itemnumber`, without including record values. It reports the excluded checkouts and holds for those items by Koha number. In the oracle catalog, 10 records had `<subfield code=" ">`, which the reader now accepts as Koha does. Anything still unreadable falls into this case. Tested on the oracle on 2026-11-27 with a dump copy from which the `</record>` of record 16 was deliberately removed. The switch wrote the other 18,918 records and 30,032 items and listed record 16 with items 17 and 18. `verify-koha` explained all three, with zero unexplained differences. The oracle database was left intact.

5. A row of `overduerules` without days for the first notice, which Koha skips, still lends its methods to the rule of any branch when that rule is applied at its branch (seen on the oracle). The switch leaves the whole row out, so that branch uses the methods of the rule for any branch.
6. A switch that passes midnight, or a dump of an earlier day, gives to Koha the day the switch ran. If Koha did not run its notices on that day, the levels of that day alone are not sent.
7. A level names a letter that the library deleted. Koha sends nothing by it. The switch does not read the letters of that module, so the level comes.

## 3. Koha sources

- `misc/cronjobs/overdue_notices.pl`, `C4::Overdues::GetOverdueMessageTransportTypes` and `tools/overduerules.pl` (item 7d).
- `C4::Circulation::_CalculateAndUpdateFine` and `misc/cronjobs/fines.pl` (`finesMode`), `Koha::CirculationRules::get_effective_daysmode` (`useDaysMode`), `Koha::Hold::set_waiting` (`ReservesMaxPickUpDelay`), `C4::Circulation::_calculate_new_debar_dt` (`finedays`, which does not read `finesMode`).
- `Koha::CirculationRules::set_rule` (validation of each rule), `Koha::Calendar::_init` and `_holidays` (how Koha reads the calendar).
- `C4::Letters::GetPreparedLetter` and `_parseletter` (`<<table.column>>`, Template Toolkit and the `<order>` block), `installer/data/mysql/en/mandatory/sample_notices.yml`.
- `debian/scripts/koha-dump` (dump format) and the `biblio_metadata`, `items`, `itemtypes`, `circulation_rules`, `overduerules`, `overduerules_transport_types`, `repeatable_holidays`, `special_holidays` and `letter` tables in `installer/data/mysql/kohastructure.sql`.
- The rest comes from the migration and import specifications linked above.

## 4. Parity

`livre` (migration). Evidence includes:

- unit tests for reading the collection and item types from the full dump (`elzevir-app`);
- a binary test with a synthetic dump in `koha-dump` format, with fictitious patrons, a collection, a checkout, and preferences. It checks the report, `elzevir.toml`, rejection of the directory on the second run, and that search finds the record (`crates/elzevir/tests/cli.rs`);
- a binary test of item 11a with fictional preferences and rules that fill the three lists, including a value a field refuses, a name Koha 26.05 does not have and a rule of a hidden kind with a value, and a second switch that leaves the recorded entry as it was; a web test of the page (`crates/elzevir/tests/koha_switch_page.rs`);
- the three preferences of item 7c, recorded on the oracle on 2026-12-21 by `tools/koha-parity/rules_by_preference.pl` (36 cases in `crates/elzevir-app/tests/data/koha-rules-by-preference-oracle.tsv`): the rules the switch writes answer as Koha does with the preference, missing, blank and set (`crates/elzevir-app/src/koha_migration/rules.rs`);
- the overdue notice rules of item 7d, recorded on the oracle on 2026-12-21 by `tools/koha-parity/overdue_triggers.pl`, which runs Koha's `overdue_notices.pl -t` over 24 fictional patrons on 16 days (`crates/elzevir-store/tests/data/koha-overdue-triggers-oracle.tsv`): the rules the switch writes send the same levels by the same methods to the same patrons on the same days, and restrict the same ones, except the SMS and edge case 5 (`crates/elzevir-store/tests/koha_overdue_rules.rs`);
- the [section 5](#5-rehearsal-procedure) rehearsal with the Castro Alves copy. Paulo brings the report, which has no personal data, to the project.

## 5. Rehearsal procedure

Run the rehearsal on Paulo's machine or the oracle VM. The dump contains real patron data, so keep it out of the cloud (LGPD).

1. Generate the production dump with `koha-dump`, copy it to the rehearsal machine, and store it nowhere else.
2. Run `elzevir init` in a fresh directory, then `elzevir switch-from-koha` and `elzevir verify-koha` with the same dump ([verification](koha-verification.md)). Keep both reports, which contain no personal data.
3. Start `elzevir serve` and check the circulation desk and the OPAC (tasks 6.3 and 6.4).
4. Delete the directory and dump at the end of the rehearsal.

## 6. Deviations

- Only this command imports the collection from a full dump. Universal import rejects a full backup. The import screen continues to accept partial dumps only because it passes the dump through the browser and stores it in a batch.
