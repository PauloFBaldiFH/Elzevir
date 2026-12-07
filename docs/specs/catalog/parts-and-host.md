# Parts and host

> Status: v0, task 9.5 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, item A19 of the [cutover gaps](../migration/gaps.md) inventory). Part a: this spec. Part b: the model, MARC21 import and export of `773` and `774`, and RDF, in two steps: b1 `773` and the index of links (items 1 to 11, 13 to 16), b2 `774` and RDF (items 12, 17 and 18). Part c: the staff screens and commands. Part d: the OPAC, search and the API. Part e: the proof against Koha. Criterion: **the 3 records of the copy with `773` link to their hosts and export back byte for byte; a host shows the same parts as Koha's component list**.

A library often catalogs a piece of a larger resource: an article in a journal issue, a chapter in a collected book, one volume of a set, a recording on an album. MARC21 says so in the part's record with a **host item entry** (`773`): the host's title, author, publication and control number, and where in the host the part is (`$g`, "v. 12, n. 3, p. 45-60"). A host record can list its parts with **constituent unit entries** (`774`). Koha reads `773` in two places. The part's detail page shows "In:" with the host (`host-item-entries` in `MARC21slimUtils.xsl`), and the host's detail page can list its parts, "Components" (`Koha::Biblio::get_marc_components`), when `ShowComponentRecords` allows. Before this task Elzevir kept `773` and `774` only in the original record: they came back on export but no screen, search or RDF knew about them.

**What the oracle copy has** (read on 2026-12-07, counts only): 3 records with `773` and none with `774`. Two have `773` first indicator `1` (do not display), second indicator `8`, two `$w` naming records of another catalog (agency `DE-627`), `$g`, `$q` and `$7`, and no `$t`. One has `773` first indicator `0`, second blank, with `$t` (a journal title), `$d` and `$x` (an ISSN), and no `$w`. None of the three hosts is in the copy. Preferences: `UseControlNumber` off, `ShowComponentRecords` `nowhere`, `MaxComponentRecords` 300, `EasyAnalyticalRecords` off, `ComponentSortField` `title`, `ComponentSortOrder` `asc`.

## 1. Behavior

### The model (part b)

1. **What a host link is.** An Instance is contained in a host Instance: BIBFRAME's `bf:partOf` (inverse `bf:hasPart`) between two Instances, in the `bf:Relation` form Elzevir already uses for series ([series](series.md), item 2), with the relationship `partof` ("contained in") of the LC relationship list. The link belongs to the Instance, not to the Work: a chapter is contained in one edition of a book, and an article in one issue of a journal. A Work that is part of another Work (`bf:partOf` between Works, [complete BIBFRAME](complete-bibframe.md), item 6d) is another statement and stays as it is.
2. **Each host entry** of an Instance has, in order:
   - the **host's description**, an inline `bf:Instance`: title, the name of its main author, edition, publication, series, ISSN, ISBN and the control numbers (`bf:Local`, with the agency as `bf:assigner`) that identify it;
   - the **place in the host** (`bf:part`), free text such as "v. 12, n. 3 (2019), p. 45-60", at most 2,000 characters, or none.

   When the description's control numbers name an Instance of this catalog (item 8), the entry is **linked** to it, and screens, search and RDF use that Instance. The link is an index that the writer derives from the description each time the part, or a record whose control number it names, is written; it is never a second source. So an entry always says what its host is, even when the host is not in the catalog or leaves it, and a record exports as it came.
3. **Several hosts.** An Instance has at most 20 host entries, in the order the cataloger gives (an article reprinted in a collection is in the journal and in the collection). Koha's "In:" shows every `773`, and its host lookup takes the first one that links; Elzevir keeps every one.
4. **What is refused** by the staff command (item 22). An Instance as its own host, a host whose own chain of hosts reaches the part (a cycle), the same host twice in one Instance, an empty description (no title and no control number), and an entry over the limits of item 2 or 3. The refusal names the entry. An imported entry that would link an Instance to itself, close a cycle or repeat a host stays unlinked, with its description.
5. **A host's parts** are not stored on the host: they are the Instances whose entries name it, plus those its own `774` entries name (item 12). So the host's version does not change when a part's `773` is linked, and nothing on the host can disagree with its parts.
6. **Deleting a host.** Elzevir has no command that deletes an Instance yet. When a host leaves the catalog, only the link goes: each part keeps its entry with the description (item 2), as Koha's part keeps its `773` text when the host is deleted.

### MARC21 import (part b)

7. **Control numbers.** Each stored record keeps the control number (`001`) and agency (`003`) it came with in an index, so that a link can find it. This is the key Koha searches as `Control-number`.
8. **`773` with `$w`.** Each `$w` of the field, in order, names a host: `(AGENCY)NUMBER` or `NUMBER`. A host is the one stored record whose control number is `NUMBER` and whose agency is `AGENCY`; when there is none, the one stored record whose control number is `NUMBER`, whatever its agency, as Koha's second try does (`get_marc_host` drops the agency and searches again). The first `$w` that finds exactly one record links the entry. With no unique match the entry keeps the description of item 10 with every `$w` as a control number. Koha tries only the first `$w` that has the library's own agency or no agency; Elzevir tries each one, since a record from another catalog often carries the host's number in several agencies (the copy's two records do).
9. **`773` without `$w`.** It keeps the description of item 10. It is not linked by title: Koha's `get_marc_host` does not link it either (only `$0` and `$9` with `EasyAnalyticalRecords`, outside this phase), and a title is not an identifier.
10. **The description** from a `773`: title `$t` (with `$s`, the uniform title, as a variant), the main author's name `$a`, edition `$b`, publication `$d`, series `$k`, ISSN `$x`, ISBN `$z`, other identifiers `$o`, physical description `$h`, the control numbers `$w`, a note `$n`, and the relationship text `$i`. The place in the host is `$g`. `$q` (enumeration and first page) is kept as the place's coded form when `$g` is absent, otherwise it stays in the original record only. `$7`, `$6`, `$8` and the indicators stay in the original record only: they are MARC coding, not description.
11. **Late links.** When a record is stored (by import or by the staff form) and its control number is one that an entry's control numbers name (item 8, same rules), that entry is resolved again in the same transaction, and the part's version rises when its link changes. A record that loses or changes its control number has its parts resolved again the same way. So the order in which a host and its parts are imported does not matter.
12. **`774`.** Each `774` of a host becomes a `bf:relation` of the host Instance in the form of item 2, with the relationship `part` ("contains") of the LC relationship list, the part described as in item 10 and the place from its `$g`. When its `$w` names a stored record by item 8, that record is listed among the host's parts and shows the host in its "In:", with no change to the part's own description or record. The links of `774` are indexed apart from those of `773` and resolved by the same rules, late links included (item 11); a `774` that names an Instance the host is already part of, by either field, would close a cycle and stays unlinked (item 4). A part named both by its own `773` and by its host's `774` is listed once.
13. **The copy.** The three records of the copy keep descriptions: their hosts are not in it. The two records with `$w` keep the two control numbers and the place; the third keeps the journal's title, publication and ISSN.

### MARC21 export (part b)

14. **From the original.** As for every list ([MARC21 mapping](marc21-mapping.md), section 1.5, item 4), an entry that the original record's `773` maps to exactly reuses that field without change: indicators, `$7`, `$q` and any other subfield stay. So a record whose entries were not edited exports its `773` byte for byte, linked or not.
15. **Place changed.** An entry whose host is unchanged and whose place changed rewrites only `$g` in its original field.
16. **New or changed entry.** An entry is written from its description as `773`, first indicator `0`, second blank (`8` with a relationship text), in the order of Koha's `generate_marc_host_field` (MARC21): `$i` the relationship text, `$a` the main author, `$t` the title, `$b` the edition, `$s` the uniform title, `$d` the publication, `$k` each series, `$h` the extent, `$x` each ISSN, `$z` each ISBN, `$o` each other identifier, `$w` each control number as `(AGENCY)NUMBER`, `$n` each note, then `$g`. `$7` is MARC coding and is not written. When the staff form links a host (part c), it fills the description from the host as `generate_marc_host_field` does: `$a` the main entry without `$9`, `$4` and `$e` (`$j` instead of `$e` for a meeting), `$t` the title without `$c` and without its non-filing characters, the edition, uniform title, publication, series, ISSNs and ISBNs, and `$w` with the host's control number and agency, which Koha adds only with `UseControlNumber` and Elzevir always adds when the host has one, since the link needs it.
17. **`774`.** An entry of item 12 goes back to its original `774` byte for byte, rewrites only `$g` when only its place changed (item 15), or is written as a new `774` with the description's subfields in the order of item 16.

### RDF (part b)

18. Each entry of an Instance is written as it is stored: a `bf:relation` with `bf:relationship` `partof` (or `part` for item 12), `bf:associatedResource` the inline `bf:Instance` description, and `bf:part` the place. A linked entry adds, derived when the RDF is written, `bf:partOf` the host Instance's IRI on the part and `bf:hasPart` each part's IRI on the host, whichever of the two fields links them. Reading RDF back keeps the `bf:relation` statements and skips `bf:partOf` and `bf:hasPart` whose object is an Instance of this catalog, since the index derives them; any other object is kept as before.

### Staff screens and commands (part c)

19. **"In:".** The visited Instance's block in the staff canvas shows, for each entry, "In:" (or the entry's relationship text) with the host's title as a link to the host's record (a description shows its title, author and publication as text), then the place. An entry without a title shows its control numbers.
20. **Parts.** A host Instance's block shows "Parts (N)" with its parts sorted by title, ascending, as Koha's default `ComponentSortField` and `ComponentSortOrder`, each with its place and a link to its record. At most 300 are listed, Koha's `MaxComponentRecords` default; beyond that, "N more parts" links to a catalog search for this host's parts. Elzevir always shows the parts: Koha's `ShowComponentRecords` defaults to `nowhere`, which leaves a host silent about its parts.
21. **Editing.** The Instance form has a "Contained in" field with one row per entry: the host, chosen by title, identifier or record number among the catalog's Instances (the dialog that already finds a record), or a description written in the row (title, author, publication, ISSN, ISBN); and the place. Rows can be added, removed and reordered. Saving sends `catalog.set_hosts` with the Instance's `row_version` and the whole list.
22. **`catalog.set_hosts`** replaces the Instance's entries in one transaction, raises its version and reindexes it. Refusals, nothing written: item 4 (422 on the row), an unknown host (404 on the row), and a stale version (409). The audit log records the command and the Instance's history shows "Contained in".
23. **"New part".** A host Instance's block has "New part", which opens record creation with a "Contained in" row already naming this host, as Koha's "New child record" does (`generate_marc_host_field` with `cataloguing/addbiblio.pl`).

### OPAC, search and API (part d)

24. **Record page.** The OPAC record shows the "In:" of item 19, the host's title linked to its record when the host is visible in the OPAC and as text otherwise, and the parts of item 20 that are visible in the OPAC. Both are read for each request, like the copies ([OPAC search and record](../opac/search-and-record.md), item 9), so a host's new part or new title shows without changing the cached fields of either record.
25. **Search.** Each part's index document holds the title of each of its hosts (linked or described), searched by keyword and by a "Host item" field, as Koha's `Host-item` index holds `773 $a` and `$t`. A change to a host's title, edition or publication reindexes its parts. The "N more parts" link of item 20 searches for the host's record number.
26. **API.** The record in `/api/v1` carries its entries (host record number or description, and place) and, for a host, the number of its parts.

## 2. Origin in Koha

- `Koha::Biblio::get_marc_host`, `get_marc_host_only`, `get_marc_relatedparts_only`, `get_marc_hostinfo_only`: the `$w` rule and its second try (item 8), and the plain-text host when nothing links (items 9 and 10).
- `Koha::Biblio::get_marc_components` and `get_components_query`: the parts of a host by control number (`UseControlNumber` on: `773 $w` equal to the host's `001`, with `003`, limited to Leader 07 `a` or `b`) or by title (`UseControlNumber` off: the `Host-item` index, `773 $a` and `$t`, against the host's `245 $a`), sorted by `ComponentSortField` and `ComponentSortOrder`, at most `MaxComponentRecords`.
- `Koha::Biblio::generate_marc_host_field` (MARC21): the new `773` of item 16.
- `host-item-entries` in `MARC21slimUtils.xsl`: the "In:" line, its label from the second indicator and `$i`, and `$d`, `$g` and `$n` after the title.
- `catalogue/detail.pl` and `opac/opac-detail.pl` (`ShowComponentRecords`, `MaxComponentRecords`), and the Zebra index definitions (`biblio-koha-indexdefs.xml`: `773 $a` and `$t` in `Host-item`, `773 $w` and `774 $w` in `Record-control-number`).
- Tests: `t/db_dependent/Koha/Biblio.t` (`get_components_query`, `generate_marc_host_field`, `get_marc_host`).

## 3. Parity and deviations

The model, screens and search are an area with discretion. MARC export is parity-required: an unedited record comes back byte for byte (item 14). Differences from Koha, by design:

1. **Stored links.** Koha searches for the host and the parts each time a page is drawn. Elzevir links when a record is written (items 8, 11 and 12) and reads the link. Both find the same host for a `$w` that names exactly one record.
2. **Every `$w`.** Koha tries only the first `$w` with the library's agency or none; Elzevir tries each `$w` (item 8).
3. **Parts by title.** With `UseControlNumber` off, Koha lists as parts the records whose `773 $a` or `$t` contains the host's title as a phrase, which can gather records of another host with the same words. Elzevir lists only linked parts (item 9). The proof of part e compares Koha's list with records whose `773` names the host by control number and by title, so both modes give the same parts.
4. **Display flag.** Koha hides the "In:" line of a `773` with first indicator `1`. The indicator is MARC coding and stays in the original record (item 10); Elzevir shows every entry that has a title or a control number. In the copy the two records with first indicator `1` have neither a title nor a linked host, so neither system shows a host title for them.
5. **Parts always shown** (item 20), where Koha's default is `nowhere`.

## 4. Proof (part e)

27. **The copy.** The 3 records of the copy import with the descriptions of item 13, export back byte for byte, and the OPAC shows "In:" for the one with a title, as Koha does, and nothing for the other two, as Koha does.
28. **Koha's component list.** A fictional host with fictional parts, written by a recorder in `tools/koha-parity/` with a fictional agency (never the library's `MARCOrgCode`), is stored in Koha and indexed, and Koha's `get_marc_host` for each part and `get_marc_components` for the host, with `UseControlNumber` on and off, are recorded with the records' MARC. The VM is then restored: the records removed from the database and the index, and the counters reset. A test imports the same records into Elzevir and checks that each part links to the same host and that the host lists the same parts in the same order.

## 5. Out of scope

- Koha's easy analytical records (`EasyAnalyticalRecords`: an Item attached to a host record by `773 $0` and `$9`) and item groups, outside Phase 9 (doc 03).
- Koha's "Show volumes" link for sets and series (`get_marc_volumes`, `800`, `810`, `811` and `830 $w`), which searches instead of linking.
- The other linking entries (`760` to `787` other than `773`, `774` and `775`), which the copy does not have.
- UNIMARC host and part links (`461` and `463`), which the [UNIMARC](unimarc.md) projection does not carry yet.
- A tree of hosts: "In:" shows the direct host, and a host's host is one click further.
