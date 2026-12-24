# What is proven about call numbers

> CN-19 of the [roadmap](../../architecture/call-number-roadmap.md), part 1. It says, for each
> system, author table and language, what was checked, against which source, and by whom. Read it
> before writing that Elzevir "supports" a method, and change it when a proof is added.

**Reviewer of every line: none.** No cataloger has reviewed these results (Paulo knows none, and
asked that the doubts be written down). What a rule rests on is in the
[open cases](call-number-open-cases.md). The kinds of proof are never mixed:

- **Parser:** the text is read and written as the specification says, with invented data.
- **Published example:** an example printed in the source gives the number printed beside it.
- **Journey:** the same result on the running server, or in a browser by keyboard.
- **Person:** somebody who catalogs checked it with real books. Nothing here has it.

## Classification systems

Elzevir reads the number the record has. It never derives, corrects or translates a class, so
no edition of a schedule is part of it, and none is claimed.

| System | What is claimed | Fixture and expected result | Parser | Published example | Journey |
| --- | --- | --- | --- | --- | --- |
| Dewey (DDC, CDD) | The recorded number, with its zeroes and points | `028.5`, `869.3`, kept as they are | `matrix::every_system_takes_every_notation` | Not needed: nothing is calculated | `catalog_settings_page` |
| UDC (CDU) | The same, with its signs | `821.134.3(81)-31`, kept | the same test | Not needed | None on the running server |
| Library of Congress (LCC) | The same; the point before the first Cutter only | `QA76.73 .C66`, `TX749.5.B43 C66` | the same test and `lc::the_first_cutter_takes_the_point_and_the_second_does_not` | Sheet G 63 | `catalog_settings_page/lc.rs` |
| A system of the library | The same, chosen by the code recorded in the Work | `B869.3` with the code `local-cdb` | the same test | The library's own policy | None on the running server |

The order on the shelf is another claim, with its own sources, examples and doubts in
[shelf order](shelf-order.md). No librarian approved it either.

## Author notations

| Notation | What is claimed | Fixture and expected result | Parser | Published example | Journey |
| --- | --- | --- | --- | --- | --- |
| Cutter-Sanborn, from the library's file | The row that is equal or comes before, with its number whole | Invented rows: `Assi 848` gives `A848d` | `call_number` (`elzevir-domain`) and the matrix | **Missing.** The table is not ours to copy; it needs numbers checked in the library's own book (CN-05) | `catalog_settings_page/managed_tables.rs` |
| PHA, three digits | The same row, refused when it has more than three digits | `A848d` | `pha_shortens_only_the_matched_number` and the matrix | **Missing**, as above | None of its own |
| PHA, two digits | The first two digits of the same row | `848` gives `A84d`, `007` gives `A00d` | the same | **Missing.** The habit of two digits is local: no source prints a table of it | Only the choice kept on the settings page (`catalog_settings_page.rs`) |
| A table of the library | The same reading, by its own section | `@table local-children` | `profile_selects_an_independent_author_table` | The library's own policy | `catalog_settings_page/managed_tables.rs` |
| Library of Congress Cutter | Two figures by sheet G 63 (July 2013); what the sheet leaves out is said in the preview | Every example of the sheet that follows its own table | `lc_cutter` (`elzevir-domain`) | **Done:** the sheet's examples. `S29` of the sheet differs from our `S28`, as section 33 tells | `catalog_settings_page/lc.rs` |
| First three letters | Three letters of the entry | `ASS` | the matrix | None found: a widespread practice (case 24) | `catalog_settings_page/audit.rs` |
| Entry by the title | The table's row for the title, without a title mark | `Do 729` gives `D729` | the matrix | [Case 10](call-number-open-cases.md#titles) has sources | None of its own |
| No notation | The class alone | `028.5` | the matrix | Not needed | None of its own |

## Languages

| What | Claimed for | Proof |
| --- | --- | --- |
| Initial article left out of the title | Portuguese, English, Spanish, French and German; no other language | `matrix::the_article_of_each_language_is_left_out_of_the_mark`: one title in each, the same word in another language, and no language recorded |
| Letters of a translation | The starting lists in Portuguese and English; any other list is typed | `translation` (`elzevir-app`). Which letters two languages that share an initial take is ours (case 15) |
| Screens and refusals | Portuguese and English | The keys and the glossary terms by `cargo xtask ci`. No native reader reviewed them |
| Names in another alphabet | None: they are refused, with the reason | `numerals_words_accents_and_other_alphabets` and `a_heading_or_title_without_a_usable_letter_says_which_text_and_why` |

## Beside Koha

Koha has no author table, so there is nothing to compare the notations with, and the matrix above
needed no oracle. What is comparable is the key of the search and of the inventory, which is
Koha's for Dewey numbers and stays so ([shelf order](shelf-order.md)).

## What nobody may claim yet

1. That the Cutter-Sanborn and PHA numbers are the ones of the printed tables. The reading rule
   is tested, the numbers are of the file the library brings (CN-05).
2. That the ready profiles suit a kind of library. No library tried them.
3. That a label comes out right on a real spine: no label was printed on paper and put on a book.
4. That a cataloger can do the whole path without help: setting up, cataloging, solving a shared
   number, printing, undoing a batch. That is a validation session (N4).
