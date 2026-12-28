# Citation and interchange formats (v0)

> Status: v0, task 4.9. Based on [doc 03](../../architecture/03-reconstruction-strategy.md), Phase 4, task 4.9, [interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §11, [listing](listing.md), items 33 to 36, [OAI-PMH](../opac/oai-pmh.md), item 16 (Dublin Core), and [digital deposit](../repository/deposit.md). Task criterion: **the Instance exports in all four formats**.

An Instance can be exported in RIS, BibTeX, MODS, and Dublin Core for reference managers (Zotero, Mendeley, EndNote) and other catalogs. All four come from the MARC21 record the exporter already writes, as in Koha, with one conversion rule for staff and the OPAC.

## 1. Behavior

### Where

1. **Staff:** the "Export" menu on the Instance card ([listing](listing.md), item 33) gains RIS, BibTeX, MODS, and Dublin Core. `GET /equipe/acervo/instancia/{id}/citacao?format=ris|bibtex|mods|dc` requires a staff session.
2. **OPAC:** the record page gains "Save record," a menu (`<details>`, with no JavaScript) with the same four formats. `GET /record/{id}/export?format=ris|bibtex|mods|dc` is public. An Instance hidden from the OPAC or missing returns 404, as on the record page ([OPAC visibility](opac-visibility.md), item 3).
3. Missing `format` or unknown format returns 400. The record comes as an attachment:

   | Format | File | Type |
   |---|---|---|
   | RIS | `elzevir-{id}.ris` | `application/x-research-info-systems` |
   | BibTeX | `elzevir-{id}.bib` | `application/x-bibtex` |
   | MODS | `elzevir-{id}-mods.xml` | `application/mods+xml` |
   | Dublin Core | `elzevir-{id}-dc.xml` | `application/xml` |

   All in UTF-8 (`charset=utf-8`).
4. The source is the MARC21 export record ([listing](listing.md), item 35), read back in; in the OPAC, with the fields every public copy has ([what the public does not see](opac-visibility.md), item 11b). A record that cannot be written as MARC returns 500 with the reason in staff and 404 in the OPAC, with no detail for the visitor.

### Digital deposit

5. If the Instance has a published deposit ([deposit](../repository/deposit.md), stage 4a), the stable deposit page address is included in the record: `UR` in RIS (after `856` entries), `url` in BibTeX (when the record has no `856 $u`), `<location><url>` in MODS, and `dc:identifier` in Dublin Core. The address is absolute and uses the requested host, like BIBFRAME IRIs ([complete BIBFRAME](complete-bibframe.md), item 28b): `https://{host}/repository/{depósito}` (`http` only without secure cookies). A host with a character that cannot occur in a hostname is excluded and the record is exported without the address. Draft or withdrawn deposits and deposits for hidden Instances are excluded.

### RIS

6. CRLF-terminated `XX  - valor` lines, in this order, as in `C4::Ris::marc2ris` with MARC21:
   - `TY` from the leader: position 06 `a` with 07 `m` gives `BOOK`; `a` with 07 `a`, `c`, or `d` gives `GEN`; `a` with `b` or `s` gives `SER`; `a` with `i` gives `DATA`; otherwise from 06: `c` and `d` give `MUSIC`, `e` and `f` `MAP`, `g` `ADVS`, `i` and `j` `SOUND`, `k` and `r` `ART`, `m` `DATA`, `o` and `p` `GEN`, `t` `MANSCPT`, any other value `GEN`;
   - `AU` for each `100`, then each `700`: with first indicator `1` (surname), use `$a` without spaces after commas or periods, without trailing punctuation, and without the period after words of two or more letters, followed by `, $b` when `$b` exists. With another indicator, use `$a` as is;
   - `ED` with `$a` from each `110`, `111`, `710`, and `711`;
   - `TI` with `245 $a` without trailing punctuation (`/ : ; .`) and, if there is a `$b`, `: ` and `$b` without that punctuation;
   - `T2` with `490 $a` from the first `490`, without trailing punctuation;
   - `SN` with `020 $a` from the first `020` and `SN` with the first nine characters of `022 $a` from the first `022`;
   - `AV` with `050 $a $b` and `U1` with `082 $a $2`, from the first of each;
   - from publication, the first `264` or, if absent, the first `260`: one `PY` per `$c` (the four-digit year followed by `///` and the remainder, or `0000///` and the text if there is no year), then `CY` with the `$a` values and `PB` with the `$b` values, each stripped of trailing punctuation and joined by `, `;
   - `KW` with each keyword from `600`, `610`, `611`, `630`, `650`, `651`, and `653` to `658`, without duplicates: from `600`, the name as in `AU`; from the others, every letter subfield or `2` through `4`, excluding `$i` and `$w`, without trailing punctuation;
   - `N1` with notes `500` through `535` (the subfields Koha reads from each), joined by `; `;
   - `N2` with `$a` and `$b` from each `520`, joined by `; `;
   - `UR` with `$u` from each `856`, and the deposit (item 5);
   - `ER  - ` ends the record.
7. Lines with no value are omitted (Koha writes an empty `AU  - ` for names with indicator `2` and `ED  - ` for fields without `$a`).

### BibTeX

8. One `@book{` entry keyed by the Instance number, like `C4::Record::marc2bibtex` with MARC21 and no additional fields. Each field is on a line, `\tnome = {valor}`, separated by `,`, in order: `author` (the first `$a` of the first `100`, `110`, `111`, `700`, `710`, and `711`, joined by ` and `), `title` (`245 $a`), `editor` (`260 $f`), `publisher` (`264 $b`, otherwise `260 $b`), `year` (`264 $c`, otherwise `260 $c`, otherwise `260 $g`), `series` (`490 $a`), `address` (`264 $a`, otherwise `260 $a`), `edition` (`250 $a`), `note` (`500 $a`), and `url` (`856 $u`, otherwise the deposit). Empty fields are omitted. Values are exported as they are in the record, as in Koha.
9. A brace `{` or `}` in a value is preceded by `\` to avoid closing the field prematurely (Koha does not escape it).

### MODS

10. One MODS 3.1 document (`<mods version="3.1">` in namespace `http://www.loc.gov/mods/v3`), following the rules of Koha's `MARC21slim2MODS3-1.xsl` for the following, in its order:
    - `titleInfo` from `245` (`nonSort` from the characters specified by the second indicator, `title`, `subTitle` from `$b`, `partNumber` from `$n`, `partName` from `$p`); `type="alternative"` from `246` and `740`; `type="uniform"` from `130`, `240`, and `730`;
    - `name` from `100`, `700` (`personal`), `110`, `710` (`corporate`), `111`, `711` (`conference`), with `namePart`, date in `namePart type="date"`, `role` with `creator` in `1XX` tags, and `roleTerm` from `$e` (text) and `$4` (`marcrelator` code);
    - `typeOfResource` from leader 06, with `collection="yes"` when leader 07 is `c` and `manuscript="yes"` for manuscript types;
    - `genre` from `655`;
    - `originInfo`: country from `008/15-17` (`marccountry`), place, publisher, and date from `260` or, if no `260`, from `264` with second indicator `1`; date from `008/07-10` when different; `edition` from `250 $a`; `issuance` (`monographic` or `continuing`) from leader 07;
    - `language` from `008/35-37` and `041 $a` fields;
    - `physicalDescription` with `extent` from `300`;
    - `abstract` from `520`, `tableOfContents` from `505`, `targetAudience` from `521`;
    - `note`: statement of responsibility (`245 $c`), `500`, and other `5XX` notes read by the XSL;
    - `subject` from `600`, `610`, `611`, `630`, `650`, `651`, and `653`, with authority from the second indicator (`lcsh`, `mesh`, …, or `$2`), and `$v`/`$x` as `topic`, `$y` as `temporal`, and `$z` as `geographic`;
    - `classification` from `050` (`lcc`), `060` (`nlm`), `080` (`udc`), `082` (`ddc`, with edition), and `084` (`$2`);
    - `relatedItem type="series"` from `440`, `490` (first indicator `0`), `800`, `810`, `811`, and `830`;
    - `identifier` from `020` (`isbn`), `022` (`issn`), `024` (`isrc`, `ismn`, `upc` by indicator), and `010` (`lccn`);
    - `location` with `url` from each `856 $u` and from the deposit (item 5);
    - `accessCondition` from `506` and `540`;
    - `recordInfo`: `recordContentSource` from `040 $a`, `recordCreationDate` from `008/00-05`, `recordChangeDate` from `005`, `recordIdentifier` from `001` (with `source` from `003`), and `languageOfCataloging` from `040 $b`.
11. Trailing punctuation is removed as in the XSL (`chopPunctuation`: `. : , ; /` and trailing space).

### Dublin Core

12. Simple Dublin Core from OAI-PMH ([OAI-PMH](../opac/oai-pmh.md), item 16): one `oai_dc:dc` document, like Koha's `format=oaidc`.

### "Cite" in the OPAC (W4-11, part 1)

13. **On the record.** The record page has "Cite", a link to `GET /record/{id}/cite`: a page with the ABNT reference of the Instance ([catalog card](catalog-card.md), items 4 to 14d), written by the same rule as the staff's, and the four formats of item 3 to download. It is a link and a page, not a dialog, so it works without JavaScript and has an address. It answers as the record page does: 404 for a record that the reader does not see, and the kept record's address for one merged into another. A record that cannot be written as MARC answers 404.
14. **Language.** The words of the reference are Portuguese whatever the page's language, as the format is Brazilian; the text is marked `lang="pt"` so that a screen reader reads it so.
15. **Copy.** "Copy" copies the reference as formatted text, the title in bold, and as plain text, and says that it did; a browser that refuses is told, with what to do. The button shows only where the browser can copy: the text can always be selected. The page tells the reader to check the reference against the work, since it is as good as the record.
16. **On a list.** A published list ([lists](../opac/lists.md), item 12) has "Cite these titles", `GET /listas/{id}/cite`, and so has a list in "My lists", `GET /conta/listas/{id}/cite`, for its owner and those it is shared with: one reference for each title of the list that the OPAC shows, on every page of it, in alphabetical order (item 14e of the card), with "Copy all". The page says how many titles have no reference because their record cannot be written. Whoever does not see the list gets 404.
17. **Never kept.** The page is sent with `no-store`: it gives today as the day of access, and shows what this reader may see.
18. **Nothing is counted or stored.** Who cited what is reading data, and Elzevir does not write it anywhere.
19. **To a telephone.** The page of one record also has a QR code with the record's address, and the address in words beside it. Elzevir draws the code itself, black on white in every theme so that a camera reads it, with nothing asked of another site. A list has no code. It needs the public address of the OPAC to be known, as the reference's own address does; without it there is no code. Koha: `OPACDetailQRCode`, off in a new library and drawn in the browser; here it is always on that page, which only who asks for it opens.

## 2. Origin in Koha

`opac/opac-export.pl` (formats `ris`, `bibtex`, `mods`, and `dc`) and "Save record" in the OPAC (`opac-detail-sidebar.inc`, preference `OpacExportOptions`); `C4::Ris::marc2ris`, `C4::Record::marc2bibtex`, `C4::Record::marc2modsxml` (`MARC21slim2MODS3-1.xsl`), and `C4::Record::marc2dcxml` (`MARC21slim2OAIDC.xsl`). In staff, Koha exports via `catalogue/export.pl` with the same converters. Intentional differences:

- **Fixed formats.** The four always appear. There is no `OpacExportOptions`, `RisExportAdditionalFields`, or `BibtexExportAdditionalFields`. EndNote, ISBD, and MARC-8 are excluded.
- **RIS:** no empty lines (item 7), and `TY  - GEN` if the leader yields no type (Koha omits `TY` for books whose bibliographic level is outside the table).
- **BibTeX:** braces are escaped (item 9).
- **MODS:** only the parts in item 10 (the XSL also has cartography, `007`, `form`, `genre` from `008`, and related items `76X` through `78X`). Publication includes `264`, which the 2006 XSL does not recognize. `location` reads `856`, where Koha's XSL mistakenly reads `050` and never writes a URL.
- **"Cite":** Koha gives no ABNT reference; items 13 to 18 are specific to Elzevir.
- **Deposit:** the published deposit address (item 5) is specific to Elzevir.

## 3. Tests

- "Cite": the page of a record and of a published list, with a hidden record (404 alone, left out of the list), the order, a list of the patron for its owner, a sharee and a stranger, and the page in the other language with the reference still in Portuguese. `e2e/opac-cite.mjs` goes from the record to the copy by keyboard, on a phone's width, and reads the page without JavaScript.
- Unit tests per format with assembled records: each RIS line, each BibTeX field, each MODS element in item 10, punctuation, and edge cases (no `245`, no publication, leader without a type, braces).
- Snapshots (`insta`) of all four formats for records from the staff export of 200 records.
- Web: staff and OPAC routes, unknown format (400), hidden Instance in the OPAC (404), no staff session (redirect), and published deposit address.
