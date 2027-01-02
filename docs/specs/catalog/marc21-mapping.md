# MARC21 ↔ bibliographic model mapping (v0)

> Status: v0, task 1.6 (import and export). Based on the [architecture vision](../../ARCHITECTURE_VISION.md) (A.1, B.2, and B.4, approved by Paulo on 2026-11-12), the [bibliographic model](bibliographic-model.md), and the default MARC21 framework in Koha 26.05.05 (`installer/data/mysql/en/marcflavour/marc21/mandatory/marc21_framework_DEFAULT.yml`).

## 1. Behavior

`marc_to_bibframe` accepts a MARC21 record already in UTF-8 (task 1.4) and returns the Work, Instance, and Items it describes, plus the original record for `source_records`. It is a pure function and reads neither the database nor the clock. No other part of Elzevir reads MARC tags.

General rules:

1. **Text**: each value is trimmed at the edges and stripped of trailing ISBD punctuation (`/`, `:`, `;`, `=`, `,`, with or without a preceding space, and a trailing `.` outside one-letter abbreviations or ellipses), as Koha does when populating `biblio.title` and `biblio.author`. A value empty after this is ignored.
2. **First occurrence**: a field that is nonrepeatable in the model uses the first occurrence in MARC.
3. A field or subfield missing from the tables below does not become a column. It remains in the original record, which is kept in full (B.2 item 1).

### 1.1 Work and Instance classes

Work classes come from leader positions 06 and 07, as in LC conversion ([complete BIBFRAME](complete-bibframe.md), item 10j). Material category no longer exists.

The **Instance** receives class `bf:Electronic` when leader 06 is not `m` and the record describes an electronic resource: `007/00` = `c`, or `008/23` (form of item, applicable for leader 06 `a`, `t`, `c`, `d`, `o`, and `p`) is `o`, `q`, or `s`.

On export, when classes have changed, leader 06 and 07 come from the reverse table (`Text` `a`, or `t` with `Manuscript`; `NotatedMusic` `c`/`d`; `Cartography` `e`/`f`; `MovingImage` `g`; `NonMusicAudio` `i`; `MusicAudio` and `Audio` `j`; `StillImage` `k`; `Multimedia` and `Kit` `m`; `MixedMaterial` `p`; `Object` `r`; `Monograph` `m`, `Serial` `s`, `Collection` `c`, `Integrating` `i`). An article or a chapter, which names its host and has neither Items nor an ISBN, has 07 `a`, or `b` when it is a serial ([what a MARC export leaves out](marc-left-out.md), item 14). A position without a corresponding class remains as it was. An Instance that became `bf:Electronic` and has no `007` gains `007` `cr`.

### 1.2 Work

| Model | MARC21 |
|---|---|
| title | `245$a`; when the record has a uniform title (`130$a`, otherwise `240$a`), which names the Hub, the Work's own title is the title proper with its parts and subtitle (`245 $a $n $p : $b`, as the Instance title) |
| classification and scheme | `082$a` (`ddc`), otherwise `080$a` (`udc`), otherwise `050$a` (`lcc`) |
| summary | `520$a` of the first `520` whose first indicator is not `4` (content advice) |
| other summaries | `$a`, `$b` and `$c` of each later `520`, content advice aside, as `bf:summary` statements |
| thesis | `502` ([thesis](thesis.md)) |
| target audience | `521$a` |
| languages | each 3-letter code in each `041$a` (Koha sometimes joins them as `porfre` within a subfield); without `041`, use `008/35-37` when it is neither blank nor `|||` |
| primary contribution | `100` (person or family when the 1st indicator is `3`), `110` (body), `111` (event) |
| other contributions | `700`, `710`, `711`, in order. The export adds there the publisher, the printer and the distributor linked to the edition, and in `751` its places of publication ([authorities](authorities.md), items 102 and 103) |
| subjects | `600`, `610`, `611` (agent), `630` (title), `648` (chronological), `650` (topic), `651` (place), `653` (uncontrolled terms, one per `$a`), `655` (genre/form), `690` (local subject, source `local`), in order ([local subjects](local-subjects.md)) |

- **Agent heading**: subfields `a`, `b`, `c`, `d`, `q` (and `n` in `111`/`711`), joined by spaces as they are and cleaned up only at the end (`Ginzberg, Eli, 1911-2002`).
- **Role**: `$4` (relator code) if present, otherwise lowercase `$e`. With neither, no role.
- **An abbreviated role** (audit of rules, BIB-8). A term is a word, and is never a code because it has three letters: `$e org.` is `organizador`, and the code `org` of the Library of Congress is "originator". The model keeps the term as it was written, so when the role is only its term (no `$4`), the screens and the RDF read it by a list of the abbreviations of Brazilian records (`crates/elzevir-app/src/relators.rs`: `org.`, `coord.`, `rev.`, `col.`, `trad.`, `il.` and others), then as a code written as a term (`$e ill.`), and else show it as the record has it. The stored records need no change: it is how they are read. Koha shows the text of the record.
- **Subject heading**: `$a` (and `$b`, `$c`, `$d`, `$t` for agent subjects), followed by the subdivisions `$v`, `$x`, `$y`, `$z` with ` -- `, in field order.
- **Subject thesaurus** by the 2nd indicator: `0` → `lcsh`, `1` → `lcac`, `2` → `mesh`, `3` → `nal`, `5` → `cash`, `6` → `rvm`, `7` → the value of `$2`. Others: no thesaurus.

- **Hub** (`bf:expressionOf` a `bf:Hub`, as LC's MARC-to-BIBFRAME conversion does): a record with a uniform title (`130$a`, otherwise `240$a`) joins the Hub of that title and main entry, otherwise a new Hub of that title is created. "Same title" compares the whole title, article included, without case, accents or punctuation (`hubs.title_key`). "Same main entry" compares the heading of the record's primary contribution with the primary contribution of a Work already in the Hub, and a record without a main entry (a `130`) joins only a Hub whose Work has none. When several Hubs match, the oldest is used. A record without `130` or `240` has no Hub. The Hub's title is the uniform title as written. A Hub made by "+ Work" ([record creation](record-creation.md), items 23 to 28) is joined in the same way when its title and author match.
- The uniform title belongs to the Hub, not to the Work: every expression in a Hub keeps its own title, so the translations of one uniform title are told apart in the canvas and in search. The volumes of a series catalogued with the series title in `240` also land in one Hub, which BIBFRAME does not intend (a Hub groups the expressions of one Work): the canvas warns about such a Hub and turns it into a `bf:Series` ([series](series.md)).
- In the 200-record corpus, 15 records have a uniform title (one `130`, fourteen `240`, all translations), and each gets its Hub.
- Relationships from `760` to `787` become `bf:relation` statements ([linking entries](linking-entries.md)): they keep the text of the source, and no Work is created for a title that is not in the catalog. Host item entries (`773`) and constituent unit entries (`774`) link Instances: see [parts and host](parts-and-host.md).

### 1.3 Instance

| Model | MARC21 |
|---|---|
| title | `245$a`, `$n`, `$p`, and `$b`, in that order within the field, `$b` after ` : ` |
| edition | `250$a` |
| place, publisher, date | first `264` with 2nd indicator `1`, otherwise `260`: all `$a` values joined by ` ; `, all `$b` values joined by ` : ` (as in ISBD), the first `$c`; on export each part returns to its subfield |
| physical description | `300` `$a`, `$b`, `$c` joined by spaces, retaining punctuation in the middle |
| series | `490$a` (and ` ; ` + `$v`), otherwise `830$a`, otherwise `440$a` |
| ISBN | `020$a`; parenthesized text after the number becomes a qualifier, as does `$q` |
| ISSN | `022$a` |
| LCCN | `010$a` |
| DOI, ISMN, EAN | `024$a` with 1st indicator `7` and `$2` = `doi`; `2`; `3` |
| OCLC number | `035$a` starting with `(OCoLC)`, kept as written; on export a value stored without the prefix gets it back. Migration 213 moves control numbers stored before with that prefix to this kind |
| control number | any other `035$a` |
| notes, in order | `500$a` (general), `505` (contents: `$a`, or `$g`, `$t`, and `$r` in field order, joined by spaces), `590$a` (local); punctuation is retained |

**Notes with a type.** Each becomes a `bf:Note` with the `bf:noteType` that the conversion of the Library of Congress gives it, from the `mnotetype` list, and goes back to the same field. The text keeps its punctuation.

| Of | Fields and types |
|---|---|
| the Instance | `501` with, `504` bibliography, `510` reference citation (first indicator `3`, `4` or blank), `513` report type, `515` issuance information, `516` type of computer data, `524` cite as, `530` additional physical form, `533` reproduction version, `534` original version, `536` funding information, `544` and `581` related material, `545` biographical data or administrative history, `550` issuing body, `555` index or finding aid, `556` documentation, `563` binding, `585` exhibition, `588` description source |
| the Work | `508` credits, `511` participants, `525` supplement, `546` language, `586` award, `587` data source, or data not found when the first indicator is `0` |

- A `510` whose first indicator is `0`, `1` or `2` says that a source indexes the resource: it is a `bf:relation` of the Work, `indexedin`, to a Work with the title (`$a`), the ISSN (`$x`) and two notes, what it covers (`$b`) and where in it the resource is (`$c`).
- An edited note is a new field, with the first indicator of the table: a `511` that asked for the word "Cast" before it (`1`) no longer does.
- `583` (conservation) stays in the source record: it has dates, agents and a mark of privacy, and waits for a place of its own ([MARC coverage](marc-coverage.md)).

New local notes have staff access by default. The recipe can preserve the existing policy on replacement or assign staff or public access. The OPAC, the public index, RDF and every public copy of the record honor note visibility ([what the public does not see](opac-visibility.md), item 11b).

### 1.4 Items (`952`, Koha convention)

| Model | `952` | Koha |
|---|---|---|
| barcode | `$p` | `barcode` |
| accession number | `$i` | `stocknumber` |
| home branch | `$a` | `homebranch` |
| current branch | `$b` (home if omitted) | `holdingbranch` |
| location | `$c` | `location` |
| collection | `$8` | `ccode` |
| item type | `$y`, otherwise `942$c` from the record | `itype` |
| call number | `$o`; if absent, `090$a` + `$b`, otherwise `082$a` (B.4), or `080`, or nothing, as the library chooses ([items](items.md), item 56) | `itemcallnumber` |
| copy number | `$t` | `copynumber` |
| issue designation, transcribed | `$h` | `enumchron` |
| status | `$7`, `$4`, `$1`, `$0`, `$5` (number, 0 = normal) | `notforloan`, `damaged`, `itemlost`, `withdrawn`, `restricted` |
| price, replacement price | `$g`, `$v` (cents; how each way of writing is read: [items](items.md), item 54) | `price`, `replacementprice` |
| acquisition date | `$d` | `dateaccessioned` |
| who it came from, day of the replacement price | `$e`, `$w` ([items](items.md), items 49 to 52) | `booksellerid`, `replacementpricedate` |
| own address | `$u`, when it is of the web (a `bf:electronicLocator` of the Item) | `uri` |
| public note, staff note | `$z`, `$x` (each a `bf:note` statement of the Item, the staff one with the note type "internal"; [item batches](item-batches.md), items 19 and 20) | `itemnotes`, `itemnotes_nonpublic` |

An unambiguous link between the barcode in `876$p` and an `863` via `$8` provides enumeration (`863$a–h`) and chronology (`863$i–m`) in dedicated fields. With a known installation, `952$9` identifies the item at that source. The other `952` subfields include data Koha calculates or maintains itself (`$6` call number sort key, `$l`, `$m`, `$s`, `$r`, `$q` for circulation and control). They do not become columns and remain in the original record.

### 1.5 Export (`bibframe_to_marc`)

1. The starting point is the original record (`source_records`). Without it, use a new record with leader `00000nam a2200000 i 4500`.
2. Each part of the model is compared with what the original maps to. **Only the parts that differ are rewritten**. The rest of the record is preserved byte for byte.
3. Single-field parts (title, edition, publication, physical description, series, classification, summary): the subfield is replaced in the first field with that tag, preserving other subfields (`245$c` stays). Clearing a value removes the subfield, and a field with no subfields is removed.
   - An Instance title edit reuses the original `245`, retaining indicators, order, and repetitions. Changing the main title preserves `$n`, `$p`, and the other occurrences. Each statement of responsibility corresponds to one occurrence of `$c`.
   - Uniform title: a Work of a Hub given by its uniform title writes the Hub's title in `130$a` if the record has `130`, otherwise in `240$a` (a new record gets `240`, or `130` without a main entry), so the Hub comes back on import; the Work's own title is already in `245`. A Work of a stored Hub keeps the uniform title its record has. A Work with no Hub writes its title in `130$a` or `240$a` only when it differs from the main title (`130` without a main entry).
   - Publication: in the `264` with 2nd indicator `1` or in `260` when the record uses that field.
4. Lists (contributions, subjects, identifiers, notes, items): each model value reuses the original field that maps exactly to it, without changes, retaining `$0`, `$1`, `$9`, and anything else present. Only new or changed values generate a new field, in place of the first field of the list.
   - **4a. A corrected name** (audit of rules, BIB-1). A name is shared, so correcting it changes every record that cites it, and the model does not say everything its field said. When a contribution or a subject differs from an original field only in the name (same kind, same place as main or added entry, same role, or same thesaurus) and the two names have a word or a date in common, the new name is written over that field: the subfields of the name change, and the others stay as they were, among them a second relator term, the title of a contained work (`$t`), the parts of a uniform title (`630 $p`), `$5`, `$9` and both indicators. It is what `C4::AuthoritiesMarc::merge` does in Koha. A name with nothing in common with the one it replaces is another person, whose field is new. Before it is used, the field is read back and must say exactly what the model says.
   - **4b. Another thing corrected** (audit of search and operation, I-6). The same holds for what shares its field with data the model does not say:
     - **Role.** A contribution of the same name in another role keeps its field: the new role takes the place of the first `$e` and the first `$4`, and the links, the title of a contained work, `$5` and the indicators stay. A second role stays when a `$4` says it. One said in `$e` alone goes, because nothing says which role its words would then be beside.
     - **Languages.** The indicators and the other subfields of each `041` stay, among them "is or includes a translation" and the original language (item 6).
     - **Place, publisher and date.** When there are as many places as before, each new one is written where the old one was, and the same for publishers, so each publisher stays beside its place (`São Paulo : Farol ; Lisboa : Cais`). One taken away leaves alone; a place added goes after the publishers of the last one, and a publisher added after the last place or publisher. What did not change keeps its punctuation.
     - **Identifier.** The same number with another qualifier keeps its field, with the price (`$c`). Another number gets a field of its own: the price was of the other one.
     - **Item.** A `952` belongs to the Item with its barcode. When the barcode is another, and no other Item has the old one, it belongs to the Item with the same inventory number, or with everything else the same. Its `$9` and the other subfields the model does not hold stay.
   - Changed item with the same barcode: retains the original `952` and changes only the mapped subfields (`$9`, `$6`, `$l`, `$r`… stay).
   - New item: new `952` after the others.
5. Category: leader positions 06 and 07 through the reverse §1.1 table (book `am`, serial `as`, map `em`, score `cm`, sound recording `jm`, video `gm`, digital `mm`, visual `km`, mixed `pc`). A digital Instance without `007` gains `007` = `cr`.
6. Languages: the first goes to `008/35-37`. `041 $a` is written only with multiple languages or when the field has other subfields (the original language, `$h`), as in the LC round trip (`02-010-048.xml`). A single language is already present in `008`. The first language goes to the first `041`; another one stays in the `041` that says it, as `pt-BR` in a field with its own source (`$2`), and a `041` that no longer says anything goes.
7. Of a record created here, the title and the publication are written with ISBD punctuation; the physical description, the series and the printer's statement go as typed, although the leader says that the record has it. This is a known deviation (DEV-0098) until the punctuation is completed.

### 1.6 Content warnings (W3-09)

A content warning is a `bf:note` of the Work, a `bf:Note` with the text in its label and the `bf:noteType` "content warning". The `mnotetype` list has no code for it, so the type is written in words, as the property allows (precedent: "local"). The conversion of the Library of Congress makes every `520` a `bf:Summary`, whatever its first indicator, so a warning would read as the summary of the book; Elzevir departs from it here on purpose.

1. **MARC21's own place.** A `520` with first indicator `4` ("Content advice") is a content warning, one for each field: the text of its subfields but the control ones, joined by spaces. It is exported as `520 4_ $a`. A record exported without a change keeps its `520` as it came.
2. **The library's field.** Koha has no fixed place: `ContentWarningField` names the tag, and each library picks one. The choice `technical.cataloging.content_warning_field` (three digits from `010` on, empty at first) says which field the files of this library use. An import, its review, the ordering from a file, and the switch from Koha read each field of that tag as `520 4_`, and no longer as what the tag means elsewhere (a `59X` would be a local note). A warning said in both fields enters once. In a UNIMARC file the tag is the file's own. With `520` chosen nothing changes: the indicator already tells a warning from a summary, so a library that kept its warnings in `520` with another indicator changes the indicator in its files first.
3. The original record is kept as it came, so the export of a record nobody changed still has the library's field.
4. A record already in the catalog is not read again when the choice changes: it is for the next files.

## 2. Origin in Koha

- `ContentWarningField` (off in a new Koha): `koha-tmpl/*/xslt/MARC21slimUtils.xsl`, template `content-warning`, shown by the record and the results of the OPAC and of the staff interface.

- `Koha::Item` and default MARC21 framework (`kohafield` for each `952` subfield).
- `C4::Biblio::TransformMarcToKoha` for the idea of "first occurrence" and removing punctuation (`_disambiguate` and `_clean_punctuation` are not ported line by line).
- Corpus: the first 200 records from Paulo's test database, exported through the staff screen on 2026-11-13 (`tools/export.pl`, ISO 2709 and MARCXML with items).

## 3. Parity

`livre` for the model and `exigida` for export, as proved in part 2. Evidence (`crates/elzevir-app/tests/`):

- `marc_mapping.rs`: all 200 records map. `insta` snapshots of 11 varied records.
- `marc_round_trip.rs` (criterion A.4, item 3): the 200 records imported and exported without edits come out **byte for byte identical** in ISO 2709, with `952`, `082`/`090`, and accents. A record written from scratch from the model maps back to the same model. Editing a title changes just `245`. Editing an item changes just `$o` in that `952`. A new item becomes a new `952`. Editing a list preserves the other fields and their authority links.

## 4. Edge cases

1. Record without `245`: empty title results in a mapping error (`MappingError::MissingTitle`), without panicking.
2. `952` without `$a`: rejected (`MissingHomeBranch`), with field position.
3. `952` without item type and record without `942$c`: rejected (`MissingItemType`).
4. Price with a decimal comma (`12,50`) is read. Text (`doação`) is ignored.
5. `041$a` with length that is not a multiple of 3: complete codes are read, the remainder ignored.
6. Agent repeated in `100` and `700` with the same heading: two contributions (the model deduplicates the Agent, not the contribution).

## 5. Deviations

None (area with discretion).

## 6. Out of scope

- Exporting a Hub joined in Elzevir (by "+ Work" or an edit) as a uniform title, and relationships between Works.
- A contribution that names someone else is generated again from the model: what only its original field said (a second role, the title of a contained work) goes. One whose name was corrected, or whose role is another, keeps it (§7, items 4a and 4b).
- A second role of one contribution and the title of a contained work stay in the original record and in the export, and are not in the model yet: the screens show the first role only.
- Records imported before uniform-title Hubs keep no Hub; a re-import that replaces the description keeps the stored Hub ([record matching](record-matching.md), item 16).
- Authorities (`$0`, `$9`): next phase.
- UNIMARC records: imported through MARC21 projection ([UNIMARC](unimarc.md)).
