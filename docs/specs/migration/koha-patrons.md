# Koha migration, part 1: branches, categories, and patrons (v0)

> Status: v0, task 5.1 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5, approved by Paulo on 2026-11-26). Part a covers reading the dump, branches, categories, patrons, and restrictions. Part b covers OPAC passwords (item 12a). Basis: [patrons](../circulation/patrons.md), [suspension](../circulation/suspension.md), [code tables](../catalog/code-tables.md) (the `koha_codes` boundary table), and [Koha SQL import](../catalog/universal-import.md). Acceptance criterion: **the oracle dump migrates without loss in the fields Elzevir stores, with a report of exclusions**.

A library switching from Koha to Elzevir first imports its collection (MARC or SQL), then brings in its patrons with this command. Koha codes for branches, categories, and patron numbers stay in the boundary tables, so the core remains independent of them.

## 1. Behavior

### The command

1. `elzevir migrate-koha --data-dir DIR DUMP` reads a full Koha 26.05 database dump in the format written by `koha-dump` (`mysqldump --databases`, with or without gzip compression, which is recognized by the first two bytes). It locks the data directory as the other roles do (command line, item 10). If the server is running, the command stops before reading the dump.
2. The only configuration it reads is the time zone from `elzevir.toml` (`[library] time_zone`). "Today" means the current date in that time zone.
3. The command streams the dump using the same closed grammar as SQL import (`CREATE TABLE`, `INSERT`, `DROP`, `LOCK`, `UNLOCK`, `SET NAMES`, comments), plus `CREATE DATABASE` and `USE`, which `--databases` writes, and the session-variable `SET` and `COMMIT` statements MariaDB 11 wraps around each table's rows. It accepts and discards hexadecimal values (`0x…`, `X'…'`), character set introducers (`_binary '…'`), and numbers in exponential notation. It keeps only the columns it uses from `branches`, `categories`, `borrowers`, and `borrower_debarments`, plus `items`, `issues`, `reserves`, `accountlines`, `account_offsets`, and `old_issues` for [part 2](koha-circulation.md). The rest of the database (records, histories, logs) streams through without staying in memory. Limits are 8 GiB per dump, 16 MiB per statement, 1 MiB per retained value, and 1,000,000 rows per table (100,000 for `branches` and `categories`).
4. A dump without `borrowers` is rejected before any writes ("no Koha patrons in this dump"). A grammar or limit error stops processing before writing and reports the byte offset without including any value from the dump.

### Branches

5. Each `branches` row becomes a branch. Use `branchname` as the name and a comma-separated address made from `branchaddress1` through `3`, `branchcity`, `branchstate`, `branchzip`, and `branchcountry`. Bring over `branchphone`, `branchemail`, `branchillemail` when it is one address ([interlibrary loan](../circulation/interlibrary-loan.md), item 99), and `branchurl`. `branchip` becomes the network of the branch ([staff profiles](../operations/staff-profiles.md), item 57), written the way Elzevir writes it; a value that is not an address is left out, and an empty one keeps what the library typed. If a branch already has the code in the boundary table (created by the collection import or `koha-codes`), apply the data to that branch. Otherwise create a branch with the code.

### Categories

6. Each `categories` row becomes a patron category named after `description` (or the code when empty), with a period based on `enrolmentperiod` (months) or `enrolmentperioddate` (date). If both are absent or the number of months is outside 1 to 999, use 12 months and count it in the report. A `noissuescharge` above zero becomes the debt limit of that category at the checkout ([policy choices](../operations/policy-choices.md), item 113).
7. A previously migrated category (its code is in the boundary table) stays as it is. Reuse an Elzevir category of the same name only if no other Koha code has claimed it. Otherwise create a separate category, adding the code in parentheses when the name is taken, then a number if needed. Shorten the description to fit. Store the code in the `koha_keys` boundary table.

### Patrons

8. Each `borrowers` row becomes a patron.

   | Elzevir | Koha |
   |---|---|
   | Card number | `cardnumber` |
   | Family name | `surname`, falling back to `firstname` if empty, in which case the given name is left empty |
   | Given name | `firstname` |
   | Date of birth | `dateofbirth` |
   | Email | `email` |
   | Second email | `emailpro` ([patrons](../circulation/patrons.md), item 75) |
   | Phone | `phone`, falling back to `mobile`, then `phonepro` |
   | Mobile number for messages | `smsalertnumber`, completed with the library's country and area code; one that makes no number is left out and counted ([message preferences](../circulation/message-preferences.md), item 14) |
   | Address | `streettype` and `address`, `streetnumber`, `address2`, `city`, `state`, `zipcode`, `country`, with nonempty parts separated by commas |
   | Branch, category | `branchcode`, `categorycode`, looked up in the boundary table |
   | Enrollment date | `dateenrolled`, or today if empty |
   | Expiry date | `dateexpiry`, or computed from the category if empty (patrons, item 5) |
   | Internal note | `borrowernotes` |
   | Reading history | retained only with `privacy = 0` ("forever", the patron's explicit choice in Koha). `1` (the library default) and `2` (never) become **do not retain** (patrons, §5) |

9. `0000-00-00` and invalid dates are treated as empty.
10. An optional field that violates an Elzevir rule (patrons, item 4, covering length, email without `@`, birth date after enrollment, and expiry before enrollment) is cleared and counted by field in the report. An empty expiry date is derived from the category.
11. A patron is **excluded** if they have no card number, no name, a card number longer than 32 characters, a branch or category absent from the dump, or a card number already held by a different Elzevir patron. The report gives the `borrowernumber` and the reason.
12. Koha has no column for the Brazilian CPF, so it does not carry over.
12a. **OPAC password** (part b). The Koha bcrypt hash (`borrowers.password` starting with `$2`) is brought over as is because the plaintext password is unavailable. An empty password or `!` (locked account) creates a patron with no password. Older hash formats (MD5 from Koha before 3.12) are excluded and counted in the report. Rerunning brings the password over for patrons migrated without one and leaves existing passwords alone. On the first login with that password, the OPAC replaces the hash with Argon2id ([patron account](../opac/patron-account.md), item 4a).
12b. **A password the staff set** ([patron account](../opac/patron-account.md), item 84). With `ForcePasswordResetWhenSetByStaff`, Koha keeps this fact only as a password that expired the day it was made. A `password_expiration_date` up to the day of the switch therefore brings the mark, except in a category where passwords expire by themselves (`password_expiry_days`), where the day says nothing about who set it. Patrons without a password have no mark.
12c. **Who Koha had locked out** (KOH-7). `login_attempts` below zero, or as many failed sign-ins as `FailedLoginAttempts` allows, keep a patron out of Koha's OPAC and out of its staff interface. Such a patron comes without a password, so that the library gives them a new one when they ask, and their staff account comes disabled ([staff profiles](../operations/staff-profiles.md), item 19). The report counts them.
13. The `borrowernumber` of each migrated patron goes into `koha_keys` for checkout migration (5.2). Rerunning skips and counts already migrated patrons, so an interrupted migration can be rerun.

### Restrictions

14. Each `borrower_debarments` row for a migrated patron with an `expiration` that is empty or today or later becomes a restriction. `OVERDUES` becomes an overdue restriction, `SUSPENSION` a suspension, and `NOTICE_FAILURE_SUSPENSION` the restriction of a failed notice ([notices](../circulation/notices.md), item 17e), which the rules made. Every other row is a decision of the staff, or of a Koha process Elzevir has no rule for (`FINES`, and `DISCHARGE`, which is tied to its statement: [discharge](../circulation/discharge.md), items 25 and 25a), and becomes a restriction the staff placed ([suspension](../circulation/suspension.md), items 15 to 18), each on its own, in the order they were created. All of them prevent checkouts until their end or until the staff lift them. `9999-12-31` means "until staff lift it."
14a. **Types.** The types the library made in Koha (`restriction_types` with `is_system` 0) go into the register of types by their `display_text`; a name already there stays as it is. `MANUAL` does not go, although Koha marks it the same way: it is Koha's name for a restriction without a type of its own. A restriction the staff placed keeps the name of its type, also when the type is one of Koha's own, and has none when it was `MANUAL`.
14b. **Comments.** Koha shows the comment of a restriction to the staff and, on its OPAC, to the patron (`patron-restrictions.inc`). So it becomes both the reason and the text for the patron, and nobody reads less than before. A comment longer than 500 characters is cut, and the report counts it. A row without a comment comes without a reason. The account that placed it does not come. Comments of `OVERDUES`, `SUSPENSION` and `NOTICE_FAILURE_SUSPENSION` rows, which Koha writes by itself, do not come.
15. Elzevir keeps one restriction of each rule per patron, so `OVERDUES` rows merge into one, and so do `SUSPENSION` rows and `NOTICE_FAILURE_SUSPENSION` rows. An indefinite restriction takes precedence. Otherwise the latest end date wins (Koha: `UpdateBorrowerDebarmentFlags`). Use the earliest `created` as the creation time, in the library time zone. `created` is a `TIMESTAMP`, which `mysqldump` (as `koha-dump` runs it) writes in UTC after `SET TIME_ZONE='+00:00'`, so it is read as UTC.
15a. **A type that a payment lifts** (KOH-12). With `lift_after_payment`, Koha takes a restriction away when the patron pays what they owe. In Elzevir the staff lift it, and the report counts the patrons with one. [DEV-0072](../../known-deviations.md).
15b. **Restrictions of a mark** (KOH-6, KOH-16). Koha refuses a loan to a patron with a lost card (`lost`) or a wrong address (`gonenoaddress`), and to anyone of a category of type `X`, which only counts use. Elzevir has no such marks. Each patron with one gets a manual restriction without an end, with a text in the library's language that says which mark it is, for the staff to lift when it no longer holds. A patron with two marks gets two. The report counts them by mark. [DEV-0069](../../known-deviations.md).

### Writing and reporting

16. Writes go through the writer in `patrons.migrate_koha` commands of up to 500 patrons, each in its own transaction. The first command also brings in the branches and categories. The whole command is recorded in `audit_log`, as with any patron command (patrons, §6).
17. The command writes the report to standard output in English and **without personal data**. It counts branches and categories created or updated, patrons migrated, already migrated, or rejected (with `borrowernumber` and reason), restrictions, types of restriction added and comments cut, passwords migrated or excluded, and fields cleared by field. For every `borrowers` column that Elzevir does not store (alternate address, contacts, `sex`, `opacnote`, `sort1`, `sort2`, `userid`, and others), it counts how many patrons had a value.
17a. The patrons' and categories' preferences for the notices before and on the due date come by e-mail, and the report counts the patrons and categories with them, the rows by SMS or phone only, and the rows Koha never sends ([due notices](../circulation/due-notices.md), item 16).
17b. The messages of `messages` come with their patrons, and the report counts those that came and those left out ([patron messages](../circulation/patron-messages.md), item 8).
17c. The answer of each patron to the library's privacy policy comes from `patron_consent`, with its day, and the report counts those that came ([privacy policy](../opac/privacy-policy-consent.md), item 13).
18. Koha patrons with staff permissions (`flags`) are imported as patrons. Those who can log in to Koha's staff interface also get a staff account that follows a profile ([staff-profiles.md](../operations/staff-profiles.md), items 16 to 20). The report counts how many had staff permissions.

## 2. Edge cases

19. A dump with two `CREATE TABLE borrowers` statements is rejected for a duplicate declaration, as in SQL import. An `INSERT` without columns before its table's `CREATE TABLE` is rejected for all four tables.
20. A patron with a `categorycode` absent from `categories` is rejected (item 11), even if Elzevir has a category with that name.

## 3. Koha sources

- `installer/data/mysql/kohastructure.sql` (`branches`, `categories`, `borrowers`, and `borrower_debarments` tables) and `debian/scripts/koha-dump`.
- `Koha::Patron::Debarments::UpdateBorrowerDebarmentFlags` (item 15) and `opac-privacy.pl` (`privacy`: 0 forever, 1 default, 2 never).

## 4. Parity

`livre` (migration). Evidence comes from unit tests for reading and mapping the dump (`elzevir-app`), persistence tests (`crates/elzevir-store/tests/koha_migration.rs`), and a binary test using a synthetic dump with fictitious patrons in `koha-dump` format (`crates/elzevir/tests/cli.rs`). To verify against the oracle dump, Paulo runs a script on the VM, keeping patron data there.

## 5. Deviations

- `MANUAL` and `DISCHARGE` become restrictions the staff placed (item 14). Koha's `DISCHARGE` blocks the patron after they return everything; here it comes with the statement that placed it, and leaves by the reversal of that statement ([discharge](../circulation/discharge.md), items 25 and 25a).
- `privacy = 1` (the Koha default, which retains history) becomes "do not retain" because Elzevir keeps history only with consent.
