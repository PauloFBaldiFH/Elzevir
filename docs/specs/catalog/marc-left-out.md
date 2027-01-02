# What a MARC export leaves out

> Status: approved on 2026-12-31 as PR 6 of the cataloging study (findings BF-2, BF-10 and BF-12). Based on the [MARC21 mapping](marc21-mapping.md), on [UNIMARC](unimarc.md) and on [what an import leaves in the source record](marc-coverage.md).

The record form has every property of the ontology, and MARC has a place for part of them, of which Elzevir writes part. Whoever filled the others saw "Saved" and believed that the other library would receive them. This specification has each MARC export say, for the records it takes, what does not go.

## 1. What is left out

1. The answer is **measured**: the record is written as the export writes it (`bibframe_to_marc`, and the projection to UNIMARC), the file is read back as the import reads it, and what is missing is the report. There is no list to keep up to date: a mapping added later changes the answer by itself.
2. A statement **goes** when reading the file back gives the same statement, or when each of its texts stands in a subfield of the file and each of its codes comes back. The class `Print` is what MARC says when it says nothing else, so it always goes. A text of up to three characters, such as a volume number, must be all that the subfield says; a longer one must stand there as whole words.
3. The report has the classes and the statements of the Work and of the Instance, the contributors whose role does not go, the contributors of one edition alone that have no field of their own in MARC (a publisher, a printer, a distributor and a place of publication linked to their authorities have one, [authorities](authorities.md), item 102), and how many links to other Works of the catalog there are: they are numbers of this catalog, which MARC does not carry.
4. A record imported from MARC21 and not changed loses nothing in MARC21: it goes out as the stored bytes. In UNIMARC it can lose what [UNIMARC](unimarc.md), item 14, has no place for.
5. **Not in the report:** what the record itself does not say, as the details of an Item beyond Koha's `952` and the statements of a Hub, which has no record in MARC. The BIBFRAME export has both.
6. The BIBFRAME export (Turtle and RDF/XML) has everything, and is the format that the report names.

   What stays out is a known deviation from Koha (DEV-0096), as are the series in `440` (DEV-0097) and the ISBD punctuation (DEV-0098).

## 2. Where it shows

7. **Export menu of an edition.** When the menu opens, a note says for MARC21 and for UNIMARC either that everything goes or what does not, with up to three field names, and a link to the page of item 9. It replaces the fixed sentence about UNIMARC, which ended with "to keep everything, use MARC21" (UNIMARC, item 16).
8. The note is announced to a screen reader and never delays the menu: until it arrives, and when it does not, the menu has the link to the page. Nothing is computed before the menu opens.
9. **Page** "What does not go in MARC" (`GET /equipe/acervo/fora-do-marc`), for one edition (`instancia=`) or for the selected families (`head=`, up to the limit of the [selection](batch.md)), in MARC21 (`format=marc21`, also when absent) or UNIMARC (`format=unimarc`). MARCXML carries what MARC21 carries. It says how many of the records checked lose something, and lists those with each field, whether it is of the Work or of the Instance, and its values.
   Opened without a record, it says how to choose one.
10. A record that cannot be written at all in the format is named on the page.
11. **Selection.** The bar of the selected families links to the page beside the export buttons.
12. The page and the note are for whoever may export: any signed-in staff member. They write nothing.
13. **Command line.** `elzevir export` says at the end how many of the records written have something that did not go.
13a. **A record with no number of its own.** While the library has not said its MARC organization code ([authority export](authority-export.md), items 4a and 4b), a record with no control number goes without `001` and `003`, and whoever receives it twice cannot tell that it is the same. The note of item 7, the page of item 9 and the command of item 13 say so, with where the code is. A record that has its number has no such line.

## 3. Two fields that came back changed

14. **An article leaves as a part.** An Instance that names its host (`773`) and has neither Items nor an ISBN of its own is an article or a chapter: its Leader/07 is `a` (`b` for a serial inside another). A volume of a set, which has them, stays `m`. The level of an imported record changes only when its class or its having a host changes.
15. **`581` stays `581`.** The conversion of the Library of Congress gives `544` (other archival materials) and `581` (publications about the materials) the same type of note. A note typed here goes to `544`. One that takes the place of an imported `581` stays in `581`.

## 4. Tests

- `elzevir-app/tests/marc_left_out.rs`: an ordinary book and an article lose nothing in any format; the 200 records of the oracle's export lose nothing; every text of a record with every property of the ontology filled is in the file or in the report; a role in words; a short text; items 14 and 15.
- `elzevir-web/tests/staff_catalog`: the note and the page, for one edition and for a selection, and without signing in.

## 5. Proof on the oracle

Recorded on 2026-12-31 on Koha 26.05.06 with `tools/marc-left-out-recorder/record.pl` and six fictional records that Elzevir writes (`crates/elzevir-app/tests/data/koha-marc-left-out.mrc`); the answer is in `koha-marc-left-out.tsv`, beside it, and `koha_received_the_records_as_the_report_says` reads it.

- **The article.** With `UseControlNumber` on, Koha lists as part of the journal only the article with Leader/07 `a`; the one with `m`, which is what Elzevir wrote before item 14, does not show. With it off, it lists both. In both, the article finds its journal and says where it stands in it (`$g`).
- **The series.** Koha's series search finds the book by the name of the series in `440` and in `490` with `830` alike.
- **The full record.** Koha keeps every field that the file has, with its indicators and subfields. What the report names is not there.
