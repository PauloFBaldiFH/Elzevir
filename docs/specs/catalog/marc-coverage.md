# What a MARC import leaves in the source record

> Status: approved on 2026-12-31 as PR 3 of the cataloguing study (findings BF-1 and EXEM-4). Based on the [MARC21 mapping](marc21-mapping.md), on the [import](import.md) and on the conversion tables of the Library of Congress (`marc2bibframe2`, series 3.x).

An import keeps every record whole in `source_records`, and maps to the model what the [mapping](marc21-mapping.md) reads. What it does not read was never said: a library found out by missing it on the screen. This specification says which fields those are, and has each import report them.

## 1. The register

1. `data/elzevir/marc-coverage.json` has one line for each MARC21 field, with what happens to it (`status`):
   - `read`: the model has it. `left` lists the subfields that only the source record has;
   - `source_only`: BIBFRAME has a place for it, named in `place`, and only the source record has it so far;
   - `not_converted`: the conversion of the Library of Congress does not read it either;
   - `system`: it says something of the system that wrote the record, and nothing of the resource (`066`, `999`).
2. `quiet` lists subfields left out of the report although only the source has them: the agency that transcribed the record (`040 $c`), Koha's counters of an item (`952 $l $m $n $q $r $s`) and of a record (`942`). The control subfields (`$0`, `$1`, `$2`, `$4` to `$9`, `$w`) are out of the report in every field, unless a line names them in `left` (`856 $7`).
3. `occurrences` says when the model takes only the first of several fields: `first` (`250`, `260`, `300`, `334`, `490`, `521`) and `first_with_second=1` (`264`, whose second indicator `1` is the publication).
4. The register cannot drift from the reader. A test walks every field and subfield of the framework, gives it to `marc_to_bibframe` alone and among others, and compares what changed in the model with the line. A field that starts to be read, or a new one of the framework, fails the test until its line says so. Three lines are settled by hand, because no single field shows them: `863` and `876`, which are read only through each other, and the coded positions of item 6.

## 2. What an import counts

5. For each MARC21 record that is stored, created or replaced, the import counts each field that stayed only in the source, once for each record, and apart for each of the three ways: the whole field, the field from the second one on, and some subfields. An empty subfield counts for nothing. A record that was refused or skipped counts for nothing.
6. Control fields: `006` counts when it has a code after its first position. `007` counts when it has one after the kind and form of the carrier. `008` counts when positions 18 to 34 have one and the record is not a book, whose positions are read. A blank, `#`, `|` and `0` are not codes.
7. A `024` whose number is of a kind the model does not know (any but DOI, ISMN and EAN) counts as a whole field. The term of a `337` or `338` (`$a`) counts only without the code (`$b`) that says the same, which is the one that is read.
8. A field with no line (local, or of an old version of the format) counts under its tag, without a name.
9. **Prices.** An Item whose `952 $g` or `$v` is written in a way that is not read, such as `45,90 (gift)` or `1.234` ([items](items.md), item 54), is counted, and named by the position of the record in the file and of the Item in the record. The first 100 are named. The Item is stored without that price, as before.
9a. **Call numbers.** The Items that stay without a call number ([items](items.md), item 56) are counted beside this, since an Item without one cannot be found on the shelf. It is not something the source has, so a file with nothing else left still says that everything was read.
10. The report has counts, tags and positions. It never has a title, a name, a barcode or a value.
11. A UNIMARC record is projected to MARC21 before it is read, and the register does not have the UNIMARC fields: such records are counted as not covered. A spreadsheet or another native source has no source record in MARC, and has no report.

## 3. Where it shows

12. **The import screens.** The review has "What will stay only in the original record", for the whole file and with what the matching rules would store. The result has "What stayed only in the original record", and the downloaded file has the same under `left`. Fields come in three tables: those with a place in the catalog standard, those without a place in the official conversion, and local ones. When everything was read, the section says so in one line.
13. **The command line.** `import`, `preview` and the batch commands print the same report after their counts.
14. **The switch from Koha.** The report of the catalog has it, and names a price by `biblionumber`.

## 4. Edge cases

1. Nothing in the import changes: the same records are stored, refused and matched as before.
2. An ordinary book, as Koha exports it, gives an empty report.
3. The same tag may have two lines in the report: `490` from the second one on in one record, and `490 $3` in another.
4. A `490` and an `830` of the same series are both `read`, although the model has one series: which of them wins is a matter of [series](series.md).

## 5. Koha

Koha keeps the whole record as its catalog, so nothing stays behind, and it has no such report. Not a parity area.

## 6. Out of scope

- Reading more fields, and prices in other ways of writing. The study's plan has them, field by field.
- Reading again the records already in the catalog.
- What a MARC export cannot carry, which is the next step and uses the same register.
