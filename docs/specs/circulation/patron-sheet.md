# Patron import from a Koha spreadsheet (v0)

> Status: v0, task 8.4 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 8, approved by Paulo on 2026-12-04; gap inventory item A12 of the [cutover gaps](../migration/gaps.md)). Based on: [patrons](patrons.md), [patron attributes](patron-attributes.md), [guarantors](guarantors.md), [LGPD](lgpd.md), and Koha's `Koha::Patrons::Import`, `tools/import_borrowers.pl` and `misc/import_patrons.pl`.

A library that keeps its patrons in a spreadsheet, or that exported them from Koha, loads them as Koha does: a CSV whose header names Koha's `borrowers` columns, one patron per line. Lines that match a patron add nothing, or replace the columns the file has. The report says what each line did, by its number. This is a different tool from the [mapped import by source](patron-import.md), which maps any table column by column: this one reads Koha's own file.

Task 8.4 is delivered in three parts:

- **8.4a**: reading the file, the rules of each line, the write with a preview, the command line and the report (items 1 to 14).
- **8.4b**: the staff page to send the file, see the preview and confirm it (item 15).
- **8.4c**: the proof on the oracle: the same file gives the same counts and refusals as Koha's import (item 16, section 5).

## 1. Behavior

### The file (8.4a)

1. **Format.** CSV separated by commas, in UTF-8, with or without a byte order mark, as Koha's `Text::CSV` reads it. The first line is the header: each cell names a column, with spaces removed (Koha: `prepare_columns`). At most 10,000 patrons and 8 MiB per file. A header column the Elzevir does not know is ignored, as in Koha.
2. **Columns read.** The Elzevir reads these of Koha's `borrowers` columns, and the three Koha adds:
   - `cardnumber`, `surname`, `firstname`, `preferred_name`, `dateofbirth`, `email`, `emailpro` (the second e-mail), `phone` (or `mobile`, `phonepro`), `smsalertnumber` (the mobile number, completed with the library's country and area code, [message preferences](message-preferences.md), item 13);
   - `streettype`, `address`, `streetnumber`, `address2`, `city`, `state`, `zipcode`, `country`, joined into the address as the switch joins them;
   - `branchcode` and `categorycode`, by the code the switch kept for them, or else by the branch's or category's name;
   - `dateenrolled`, `dateexpiry`, `borrowernotes` (the staff note), `privacy` (0 keeps the reading history), `autorenew_checkouts`, `password` (the OPAC password);
   - `contactname`, `contactfirstname`, `relationship` (the guarantor outside the library), and `privacy_guarantor_checkouts` and `privacy_guarantor_fines` ([guarantors](guarantors.md), item 13);
   - `debarred` and `debarredcomment` (a restriction until that day);
   - `patron_attributes`: the additional fields, as `CODE:value` pairs separated by commas, quoted as one cell, by the field's Koha code or else its name ([patron attributes](patron-attributes.md));
   - `guarantor_id` and `guarantor_relationship`: a guarantor, by the Koha number the switch kept, or else by the Elzevir's patron number;
   - `cpf` and `external_id`, which are the Elzevir's own: the ID number and the external identifier ([patrons](patrons.md), items 4 and 47). A pair of `patron_attributes` whose code is the type the switch read the external identifiers from ([patron attributes](patron-attributes.md), item 17a) fills `external_id` too, so the file Koha exports still works.

   The report counts the other Koha columns that came filled, which the Elzevir does not keep, as the switch does.
3. **Defaults.** A default per column (`--default COLUMN=VALUE`) fills an empty cell, and a column missing from a short or long line (Koha: `defaults`).
4. **Dates** are `YYYY-MM-DD` or `DD/MM/YYYY`, zero padded, with any time after them left out: `5/3/2001` is a bad date, as the oracle showed (Koha: `format_dates` through `dt_from_string`, which takes ISO and the library's date format, each with two digits for the day and month and four for the year).

### Each line (8.4a)

5. **Refused lines.** A line is refused, with Koha's key, and nothing of it is written, when:
   - the line does not parse as CSV (`badparse`). Koha reads the file one physical line at a time, so the Elzevir does too: a bad quote refuses its own line, the others are read, and a line keeps its number in the file, blank lines counted. A file that is not UTF-8 text, or whose header does not parse, is not read at all;
   - the surname is missing (`missing_criticals surname`);
   - the branch is missing or unknown (`branchcode`), or the category (`categorycode`);
   - a date does not read (`bad_date`, with the column);
   - the account that imports does not see the patrons of the line's branch, or the patron the line matches (`other_branch`; [staff profiles](../operations/staff-profiles.md), item 42c);
   - the card number is missing, or another patron has it (`invalid_cardnumber`). Koha accepts a line without a card number; the Elzevir requires one (deviation);
   - a value breaks a rule of the patron record: too long, an e-mail without `@`, an invalid CPF (`invalid_field`, with the field). Koha keeps such values; the Elzevir refuses the line, since the staff can fix the file (deviation);
   - an additional field is unknown, not in its list, outside the format of its field (`patron_attribute_invalid_value`, [patron attributes](patron-attributes.md), item 22), repeated where it may not be, or unique and held by another patron (Koha: `patron_attribute_invalid_type`, `patron_attribute_non_repeatable`, `patron_attribute_unique_id_constraint`).
6. **Matching.** The match point is required: `cardnumber`, `external_id` (or the Koha code it came from), or the Koha code or name of a unique additional field (Koha: `--matchpoint`). Koha's `userid` is not a match point: the Elzevir's patrons sign in with their card number.
7. **A line that matches** a patron, without `--overwrite`, writes nothing and counts as already there (Koha: `already_in_db`). With `--overwrite`, each column the file has (or has a default) replaces the patron's value, and the others stay (Koha: the columns of `%csvkeycol` and `$defaults`). Columns named with `--preserve-field` keep the patron's value. The password changes only with `--overwrite-passwords`. The additional fields of the file replace the patron's, or with `--preserve-extended-attributes` replace only the fields the file names (Koha: `merge_and_replace_with`). Koha without that option deletes every value the patron had; the Elzevir keeps the value of a field of another category than the patron's, which only "Erase" on the form deletes ([patron attributes](patron-attributes.md), items 11 and 11a) (deviation).
8. **A new patron** is enrolled on `dateenrolled`, or today. Without `dateexpiry`, the category gives the expiry.
9. **The expiry.** `--update-expiration` sets the expiry from the category, counted from the line's `dateenrolled`, or today when the line has none (a matched patron keeps their own enrolment, as in Koha, which sets `dateenrolled` to today before the expiry and restores it after), from today with `--expiration-from-today`, or for a patron that matched from their current expiry with `--expiration-from-existing` (Koha: `update_dateexpiry`). The last two exclude each other.
10. **The restriction.** A `debarred` date in the future adds a restriction until that day, unless the patron already has one until that day.
11. **The guarantor.** A `guarantor_id` links the patron to that guarantor with the relationship, or changes the relationship of the link they have, as Koha does, under the rules of [guarantors](guarantors.md), item 4: a link those rules refuse is counted and left out, and the patron still comes. `contactname` names the guarantor outside the library, where the category allows guarantors.
12. **Order.** Lines are written in order, each on its own: a refused line does not stop the others, as in Koha. A guarantor in a later line of the same file is not found by an earlier one.

### Preview, report and audit (8.4a)

13. **Preview.** Without `--confirm` the command reads and checks every line against the store, reports, and writes nothing (Koha: dry run). With `--confirm` it writes, through the writer, as `patrons.import_sheet` with the patrons permission.
14. **Report.** The totals as Koha gives them: imported, overwritten, already there, invalid; then each refused or partial line by its number with Koha's key and the column, never a value from the file. The audit log keeps the actor and the number of lines, not the patrons: they are in the patron records, each with their own history.
14a. **History.** Each patron the import enrolled or changed has a line in their History ("Enrolled or changed from a spreadsheet"), with who imported and when. A line left as it was, a refused line, and a preview leave none.

### The staff page (8.4b)

15. `GET /equipe/leitores/planilha` shows the form to staff with the Patrons permission; the tool sits among the staff tools beside the patron import. The form takes the file and the options of item 5: matchpoint (`cardnumber` or an attribute code), defaults as `COLUMN=VALUE` lines, overwrite, overwrite passwords, preserve fields, the columns to keep and the expiry update. `POST` to the same path sends the form as `multipart/form-data` (at most the file limit plus 64 KiB; each text field at most 16 KiB) with the session's CSRF token. **Preview** (`confirm=0`) runs the import and rolls it back (item 13), so nothing is written; it drops the `password` column before it reaches the writer, because only an import keeps passwords. **Import** (`confirm=1`) sends the same file again, hashes each password with Argon2id and writes. Both show the totals (imported, overwritten, already there, refused, restrictions written), the refused lines by number with Koha's key and column, the guarantors left unlinked, and the columns not kept with their counts; never a value of the file (item 14). The page shows the chosen options again. A file that is not a readable sheet answers 422 with a message; without the Patrons permission the answer is 403, and a wrong CSRF token is 403.

### The proof (8.4c)

16. **The proof.** `tools/koha-parity/patron_sheet.pl` runs Koha's `import_patrons` (as `misc/import_patrons.pl --confirm` calls it) one line at a time, in order, on the oracle, and prints the report in the shape of `elzevir import-patron-sheet`; one line at a time is the only way to know the line of an error, since Koha gives most without one. `tools/koha-parity/patron-sheet-setup.sql` adds a category that may be a guarantee and two fictional patrons; the three sheets `patron-sheet-a.csv`, `-b.csv` and `-c.csv` cover every key of item 5, a matched line, a line repeated in the file, a short line, a restriction, guarantors (linked, of a category the rules refuse, unknown), an overwrite with a preserved column and the expiry updated, and a match by a unique additional field. The record of the run is in section 5.

## 2. Edge cases

1. A header with spaces in a column name, or a byte order mark: read.
2. A line with fewer or more cells than the header: the columns it has are read by position of the header, and the defaults fill the rest (Koha's `MJR` recovery).
3. A line whose card number matches another patron when the match point is an additional field: refused, `invalid_cardnumber`.
4. A matched patron with `--overwrite` and an empty cell: the default fills it, or the patron's value stays.
5. The same card number twice in one file: the second line matches the patron the first added.
6. `--expiration-from-today` with `--expiration-from-existing`: refused before reading.
7. A `patron_attributes` cell with typographic quotes: read as straight quotes (Koha: `generate_patron_attributes`).
8. A guarantor who is the patron, or a guarantor of a guarantee: the link is counted and left out.
9. An empty file, or only the header: nothing to do, all totals zero.
10. A blank line is skipped, though it keeps its place in the numbering. Koha, by its source, parses it as one empty cell and counts it invalid for the missing surname; the Elzevir does not, since the blank rows at the end of a spreadsheet are not patrons (deviation).
11. A quoted cell that spans two physical lines: each half is refused as `badparse`, as in Koha.

## 3. Origin in Koha

- `Koha::Patrons::Import::import_patrons`, `prepare_columns`, `generate_patron_attributes`, `check_branch_code`, `check_borrower_category`, `format_dates`.
- `misc/import_patrons.pl` (options) and `tools/import_borrowers.pl` (staff page).
- `Koha::Policy::Patrons::Cardnumber::is_valid`.

## 4. Out of scope

- The welcome e-mail of new patrons (`--email-new`): the Elzevir has no `WELCOME` notice yet.
- Koha's patron lists (`createpatronlist`).
- Koha's `userid`, `auth_method`, `lang`, `sort1` and `sort2`, and the alternate contact, which the Elzevir does not keep.

## 5. Proof on the oracle (8.4c)

On 2026-12-05 the oracle's database was backed up and `tools/koha-parity/patron-sheet-setup.sql` applied. The copy was dumped and switched to the Elzevir, and the three sheets ran on both, with `--confirm`: sheet A with `--matchpoint cardnumber`, sheet B with `--overwrite --preserve-field email --update-expiration`, and sheet C with `--matchpoint CPF --overwrite`. The backup was restored and the files deleted.

- **Sheet B** (4 lines) and **sheet C** (2 lines): the same totals and refusals.
- **Sheet A** (19 lines): the same outcome on 17 lines and the same keys on each refused line (`missing_criticals` for surname, branch and category, `bad_date` twice, `invalid_cardnumber`, `patron_attribute_invalid_type`, `patron_attribute_unique_id_constraint`, `badparse`; Koha adds the empty branch and category to the line that does not parse). The same patrons already there (2), the same restriction (1) and the same guarantor left out for an unknown number. The two other lines differ by the deviations of item 5: a line without a card number, which Koha imports with a generated one (`autoMemberNum`) and the Elzevir refuses (`invalid_cardnumber`), and an e-mail without `@`, which Koha keeps and the Elzevir refuses (`invalid_field email`). One guarantor link differs by item 11: a guarantee of a category that may not be one, which Koha's import links without its rules and the Elzevir leaves out.
- **The patrons after the three sheets**: the same 10 fictional patrons with the same surname, first name, e-mail and expiry, and the eleventh only in Koha, by the e-mail deviation.

The first run found two differences, fixed before the run above: a date without zero padding (`5/3/2001`), which the Elzevir read and Koha refuses, and the expiry of a matched patron with `--update-expiration`, which the Elzevir counted from the patron's enrolment and Koha counts from the line's, or today. It also found that a line that does not parse refused the whole file; Koha refuses that line alone, and so does the Elzevir now (item 5).
