# Open gaps of cataloguing, and what to do meanwhile

> Criterion B2 of the Beta ([doc 03](../../architecture/03-reconstruction-strategy.md), "Severity"): every open P2 has a written workaround. This list has those of the cataloguing study of 2026-12-31. The workarounds come from the specifications and the code; they were not each rehearsed with a person. A line leaves the list in the pull request that closes its gap.

## Records

| Gap | Meanwhile |
|---|---|
| BF-1, BF-6: fields of special materials (cast, duration, scale, musical key, recording number) stay only in the source record | The import says which ones ([MARC coverage](marc-coverage.md)). The page of the edition lets one download the original record. What must be found or seen goes in a note |
| BF-2: most descriptive fields typed in a form are on the staff page and in the BIBFRAME export, and not on the OPAC, in the search or in MARC | Write in a general note what readers must see and find. Use the BIBFRAME export for a complete copy |
| BF-4: the OPAC calls everyone "Authors" | The staff page has each role. Write the role in a note when it matters to readers |
| BF-5: the thesis note (`502`) does not fill "Dissertation", nor the other way round | Type degree, institution and year in "Dissertation" for the page and BIBFRAME. An imported thesis keeps its `502` in the MARC export and in the ABNT citation |
| BF-7, BF-17: different Works with one uniform title share a Hub, and a Work cannot leave it | Create another Work outside the Hub and take the edition to it with "Move to…" ([moving](moving.md)) |
| BF-8: genre and form are exported to BIBFRAME as a subject, and the title in `700 $t` is not on the screen | Type the Works inside a collection in the contents note, which is searched |
| BF-9: each record becomes a new Work | Merge the Works by hand ([record merge](record-merge.md)) |

## Authorities

| Gap | Meanwhile |
|---|---|
| AUTOR-1: the contributor of one edition cannot be an authority | Link the person to the Work, and say in a note of the edition which one it is |
| AUTOR-3: a publisher has no authority | Choose one way of writing each publisher, and correct the others in a batch ([record batches](record-batches.md)) |
| AUTOR-4: references, relations and notes of an authority cannot be typed | Prepare them in another program and import the authority record ([authorities](authorities.md)) |
| AUTOR-5: two authorities with records of their own cannot be merged | Link each Work to the right one and leave the other without use |
| AUTOR-6: a uniform title authority and a Hub are separate names | Correct both when one changes |

## Items

| Gap | Meanwhile |
|---|---|
| EXEM-1: source of acquisition, address and price date (`952 $e`, `$u`, `$w`) are not read | They are in the source record. Copy to the staff note what the desk needs |
| EXEM-2: there is no temporary location by hand | Change the location in a batch, and keep the list of barcodes to change it back ([item batches](item-batches.md)) |
| EXEM-4: a price written with a currency sign or a thousands separator is not read | The import counts and names those Items. Correct the price on the Item, or in the source file before importing |

## Forms

| Gap | Meanwhile |
|---|---|
| FRAME-1, FRAME-4: every material has the same fields, in the same order and with the same names | The form opens the sections in use and folds the others ([editing](editing.md)) |
| FRAME-2: a rule of completeness is for every material | Turn on only the rules that every material must follow ([quality rules](quality-rules.md)) |
| FRAME-3: a book and a thesis share default values | Leave out of the defaults what differs between them |

## Patron form

| Gap | Meanwhile |
|---|---|
| LEIT-2: a required field is required of every category | Require only what every category must give |
| LEIT-3: additional fields come in the order of their names | Start the names with a number to order them |
| LEIT-4: an additional field takes text in any format | Prefer the kinds date and list to text |
| LEIT-5: an additional field cannot be marked as sensitive | Do not create fields for health, religion, race or other sensitive data |
