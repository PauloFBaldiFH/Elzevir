# UNIMARC (v0)

> Status: v0, task 4.8. Based on [doc 04](../../architecture/04-decisions.md), decision 4 (import and export in MARC21, MARCXML, and UNIMARC), [doc 03](../../architecture/03-reconstruction-strategy.md), Phase 4, task 4.8, [MARC21 mapping](marc21-mapping.md), [import](import.md), [listing](listing.md), items 33 and 34, and [batch actions](batch.md). Task criterion: **lossless round trip on the test records**.

Elzevir reads and writes bibliographic UNIMARC through a **MARC21 projection**. The UNIMARC record becomes a MARC21 record and enters through the [MARC21 mapping](marc21-mapping.md). On output, the MARC21 export record becomes UNIMARC. This way, one mapping describes the BIBFRAME model and one table per field defines how the two families correspond, read in one direction for writing and the other for reading (`elzevir-app::unimarc`). The core has no knowledge of UNIMARC.

## 1. Behavior

### Reading

1. **Recognition.** A record is UNIMARC if it has `200` (title) and no `245`. This applies to ISO 2709, MARCXML, and the other [universal import](universal-import.md) readers. An authority record (Leader/06 `x`, `y`, `z`) is rejected, as in MARC21.
2. **Character set.** `100 $a/26-29` declares the character set. `01` and `03` are ISO 5426 and are converted to UTF-8. `50` is UTF-8. Without a declaration, bytes must be valid UTF-8. Any other set rejects the record ("encoding"). The record is stored as received (`original_records`, family `UNIMARC`), with its declaration and the decoder used. A record copied from a Z39.50 or SRU server is kept in UTF-8 and without `9XX` ([draft sources](draft-sources.md), item 14b).

### Coded data

3. **Leader.** Status (05), type (06), and level (07) by table: `t`↔`b` (manuscript), `m`↔`l` (electronic resource), `o` and `p`→`m` (multimedia, which returns as `o`), `b` and `d`→`a` (part, which returns as `a`). The rest keep the same code. Leader/18: ISBD (`i`) is blank, partial ISBD (`c`) is `i`, none (blank) is `n`. AACR 2 (`a`) has no UNIMARC code and goes to `801 $g AACR2`. Positions 20 through 23 are exported as `4500`, as `MARC::Record` writes them for Koha.
4. **Source (`040` and `003`) ↔ `801`.** `040 $a` and `$e` go to `801 #0 $b` and `$g`, each `$c` to an `801 #1 $b`, each `$d` to an `801 #2 $b`, and `003` (who assigned `001`) to `801 #3 $b`, the distributing agency in UNIMARC. There is no other place for it. `040 $b` is the language of cataloging, in `100 $a/22-24`.
5. **`008` ↔ `100`, `101`, `102`, `105`, and `106`.**
   - `100 $a`: date entered (`008/00-05` with century, `yy` below 65 is 20yy), date type (`008/06`, by table), the two dates (`07-14`), audience (book `008/22`), and `50` (UTF-8) in positions 26 through 29.
   - `101 $a`: the language from `008/35-37` if there is no `041`. With `041`, `101` comes from it (item 6).
   - `102 $b` with `$2 marccountry`: the country from `008/15-17` in MARC code, which round-trips exactly. The ISO 3166 code in `102 $a` is deferred (§5).
   - Book `105 $a`: illustrations (`008/18-21`, `y` for none), nature of contents (`24-27`, `z` for none), conference, festschrift, index, literary form, and biography (`29` through `34`). `106 $a`: form of item (`008/23`).

### Data fields

6. **One table per tag pair.** Each MARC21 field has a UNIMARC tag, indicators, and a list of subfield pairs `(MARC21, UNIMARC)`. On write, each MARC21 subfield looks up the first pair with its code. On read, each UNIMARC subfield looks up the first pair with its code. A subfield without a pair is left out. The table:

   | MARC21 | UNIMARC | MARC21 | UNIMARC |
   |---|---|---|---|
   | `020` | `010` | `500` | `300` |
   | `022` | `011` | `504` | `320` |
   | `016` | `020` | `505` | `327` |
   | `035` | `035` | `520` | `330` |
   | `041` | `101` | `534` | `324` |
   | `043` | `660` | `546` | `302` |
   | `045` | `661` | `555` | `321` |
   | `050` | `680` | `561` | `317` |
   | `080` | `675` | `590` | `316` |
   | `082` | `676` | `600` | `600` (family: `602`) |
   | `084` | `686` | `610`, `611` | `601` (1st indicator `0`, `1`) |
   | `100` | `700` (family: `720`) | `630` | `605` |
   | `110`, `111` | `710` (1st indicator `0`, `1`) | `650` | `606` |
   | `130`, `240` | `500` | `651` | `607` |
   | `210` | `531` | `653` | `610` (uncontrolled terms; the level kept) |
   | | | `655` | `608` |
   | | | `690` | `606` with `$2 local` ([local subjects](local-subjects.md)) |
   | `243` | `501` | `700` | `701` (family: `721`) |
   | `245` | `200` | `710`, `711` | `711` (1st indicator `0`, `1`) |
   | `246` | `510` to `517` (item 8) | `740` | `488`, or `464` with 2nd indicator `2` |
   | `250` | `205` | `775` | `451` |
   | `260` | `210` | `830` | `410` |
   | `264` | `214` (same 2nd indicator) | `856` | `856` |
   | `300` | `215` | `952` | `995` (item 10) |
   | `310` | `326` | `336`, `337`, `338` | `181`, `182`, `183` |
   | `762` to `787` | `411` to `488` (item 9a) | | |
   | `440`, `490` | `225` (item 9) | `362` | `207` (formatted `0#` is 2nd indicator `0`, unformatted `1#` is `1`) |

   And, since the audit of rules (BIB-11):

   | MARC21 | UNIMARC | MARC21 | UNIMARC |
   |---|---|---|---|
   | `024` 1st `0`, `1`, `2`, `3` | `016`, `072`, `013`, `073` | `508`, `511` | `322`, `323` |
   | `024` 1st `7` | `017` with `$2` | `516`, `538` | `336`, `337` |
   | `028` (type in the 1st indicator) | `071` | `521` | `333` |
   | `502` `$a $b $c $d` | `328` `$a $b $e $d` | | |

   On read, also accept `702` (as `700`), `712` (as `710` or `711`), and `722` (as family `700`), which Elzevir does not write.
7. **Names.** An inverted name (1st MARC21 indicator `1`) is split at the first comma: `$a` for surname and `$b` for the remainder, with UNIMARC 2nd indicator `1`. On read, `$b` goes back into `$a` after ", ". Numbering `$b`↔`$d`, dates `$d`↔`$f`, fuller form `$q`↔`$g`, role `$4`↔`$4`, authority `$0`↔`$3`, real-world object `$1`↔`$1`. Conference: number `$n`↔`$d`, place `$c`↔`$e`, date `$d`↔`$f`. Relator term `$e` has no UNIMARC subfield (item 14).
8. **Titles.** `245` `$a $b $n $p $c` ↔ `200` `$a $e $h $i $f`. The 1st indicator says whether the title generates an entry. `246` goes to the tag for its type (2nd indicator): parallel `510`, cover `512`, added title page `513`, caption `514`, running title `515`, spine `516`, other `517`. On read, each tag goes back with its indicator.
9. **Series.** `490` with 1st indicator `1` (with an `8XX` entry) is `225` with 1st indicator `0`. `490` with no entry is `225` `1`. `440` is `225` `2`. `830` `$a $p $v` is `410` `$t $i $v`.
9a. **Linking entries.** UNIMARC has a tag for each relation where MARC21 has a second indicator:

   | MARC21 | UNIMARC | MARC21 | UNIMARC |
   |---|---|---|---|
   | `762` | `411` | `780` 2nd `4`, `5`, `6`, `7` | `436`, `434`, `435`, `437` |
   | `765`, `767` | `454`, `453` | `785` 2nd `0` to `3` | `440` to `443` |
   | `770`, `772` | `421`, `422` | `785` 2nd `4`, `5`, `6` | `444`, `445`, `446` |
   | `776`, `777` | `452`, `423` | `785` 2nd `7`, `8` | `447`, `448` |
   | `780` 2nd `0` to `3` | `430` to `433` | `787` | `488` |
   | `773` | `461` (read also from `462` and `463`) | `774` | `464` |

   The second indicator says whether to make a note, `1` for yes, the opposite of the first indicator of MARC21. A `780` or `785` with another second indicator goes as "continues" or "continued by". Subfields: `$a $t $b $k $h $g $x $z $y $w` ↔ `$a $t $e $s $p $v $x $y $z $0`. The publication `$d` ("place : publisher, date") ↔ `$c $n $d`; one with another shape goes whole into the subfield it starts with, and comes back the same. On read, `$o`, `$h` and `$i` (other title information, part number and part name) join the title, and `$3` is read as `$0`. An entry that embeds whole fields after `$1` (`001`, `010`, `011`, `040`, `200`, `205`, `210` or `214`, `215`, `225`, `7XX`) says the same as one with subfields, and Elzevir writes only the second form. A `464` or a `488` with a title alone is still a `740`, so a `774` that has only a title comes back as one. UNIMARC tells the levels that hold a part apart (set, subset, piece); MARC21 has one host, so an article leaves naming its journal at the level of the set.
10. **Items.** Koha MARC21 `952` and Koha UNIMARC `995`, subfield by subfield, according to each subfield's `kohafield` in both of Koha's default frameworks (for example, library `$a`↔`$b`, barcode `$p`↔`$f`, call number `$o`↔`$k`, type `$y`↔`$r`).
11. **Subjects.** Form subdivision `$v`↔`$j`, general `$x`↔`$x`, chronological `$y`↔`$z`, and geographic `$z`↔`$y`. The thesaurus in the 2nd MARC21 indicator goes to `$2` (`0` `lcsh`, `1` `lcshac`, `2` `mesh`, `3` `nal`, `5` `cash`, `6` `rvm`). `4` (unspecified) does not write `$2`, and `7` already has it. On read, `$2` goes back to the indicator, and an unknown `$2` gives `7`. Non-sorting markers (NSB and NSE, such as U+0088 and U+0089 or U+0098 and U+009C) are removed from every subfield read.
12. **Order.** Fields are exported in tag order, with fields of the same tag in source-record order.
13. **Control.** `001` and `005` are the same in both families. Other MARC21 control fields (`006`, `007`) have no place in UNIMARC.
14. **MARC21 → UNIMARC losses.** UNIMARC has no place for a relator term (`$e`) without a code, title in a subject heading (`610 $t`), form of Work (`380`), mode of issuance (`334`), terms (`$a`) in `336` through `338` (the codes are retained), portion, distinctive, and other variant title types (`246` 2nd indicator `0`, `2`, and `3`, all `517`), script of language note (`546 $b`), the relationship text, note, uniform title, report numbers and other number of a linking entry (`$i`, `$n`, `$s`, `$r`, `$u`, `$o`), the main series entry and the data source (`760`, `786`), a standard number of no named type (`024` 1st indicator `8`), the pages of a host given only as an enumeration (`773 $q`), former frequency (`321`, whose former status UNIMARC `326` cannot say; it stays out of the projection), "novel" literary form (`008/33` `f`, which returns as fiction `1`), or "specialized" audience (`008/22` `f`, which returns as adult `e`). "General" (`g`) and "adult" (`e`) stay distinct. Everything expressed by the model for which UNIMARC has a place round-trips.

### Writing

15. **Formats.** UNIMARC in ISO 2709 (UTF-8, `100 $a/26-29` `50`) and UNIMARC in the MARCXML layout (the same MARC21 slim `<record>`, which the schema allows. Leader/09 does not apply because UNIMARC declares UTF-8 in `100`).
16. **Where.** The "Export" menu on the Instance card gains UNIMARC and UNIMARC XML (`GET /equipe/acervo/instancia/{id}/marc?format=unimarc|unimarcxml`, file `elzevir-{id}-unimarc.mrc` or `.xml`), and the family selection gains "Export UNIMARC" (`/equipe/acervo/lote/marc?format=unimarc`, `elzevir-lote-unimarc.mrc`). `unimarcxml` also works for batches. The menu says what of that record UNIMARC has no place for, and the selection links to the page that says it for each record ([what a MARC export leaves out](marc-left-out.md)).
17. **Unchanged record.** A record read from UNIMARC whose model still matches its projection is exported as received, in UTF-8 (ISO 5426 is converted and `100 $a/26-29` becomes `50`). This is the same rule as MARC21, which is exported with the stored bytes.
18. **Record changed or created in Elzevir.** It goes through MARC21 export and the table (items 3 through 13).
19. **Fields the projection does not read.** For a record read from UNIMARC and later changed, original fields that no row of the table reads (local `9XX` fields, `4XX` links outside the table, control fields beyond `001` and `005`) are exported as received, in tag order. So is a field that the table reads now and did not when the record came, which its stored projection does not have: the host of an article brought before BIB-11 is not lost when the article is edited.
20. **Failure.** A record that cannot be written is omitted, with the reason, as with MARC21 export ([batch actions](batch.md), item 8).

## 2. Origin in Koha

Koha keeps records in only one family, chosen at installation (`marcflavour`), and does not convert between MARC21 and UNIMARC. There is no oracle for the table. It follows tag and subfield correspondences from UNIMARC Bibliographic (IFLA) and Koha's default frameworks for both families (`installer/data/mysql/en/marcflavour/*/mandatory/*_framework_DEFAULT.yml`), which define items (`952`↔`995`, item 10). Reading the character set from `100 $a/26-29` (`C4::Charset`) and positions 20 through 23 of the Leader also come from Koha.

## 3. Tests

- **Lossless round trip** (task criterion): the 200 records from the staff export become UNIMARC records. Each is read, exported again, and read again. The model is the same, and the fields and Leader of the exported UNIMARC are identical to those read. The first generation differs only in the ISBD punctuation placed by the MARC21 writer before `$e`, which UNIMARC does not have.
- **MARC21 → UNIMARC:** of the same 200 records, the test lists each record that loses data, with the reason from item 14 (29 records, mostly because of relator terms). Any other differing record fails.
- Linking entries: each relation both ways, a full description, a publication of any shape, embedded fields, and a projection stored before the entries were read.
- Unit: inverted names, title, subject with thesaurus, item, `100 $a` and `105 $a`; reading `702` and `712`, NSB and NSE markers, and local `$2`.
- Database integration: an imported UNIMARC record is exported as received in ISO 2709 and XML. An ISO 5426 record is exported as UTF-8. An edited record goes through the table and retains local field `930`. Batch in UNIMARC XML.

## 4. Deviations

- `003` goes to `801 #3 $b` (item 4), which has a different meaning in UNIMARC.
- `$1` (real-world object) and `$0` read as `$0` (from agencies that copy the MARC21 subfield) are undefined subfields in UNIMARC `7XX`.

## 5. Outside this version

- `102 $a` with the ISO 3166 country code (the MARC ↔ ISO table is absent from the repository).
- Coded fields for non-textual material (`110` serials, `115` through `128`, `135`) and `007`.
- UNIMARC/A authorities.
- Exporting the whole catalog as UNIMARC from the command line (`elzevir export`), and UNIMARC export in the OPAC.
