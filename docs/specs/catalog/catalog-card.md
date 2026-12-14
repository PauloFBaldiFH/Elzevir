# Catalog card and reference (v0)

> Status: v1. Version 0 was part 10 of the catalog interface review (Paulo approved the plan on 2026-12-04: "printed catalog card and references, with a spec"); version 1 is task 9.7 of [doc 03](../../architecture/03-reconstruction-strategy.md), which adds the line of the librarian who made the card (items 19 and 20) and the proof against cards a librarian prepared (section 3). Based on the [record toolbar](listing.md), items 45f to 45i, the [citation and interchange formats](citation-and-interchange.md), the [labels](labels.md) printer, ABNT NBR 6023:2018 (with its 2025 update, which does not change books) and the Brazilian practice for the catalog card printed on the back of the title page (AACR2 and ISBD punctuation, 7.5 cm by 12.5 cm).

The "Catalog card / References" button of the record toolbar opens a dialog with the Instance's catalog card, ready to print, and its reference in the ABNT format, ready to copy. Both come from the MARC21 record the export already writes, like the citation formats, so what the cataloguer sees is what a MARC export carries.

## 1. Behavior

### Where

1. **Record toolbar.** "Catalog card / References" (until now disabled, "Coming soon") opens the dialog for the Instance in focus, else for the first Instance of the Work in focus, else for the family's first Instance, as the "+" buttons of the column headers do ([listing](listing.md), item 45h). The Export menu of each Instance block also gains "Catalog card / Reference", for that Instance.
2. `GET /equipe/acervo/instancia/{id}/ficha` answers the dialog's content (a fragment). It requires a staff session (401 without one). A missing Instance answers 404; a record that cannot be written as MARC answers 500 with the reason, as the staff citation does ([citation](citation-and-interchange.md), item 4).
3. The dialog has two parts, the card first, then the reference, and ends with the four citation formats as downloads (RIS, BibTeX, MODS, Dublin Core). `Esc` or "Close" closes it. It is a `<dialog>`, modal, with focus on its first button.

### Reference (ABNT NBR 6023)

4. One reference of the Instance as a book (NBR 6023, 7.1), in this order: authorship, **title** (bold): subtitle, edition, place: publisher, date, pages or volumes, (series). Elements are separated by `. ` and the reference ends with a full stop; an element that already ends with a full stop (`ed.`, an initial) does not get a second one.
5. **Authorship.** The names come from `100`, `110`, `111` and, after them, from each `700`, `710` and `711` without a second indicator `2` whose relator (`$4`, else `$e`) is empty or author (`aut`, `author`, `autor`). All of them are given, separated by `; ` (NBR 6023, 8.1.1.2, recommends giving all of them when there are four or more).
   - A person whose name is entered by the surname (first indicator `1`, or blank, as many records leave it, when the name has a comma) is `SURNAME, Forenames`: the text before the first `, ` in capitals, then the rest as recorded. A person entered by the forename (indicator `0`) or a family (indicator `3`) is the whole `$a` in capitals. Dates (`$d`), fuller forms (`$q`), titles (`$c`) and relators are left out; a trailing `,` or `:` is removed, and a trailing `.` only after a word of two or more letters, so `Smith, J. R.` keeps its initial's full stop.
   - An organization (`110`, `710`) is `$a` in capitals, followed by each `$b` as recorded (`BRASIL. Ministério da Justiça`). A meeting (`111`, `711`) is `$a` in capitals followed by its number, date and place as recorded.
6. **Responsibility.** With no author, the names of `700`, `710` and `711` whose relator is editor (`edt`, `editor`), organizer (`org.`, `organizer`, `organizador`), coordinator (`coord.`, `coordinator`, `coordenador`) or compiler (`com`, `compiler`, `compilador`) take the authorship, written as in item 5, followed by the first one's role in parentheses: `(ed.)`, `(org.)`, `(coord.)` or `(comp.)` (NBR 6023, 8.1.1.5).
7. **No authorship.** The reference starts with the title, whose first word is in capitals, and, when the title begins with an article (the nonfiling characters of the second indicator of `245`), the word after it too (`O GUARANI`, `DEMOCRACIA e participação`; NBR 6023, 8.1.1.8). The title is then not bold.
8. **Title.** `245 $a`, `$n` and `$p`, without the trailing ISBD punctuation (` /`, ` :`, ` ;`, ` =`); then, when there is a `$b`, `: ` and `$b` the same way. The subtitle is not bold.
9. **Edition.** `250 $a` as recorded (`2. ed.`, `3. ed. rev. e atual.`). A first edition (`1. ed.`, `1a ed.`, `1st ed.`) is left out, since NBR 6023 gives the edition from the second on.
10. **Publication.** From the first `264` with second indicator `1`, else the first `260`: the first `$a`, the first `$b` and the first `$c`, each without trailing ISBD punctuation, as `Place: Publisher, date`. An unknown place is `[S. l.]`, an unknown publisher `[s. n.]`, both `[S. l.: s. n.]`.
11. **Date.** As recorded (`2004`, `c1993`, `[1969?]`). Without one, the first date of `008` (positions 07 to 10) in brackets, a `u` in it read as an unknown digit: `[1983]`, `[198-?]`, `[19--?]`. When `008` has no date either, `[s. d.]`, which NBR 6023:2018 no longer accepts: the cataloguer should give the record a date.
12. **Pages and series** (complementary elements, always given when the record has them). `300 $a` without its trailing ` :`, ` ;` and ` +` (`215 p.`, `xv, 320 p.`, `4 v.`). The series from the first `490`, else `440`, else `830`: `$a` without trailing punctuation and, when there is a `$v`, `, ` and the number, in parentheses (`(Formação Humana na Escola, 4)`).
13. Translators, illustrators and other responsibilities, notes and the ISBN are not given (complementary elements left out of every reference alike, NBR 6023, 7.1.2).
14. The dialog shows the reference with the title in bold and a "Copy" button that copies it as formatted text (the title in bold) and as plain text, for editors that take only text.

### Catalog card

15. The card follows the Brazilian practice for the card printed on the back of the title page: AACR2 descriptive cataloguing with ISBD punctuation as recorded in the MARC record, on a 12.5 cm by 7.5 cm card that grows downwards when the text needs it. Its parts, from the top:
    - **Call number**, in the left margin, beside the heading: the call number of the Instance's first Item with a call number (`952 $o`), without its classification number (the class goes at the foot), one part per line, as on a spine label ([labels](labels.md)): `A848d`. Without a call number, the margin is empty.
    - **Heading** (main entry), at the first indention: `100`, `110`, `111` or `130`, its subfields as recorded, without relators (`$e`, `$4`) and links (`$0`, `$1`).
    - **Body**, a paragraph whose first line starts at the second indention and whose other lines go back to the first: `245` (subfields `a`, `n`, `p`, `b`, `c`, as recorded), then the edition (`250`), then the publication (`264` with second indicator `1`, else `260`), the areas separated by `. – ` (an area that already ends with a full stop gets only ` – `).
    - **Physical description**, a paragraph at the second indention: `300` as recorded, then the series in parentheses (`490`, else `440`, else `830`), separated by `. – `.
    - **Notes**, one paragraph each at the second indention: every `5XX` in the record's order, except the summary (`520`) and local notes (`59X`).
    - **Standard numbers**, a paragraph each at the second indention: `ISBN` and each `020 $a` (with `$q` in parentheses), `ISSN` and each `022 $a`.
    - **Tracings**, one paragraph at the second indention: the subjects numbered in Arabic numerals (`1. Democracia. 2. Participação política – Brasil.`), each `6XX` except `69X` as its main part followed by its subdivisions (`$v`, `$x`, `$y`, `$z`) joined by ` – `; then the added entries numbered in Roman numerals: each `700`, `710`, `711` and `730` without relators or links, `Título.` when the title is traced (first indicator `1` of `245`), with or without a main entry, as Brazilian cards trace it under a title main entry too (section 3), and `Série.` for a traced series (`440`, `800`, `810`, `811`, `830`).
    - **Classification**, at the foot, aligned right: `CDD` and `082 $a`, and `CDU` and `080 $a`, when the record has them. When `082 $2` gives the edition of the Dewey Decimal Classification, it comes before the number, as Brazilian cards print it: `CDD 22. ed. – 362.10981` (the digits at the start of `$2`, so `23/por` is `23. ed.`).
16. With no main entry (a title main entry), the body starts at the first indention and its other lines go to the second (hanging indention), as AACR2 lays out a title main entry card.
17. The dialog shows the card at its printed proportions, in the page's colors and in a serif face, with "Print" and "Copy text". "Print" opens `GET /equipe/acervo/instancia/{id}/ficha.pdf`, a PDF typeset by the labels printer (Typst) on a 12.5 cm by 7.5 cm page with the card's border, in the serif face built into Typst, 10 points; without a staff session it sends to the login, as the spine labels do. "Copy text" copies the card as lines of text.
18. The library can replace the card template, like the label templates: `catalog_card = "templates/card.typ"` under `[printing]` in `elzevir.toml`, relative to the data directory ([labels](labels.md), item 5).

### The librarian who made the card

19. **Cataloguer line.** Under the card, outside its border, a line names the librarian who made it: "Catalog card prepared by" (in Portuguese, `Ficha catalográfica elaborada por`), the name, ` – ` and the registration number in the Regional Council of Librarianship (`CRB-9/1234`), as Federal Council of Librarianship (CFB) Resolution 184/2017, articles 2 and 3, requires: a catalog card is valid only with the registration number of the librarian under it. The name and number are set once for the library in `elzevir.toml`, since the cards of one library are usually made by its librarian in charge:

    ```toml
    [printing]
    cataloguer = "Maria Fictícia"
    cataloguer_registration = "CRB-9/0000"
    ```

    Each is trimmed and has 1 to 120 characters, without control characters; the registration is text, since its form varies with the region (`CRB-8/1234`, `CRB 6/1234`). A registration without a name, or a value outside these limits, stops the server with the reason, as every other error of `elzevir.toml` does. The line shows in the dialog under the card, in the PDF under the border and at the end of "Copy text". With a name and no registration it gives the name alone.
20. **Without the line.** When the name or the registration is missing, the dialog says so above "Print", naming the two settings and the resolution, so the cataloguer can ask for them before printing a card for a thesis or a book. The card still prints, as many libraries print cards for their own catalog only.

### Norms

The card follows ABNT NBR 14724:2024 (academic works), which places the catalog card on the back of the title page and has it prepared by the Anglo-American Cataloguing Rules in force (AACR2, Brazilian edition by FEBAB, 2005), and CFB Resolution 184/2017 for the cataloguer line. Neither fixes a typeface, a size or a header: the `Dados Internacionais de Catalogação na Publicação (CIP)` heading and the `Índices para catálogo sistemático` that publishers print come from the Brazilian Book Chamber's service for books, not from these texts, and are left out (item 21).

### Out of scope

21. A cataloguer per card (each staff member's own name and registration) and the publishers' CIP heading and systematic index (see Norms); the thesis note (`502`) is printed as recorded. References in other formats (APA, Vancouver), in the OPAC, and for articles, chapters and electronic documents; the reference of a Work with no Instance. Cards for more than one Instance at a time.

## 2. Origin in Koha

Koha prints neither cards nor ABNT references. Its closest feature is the ISBD view (`ISBD` and `OPACISBD` preferences, `C4::Biblio::GetISBDView`), a template over MARC subfields. Elzevir keeps its formats fixed, as it does with the citation formats, and follows the Brazilian practice; the card template can be replaced (item 18).

## 3. Tests

- App unit tests per element of the reference (each kind of name, more than one author, responsibility, no author with and without an article, edition, unknown place, publisher and date, `008` dates, pages, series) and of the card (heading, body with and without a main entry, areas and their punctuation, notes, standard numbers, tracings in Arabic and Roman numerals, classification, call number without its class).
- Snapshots (`insta`) of the reference and the card of records from the 200-record staff export.
- Web: the dialog (401, 404, the reference and the card in it, the four formats), the PDF (401, 404, a PDF of one page), and the toolbar button enabled.
- Configuration: the cataloguer and the registration read from `[printing]`, each limit refused, a registration without a name refused. Web: the line in the dialog, in "Copy text" and in the PDF's text, and the notice when either setting is missing.
- **Proof (task 9.7).** Elzevir's cards are compared with cards librarians prepared, for the four kinds doc 03 names, in an app test (`crates/elzevir-app/tests/catalog_card_proof.rs`). The cards come from the back of the title page of open-access books in SciELO Livros, each prepared by a university or Fiocruz library and signed with a CRB number; the copy of the oracle has no cards, and these are public. Each card is transcribed in `tests/data/catalog-card-proof.txt`, one paragraph per line, its wrapped lines joined, without the publisher's CIP heading and without the line naming the librarian (items 19 and 21: Elzevir's line comes from the library's settings, and a person's name stays out of the repository). Each book's record is in `tests/data/catalog-card-proof.mrk` (MarcEdit text), keyed as the card shows it, as a cataloguer would key it.
  - The four cards: one author (*Nordeste de Amaralina*, EDUFBA, 2026, `books.scielo.org/id/7fj2j`), several authors under a title main entry (*Memória impressa*, Editora Unesp Digital, 2025, `wn2t3`), a corporate body (*A saúde no Brasil em 2030*, volume 1, Editora Fiocruz, 2013, `895sg`), and a series (*Hip-hop feminista?*, EDUFBA, 2018, `kjc63`, in the Coleção Bahianas, with a thesis note).
  - What the comparison leaves aside, since each library writes it its own way: a hyphen or an em dash between spaces where Elzevir writes an en dash (` - `, ` — `, ` – `), a colon after `ISBN`, and the separators of the classification lines (`CDD - 394.25098142`, `CDD – 22.ed. – 362.10981`, `CDD 869.909` all compare as `CDD 394.25098142` and `CDD 22. ed. – 362.10981`).
  - Result (2026-12-14): the cards of one author and of the series were Elzevir's from the start, margin, heading, body, paragraphs, tracings and classification. The card of several authors traced the title under a title main entry (`III. Título.`), which Elzevir left out; four of the five title main entry cards found in SciELO Livros do it, so Elzevir now follows the record's indicator alone (item 15). The corporate body's card printed the edition of the CDD; Elzevir now prints it from `082 $2` (item 15).
  - One difference stays, listed in the file as a `difference` line: the corporate body's card ends the statement of responsibility `[et al.] – Rio de Janeiro`, and Elzevir writes `[et al.]. – Rio de Janeiro`, since AACR2 (1.0C) precedes each area with a full stop, space, dash and space, and a closing bracket is not a full stop.
