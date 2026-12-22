# Shelf order of call numbers

> Status: the order contract (roadmap item CN-11) is defined and tested in
> `elzevir-domain::shelf_order`. The preview of a call number uses it to show the neighbors
> on the shelf ([call number](call-number.md), section 22). No list or index uses it.

A call number shown on a label is text. Its place on the shelf is a separate matter: `v. 10`
comes after `v. 2`, `QA9` before `QA76`, `5/6` before `5`. This contract reads a call number
into typed components and says how each compares.

## 1. Which schemes have an order

| Scheme code | Rule | How sure the place is |
| --- | --- | --- |
| `ddc` | Dewey | By the scheme |
| `udc` | UDC | By the scheme |
| `lcc`, `nlm` | Library of Congress; NLM numbers are written the same way | By the scheme |
| Any other | None known: letters, then whole numbers, as written | As written |

1. A call number that does not read by its scheme, such as `82-31` recorded as Dewey, keeps
   a place only **as written**. It comes after every call number of the shelf that was read.
   A screen must not present such a place as certain. The warning about equal call numbers
   does not depend on the order and stays available for every scheme.
2. A blank call number has no place.
3. The caller gives the scheme. It is never guessed from the text. In one list, Dewey, UDC
   and Library of Congress numbers with the same prefix stay in separate groups, in that
   order. A real shelf uses one scheme.

## 2. How it compares

4. **Position by position, and nothing comes before something.** A call number that ends
   comes before one that goes on.
5. **Prefix.** Words before the class (`REF`, `T`, `YR DVD`), and letters written against it
   (`B869.3`), set the collection apart. No prefix comes first, then the prefixes in
   alphabetical order. A collection with no class (`F A848d`) has one word of prefix, then
   the book number.
6. **Dewey.** Exactly three digits, then decimals: `869`, `869.01`, `869.1`, `869.93`. The
   marks where a number may be cut short (`301.45/0973`) do not count.
7. **UDC.** The points that group digits do not count. The signs file in this order:

   | Order | Sign | Example |
   | --- | --- | --- |
   | 1 | `+` | `622.341.1+669.1` |
   | 2 | `/` | `622.341.1/.2` |
   | 3 | the number alone | `622.341.1` |
   | 4 | `:`, then `::` | `622.341.1:338` |
   | 5 | `=` | `622.341.1=30` |
   | 6 | `(0…)`, `(1/9)`, `(=…)` | `622.341.1(430)` |
   | 7 | quotation marks | `622.341.1"18"` |
   | 8 | `*`, then letters | `622.341.1GOE` |
   | 9 | `.00`, `-`, `.0`, `'` | `622.341.1-057.2` |
   | 10 | the next digit | `622.341.11` |

   Auxiliaries written first (`=40`, `(81)`, `"18"`) file before every main number.
8. **Library of Congress.** The class letters alphabetically (`B` before `BX`), then a whole
   number (`QA9` before `QA76`), then its decimals (`QA76.15` before `QA76.2`).
9. **Book number.** Letters alphabetically and digits as decimals, one by one: `A848`,
   `A848d`, `A8481d`, `A85`. Capitals and accents do not count.
   After a Dewey or UDC number, a hyphen or a slash before a letter only separates the
   book number, as in `869.3-A848d`: a profile may choose that separator.
   Letters with a capital, right after a point or a colon that follows a book number, are
   the language of a translation and belong to it: `S544s`, `S544s.E`, `S544s.P`, `S544t`.
   With a number of their own (`A848d.V2`) they are a label, as in item 13.
   A capital `Z` right after the digits marks criticism of the author, which comes after all
   the author's books: `A481c`, `A481z`, `A481Z`, `A481Zs`, `A482`.
10. **Volume, tome, part, issue, copy and edition** compare as whole numbers. The labels
    read are the usual Portuguese and English ones: `v.`, `vol.`, `t.`, `tomo`, `pt.`,
    `n.`, `fasc.`, `ex.`, `e.`, `c.`, `ed.`. A Roman numeral after a label counts up to 89. `C`, `D` and
    `M` are not read as numerals, since they also name volumes. A range (`v. 1-2`) comes
    after its first volume alone.
11. **Year.** Four digits. A letter written against it (`1999b`) comes after the year and
    after what follows the year alone, such as its supplement.
12. **Different components in the same place.** One call number lacks what the other has, so
    it comes first. From first to last: a bare number, copy, issue, part, volume, tome, year,
    edition, language (`=690`), any other word. So a book with no edition comes
    before `2. ed.`, and all of the first edition stays together.
13. **`V2` and the like** may be a volume or a book number. A point or a small letter makes
    it a volume. So does an earlier book number, except in the Library of Congress
    classification, where a second Cutter is usual.
14. **Ties.** When every component is equal, the text decides, with its capitals, zeroes and
    punctuation. Only the same text, but for spaces, ties. Those Items share a call number,
    and the caller orders them by Item identifier.

The order is total and does not depend on the order the Items came in, so rebuilding a shelf
gives the same shelf.

## 3. Sources

No librarian has approved these examples. They come from published rules, read on 2026-12-22.

| Rule | Source |
| --- | --- |
| UDC signs (7) | Marcelo Nair dos Santos, [`Classificação Decimal Universal`, UFES, 2009](https://biblioteconomia.ufes.br/sites/biblioteconomia.ufes.br/files/field/anexo/3_0_CDU.pdf), section 2.7. It says the filing order, unlike the citation order, is standard and compulsory. Its table is a test, whole |
| UDC shelf (7, 9, 10) | [University of the Azores, `Como localizar livros na estante`](https://bam.uac.pt/wp-content/uploads/2024/02/como_localizar_livros_na_estante_2018_0.pdf). Its shelf `5/6`, `5.01`, `51`, `51`, `511` is a test |
| Library of Congress (8, 9, 12) | [Yale, shelflist order](https://web.library.yale.edu/book/export/html/820); [New York Law School, shelving rules](https://libguides.nyls.edu/callnoloc/shelvingrules). Their examples are tests |
| Dewey, volume, copy, nothing before something (4, 6, 10) | [Vanderbilt, classification systems](https://researchguides.library.vanderbilt.edu/library_student_assistant_training/lc) |

**Not settled by a source, decided here:**

- The order of different components in the same place (12) extends "nothing before
  something". The New York Law School list, with `plates` after the volumes, agrees.
- `-` and `.00` in the UDC: UFES files `.00` first and the Azores guide `-0` first. Elzevir
  follows UFES, the only one of the two that presents its table as the standard order.
- A prefix such as `B869.3` for Brazilian literature files after all the unprefixed numbers,
  as Koha's key does. A library may shelve it inside 869. This needs a review.

## 4. What it does not change

- **Koha's sort key stays in the search.** The sort by call number uses Koha's Dewey key for
  every scheme ([inventory](inventory.md), item 9). That key drops the signs of the UDC and
  compares volumes as text, so `v. 10` comes before `v. 2`. Changing what a saved sort means
  is a decision of its own, not a side effect of the neighbors. The inventory used that key
  until W3-17 and follows this order since, so that a shelf has only one.
- No saved call number is read, changed or renumbered. There is no migration.

## 5. Parity

`livre`: shelf order is outside the required parity areas. Evidence (N2): unit tests and
properties in `elzevir-domain::shelf_order` (each table and shelf above, unreadable numbers,
ties, that the order is total, that it does not depend on input order, that Dewey classes
follow their value and volumes their number). `crates/elzevir-app/tests/shelf_order_sample.rs`
reads the 186 different call numbers of the sample catalog as Dewey: 185 read, in the same
order as Koha's key, and the one a spreadsheet damaged (`3,4E+85`) is kept as written.
