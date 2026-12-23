# RS2-06: catalog counts of the report engine and of Koha

2026-12-22, on the oracle machine, with Koha 26.05.06 and an Elzevir built from `9991f6c3` (the engine of `RS2-05`). Only counts left the machine, no patron table was read, and nothing was written in Koha.

## How

1. `export_records.pl --record-type=bibs --format=marc` wrote the catalog with its Items: 18,919 records.
2. `elzevir import --create-codes` brought the file into a new folder: 18,919 records stored, 30,034 Items stored, none refused.
3. Each report was imported as a definition of version 2 in the Studio of a test account and taken whole as JSON, over HTTP. The three ready reports had the definitions of `crates/elzevir-app/src/reports/ready.rs`.
4. Koha answered with SQL on `biblio`, `biblioitems`, and `items`.
5. The folder, the file, and the program were deleted from the machine.

## Counts

| Report | Elzevir | Koha | Koha's statement |
|---|---|---|---|
| Works | 18,919 | 18,919 | `count(*)` of `biblio` (the import makes one Work of each record) |
| Instances | 18,919 | 18,919 | `count(*)` of `biblioitems` |
| Items | 30,034 | 30,034 | `count(*)` of `items` |
| Items withdrawn | 1,015 | 1,015 | `withdrawn <> 0` |
| Items not withdrawn, the total of the collection by class and content | 29,019 | 29,019 | `withdrawn = 0` |
| Items with no barcode | 24 | 24 | missing or empty `barcode` |
| Items by home branch | 1 group, same count | same | `group by homebranch` |
| Items by year of accession | 2 groups, same counts | same | `group by year(dateaccessioned)` |

The collection by class and content has 22 cells that are not zero. They are the 22 lines of the fixed report over the same catalog, with the same counts, and the whole took 0.6 seconds. The other reports took less than 0.1 seconds each.

## Names

A record groups under another name in Koha when the import wrote the name differently. Every record was compared with its own, and each difference has a cause. None is of the engine.

| Publisher of the 18,919 records | Records |
|---|---|
| Same text, or none in both | 3,120 |
| Koha keeps the punctuation at the end that MARC puts between subfields ("House,"), and Elzevir does not | 15,624 |
| Several publishers: Koha joins them with a bar and their punctuation, Elzevir with a colon | 173 |
| A `264` for the manufacture and not the publication: Koha shows the printer as publisher, Elzevir keeps it as the manufacture | 1 |
| Only a question mark in Koha, nothing in Elzevir | 1 |

| Main author of the 18,919 records | Records |
|---|---|
| Same text, or none in both | 13,720 |
| The heading of the Agent is whole, with dates or numeration, and Koha shows only the name | 3,873 |
| Punctuation at the end | 1,265 |
| Two main entries in one record, which Koha joins with a bar; in one record seen, the author column of Koha has another letter than its own MARC record, which Elzevir follows | 50 |
| The main entry is a meeting, which Koha does not show as author | 11 |

So the saved Koha reports C-16 and C-24 have more lines for the same names, such as one for "House" and another for "House,".
