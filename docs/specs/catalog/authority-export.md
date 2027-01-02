# Exporting authorities (v0)

> Status: v0, item `W3-12` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), finding P2-AUT-01. Part 1: MARC21 from the command line, and the round trip. Part 2: RDF (items 18 to 24) and the staff screen (items 25 to 30). Part 3: the scenario recorded on the oracle (§4). Criterion: **exporting and importing into an empty library reproduces the same authorities, variant forms and links, and the comparison with the oracle's export of the same authorities is a recorded scenario**.

The authority file is the library's own work: names told apart, variant forms gathered, terms chosen. Until now it had a way in ([universal import](universal-import-v4.md), [the switch](authority-merge.md)) and no way out: the catalog export writes the heading each record carries, not the authorities. MARC21 stays at the boundary: the core knows agents, subjects, variant forms and links, and this export writes them as records. RDF is the other way out: the same model in the vocabulary the Library of Congress publishes its own authority file in, for the catalogues and tools that read linked data.

## 1. Behavior

### The command

1. `elzevir export-authorities --data-dir DIR [--output FILE] [--format marc21|marcxml|turtle|rdfxml] [--iri-base URL] [--class CLASS]... [--agency CODE]` writes the authority file, to a file or to standard output. The count goes to standard error. It takes the data directory's lock, as every role does ([command line](command-line.md), item 10), and writes nothing in the database.
2. `--format marc21` (the default) is ISO 2709 in UTF-8; `--format marcxml` is a MARCXML collection; `--format turtle` and `--format rdfxml` are MADS/RDF (items 18 to 24) and need `--iri-base`, where the IRIs of the library's own resources start, as in the catalog export.
3. `--class` keeps only the authorities of a class and may be repeated: `person`, `family`, `organization`, `meeting`, `title`, `period`, `topic`, `place`, `genre-form`. Without it, every class goes out. A link to an authority of a class left out keeps the number of its target.
4. `--agency` is the MARC organization code that numbers the authorities Elzevir made (item 9), the library's own when absent (item 4a). It must not have parentheses or control characters. RDF names those authorities by their IRI instead.
4a. **The code of the library (evolution roadmap item `W4-18`).** The library says once which MARC organization code signs its records (`staff.catalog.organization_code`; Koha: `MARCOrgCode`; [policy choices](../operations/policy-choices.md), item 122), a text of up to 40 characters under the rule of item 4. It starts empty, and while it is empty the authorities Elzevir made go out under `Elzevir`, as before, and nothing else is signed. With a code, the command and the screen (item 28) start from it, and whoever exports may still type another. It also signs the **catalog records made here**, in every way out that writes the whole record (the catalog export in MARC21, UNIMARC and RDF, copies by OAI-PMH, SRU, Z39.50 and the API): the code goes in `040 $a` and `$c`, and in `003` when the record has a control number. A record that came from a file, another catalog or a deposit was made by somebody else and is never signed, and a record that already names its agency keeps it. The code is written as the record leaves and changes nothing stored, so a new code holds for the next export. `OSt`, the code Koha installs, belongs to nobody: the switch brings it as no code.
4b. **The number of the record.** A record with no control number, whoever made it, goes out with the library's own: its number in Elzevir in `001` and the code of item 4a in `003`, as an article already names its host (`$w`, [parts and hosts](parts-and-host.md), item 16). It is written as the record leaves, like the code, and a record that has a `001` keeps it. That is how a record that comes back after being corrected elsewhere finds its place ([record matching](record-matching.md), item 5a), and how a union catalog that harvests by OAI-PMH, SRU or Z39.50 knows it again. A library without a code has no way to say whose number it is, so nothing is written. Koha writes none unless `autoControlNumber` is on ([DEV-0084](../../known-deviations.md)).
4c. **The day of the record.** A record made here leaves with the day it was made (`008/00-05`, `bf:creationDate`), read from the first line of its History, as Koha writes it. It is written as the record leaves, like the code, and a day the record already says stays. A record older than the History of its making goes without it, as before.
5. The authorities are read 1,024 at a time, so memory use does not grow with the file.
6. A record that does not fit in ISO 2709 or whose stored original cannot be read (MARC21 formats) is named on standard error with the reason and left out; the others go on. The exit code is then 3, and the file is replaced only when the new one is whole, as in the catalog's export ([command line](command-line.md), items 9d and 9e).

### What goes out

7. **Authorities with a record** ([universal import](universal-import-v4.md), "Confirmation of independent authorities"; [the switch](authority-merge.md), item 36), in the order they were stored: one record each, with the key it came with (`001` the number, `003` the agency).
8. **Authorities without a record**, which cataloguing and catalog imports made: every agent, then every subject. An agent and a subject that are the same name (same kind, same heading, same links, the subject without subdivisions or title) are **one** record, because an authority record of a name serves both uses. Uncontrolled index terms ([local subjects](local-subjects.md), item 3) are not authorities and stay out. Authorities no Work uses go out too.
9. **Numbers of the second group.** `003` is the agency of item 4 and `001` is `agent-` or `subject-` with the authority's number here. When a record of the first group already has that key, `-1` is added until it is free.
10. **One key, one record.** Two records from two installations may have the same agency and number. The one stored first keeps the key; the other goes out under the agency of item 4 as `record-` with its number, and its first key goes to a `035 $a`.

### How a record is written

11. **From its original.** A record with a MARC21 original (ISO 2709, MARCXML, mnemonic text or a row of Koha's `auth_header`) keeps its fields, in their order, notes and fields Elzevir does not read included, and only what differs from the model is rewritten:
    - the `1XX`, when the authority was renamed: the heading's subfields are written again and the others stay;
    - a `4XX` more for each variant form the authority gained (from merges, [authority merge](authority-merge.md), item 5, or the old form of a corrected heading, [authorities](authorities.md), item 46, or typed on its page, item 107), after the ones it has;
    - a field more for each note and fact the library wrote of it ([authorities](authorities.md), item 115), after all the fields it has;
    - each `5XX` that is a link: `$0` holds the key of the record it leads to, and the heading follows that authority when it was changed here;
    - `008/11` and `040 $f`, when the subject gained a thesaurus;
    - `001`, `003` and the leader's coding (UTF-8), when they differ.
12. **Koha's `$9`.** In a `5XX`, `$9` is the `authid` of the target in one Koha. It goes out as `$0` with the target's key, also when the relation's qualifiers (`$w`, `$i`) kept the switch from storing it as a link. A `$9` that names no record is dropped: the heading stays as text.
13. **From the model.** An authority without a record, or whose original is UNIMARC or a table, is written with:
    - leader `nz`, encoding level `o` (incomplete), and `008` with the export's date, an established heading, and the fill character in every position Elzevir does not know;
    - `040 $a` and `$c` with the agency of the record, and `$f` with the subject's thesaurus;
    - the heading in `100`, `110`, `111`, `130`, `148`, `150`, `151` or `155`, cut into its subfields as the catalog export cuts it;
    - its variant forms as `4XX`, its links as `5XX` with `$0` and, for a broader or a narrower heading, `$w` `g` or `h`, and its sources as `670`;
    - its other notes and its facts, those of its record and those the library wrote, in the fields of [authorities](authorities.md), item 115;
    - the identifiers its headings carry in the catalog: an address as `024 7_ $a … $2 uri`, with `$1` when it names the entity itself and `$0` when it names a record; a control number with its agency as `035 $a`; anything else as `024 8_ $a`. The authority format has no `$0` or `$1` in the `1XX`.
14. **The thesaurus** goes in `008/11` when the format has a code for it (`a` lcsh, `b` lcac, `c` mesh, `d` nal, `k` cash, `r` aat, `s` sears, `v` rvm), else `z`, and always in `040 $f`.

### RDF

18. **MADS/RDF, from the model alone.** Every authority of items 7 and 8 is one `madsrdf:Authority`, in the same order. The stored MARC record is not consulted, as in the catalog's BIBFRAME export: a field Elzevir does not read or a qualified `5XX` that only the original holds goes out in MARC21 and not here, and an original that cannot be read stops nothing.
19. **Its IRI** is `BASE/authorities/agents/N`, after the agent it names, or `BASE/authorities/subjects/N` when it names none. It does not change when the authority is renamed, nor with `--agency`.
20. **Its class** is the one of its heading: `PersonalName`, `FamilyName`, `CorporateName`, `ConferenceName`, `Title`, `Temporal`, `Topic`, `Geographic` or `GenreForm`; `ComplexSubject` for a subject with subdivisions, and `NameTitle` for a name with a title. The text is the `madsrdf:authoritativeLabel`. A name with parts has them as a `madsrdf:elementList`; a complex subject and a name with a title have their parts as a `madsrdf:componentList`, each with its class.
21. **Each variant form** is a `madsrdf:hasVariant` with a `madsrdf:Variant` of its own class, its `madsrdf:variantLabel` and its parts.
22. **What identifies it.** The key it came with (item 7, also when another record has it) is a `madsrdf:hasIdentifier`, with the agency as `madsrdf:idScheme` and the number as `madsrdf:idValue`. The identifiers of its record, or, without a record, of its headings (item 13), follow: an address of the entity itself is `madsrdf:identifiesRWO`, the address of another file's record is `madsrdf:hasExactExternalAuthority`, and anything else is a `madsrdf:hasIdentifier`.
23. **Each link** (item 11) is a `madsrdf:hasRelatedAuthority` to the IRI of the other authority, also when `--class` leaves that one out. A broader heading is a `madsrdf:hasBroaderAuthority` and a narrower one a `madsrdf:hasNarrowerAuthority` ([authorities](authorities.md), item 74). Any other link says only "see also", so its relation is the general one.
24. **The thesaurus** is a `madsrdf:isMemberOfMADSScheme` with a `madsrdf:MADSScheme` labelled with its code, and each source a `madsrdf:hasSource` with its `madsrdf:citationSource`. The other notes go out as [authorities](authorities.md), item 117, says.

### The staff screen

25. **`/equipe/acervo/autoridades/exportar`**, "Export authorities", is a screen of the Authorities hub for who may catalogue, as the hub's other work lists. No session: sign-in page. Without the permission: the refusal page that names it. It only reads: nothing is written, so there is no confirmation and nothing in the History.
26. **By class.** The form opens with the nine classes of item 3 ticked, which is the whole file. With some of them, the file is that of `--class`; with none, the form says to choose one.
27. **What a search found.** The list of authorities ([authorities](authorities.md), items 33 to 41) leads to the form with its search and its tab, for who may export. The form then says how many agents or subjects the search finds, and the file has all of them, not only the page shown, in the order of the list. An authority the search named as a subject brings the agent it goes out with (item 8), and each goes out once.
28. **Format and code.** MARC21, MARCXML, Turtle and RDF/XML, each with one line on what it is for, and the organization code of items 4 and 4a. The IRIs of the RDF start as those of the record's own BIBFRAME export: the configured base, else the address the form was opened at. The file is `elzevir-authorities-` with the day and the format's extension.
29. **Nothing is left out in silence.** The file is written on the server before the first byte is sent, to a temporary file that is deleted when it is closed, so its size is known and a failure is a message and not a file cut short. When an authority cannot go out (item 6), the form names the first 20 with the reason, and a button exports the others. No authority of what was chosen, a code that cannot be one and a search that cannot be read are said on the form, with the choices kept.
30. **Two at a time.** A third export, while two are being written or sent, is refused with that reason. Memory use does not grow with the file (item 5); a search reads only the numbers of what it found.

### What the import reads now

15. For the round trip, the MARC21 authority import ([universal import](universal-import-v4.md)) reads `040 $f` as the thesaurus of the record's subject. `008/11` alone is not read: Koha writes `a` there in every record it makes. An authority imported before this version is still recognized as unchanged.
16. A `5XX` that names no record by one `$0` with its agency, or whose qualifiers Elzevir does not interpret, no longer stops the import: it stays in the original and the review counts it among the fields not projected, as the switch does ([authority merge](authority-merge.md), item 38). A `$0` that names a record neither in the file nor in the library still stops it.

### The identifiers of a record (item `W3-13`)

31. **`024` and `035` are identifiers of the authority.** The MARC21 authority import and the switch read them besides the `$0` and `$1` a `1XX` may carry, up to 50 a record. They are shown with the authority's other identifiers ([authorities](authorities.md), item 16) and go out in RDF (item 22). In MARC21 the record's own fields go out as they came (item 11).
    - `035 $a` with its agency, such as `(DLC)n 79021164`, names a record of another file. The record's own key (item 10) is not repeated.
    - `024 7_` with `$2 uri` or a web address in `$a` is that address: of the entity itself when the field has `$1`, else of a record.
    - `024 7_` with `$2` `viaf`, `wikidata`, `isni`, `orcid` or `gnd` is a number of that dataset, kept as its address: `49225309` of VIAF is `http://viaf.org/viaf/49225309`. The first four identify the entity itself and `gnd` a record.
32. **One spelling.** An address of those five datasets is kept in one form, whatever the scheme, the `www.` and the final slash it came with, and two identifiers are compared in that form.
33. **What is not read** stays in the original and counts among the fields not projected: a number that its dataset does not write (a letter in a VIAF number, an ISNI or ORCID whose check character is wrong), a source Elzevir does not know, `024 8_`, a control number without its agency, a cancelled one (`$z`), and a field that says more than the number (`$q`, `$c`, `$d`). UNIMARC authorities keep theirs in the original.
34. **An identifier links, and never stops an import.** A heading of the catalog, from the same installation, whose `$0` or `$1` is an identifier of one record takes that record's authority, whichever came first ([universal import](universal-import-v4.md)), as it does by the record's key. When two records carry the identifier, when the heading is of another class, or when its identifiers name different records, the heading stays as typed. Only a record's own key still refuses a use that does not fit it. Two records with one identifier both come in: they are likely one ([authority merge](authority-merge.md), item 17).
35. **An authority imported before this version** is still recognized as unchanged, and does not gain the identifiers of its fields by being imported again.

### Renaming a name with parts

17. An agent's or subject's name keeps where each of its parts starts (dates, titles, subordinate units). A rename now moves the parts that end the new name as they ended the old one, and forgets the others, so an exported `1XX`, `6XX` or `7XX` no longer cuts the new name where the old one had its dates.

## 2. Origin in Koha, and the differences

`tools/export.pl` and `misc/export_records.pl` with `record_type=auths` (`Koha::Exporter::Record`): the stored `auth_header.marcxml` of each authority, as ISO 2709 or MARCXML, for all, one `authtypecode`, or a range of `authid`.

- `--class` is the `authtype` option: Koha's types are, by default, one for each `1XX` tag.
- `$9` of a `5XX` becomes `$0` with the agency (item 12, [DEV-0011](../../known-deviations.md)). `$9` means something only inside the Koha that wrote it, and Koha itself gives new numbers when it imports the file.
- `003` always has an agency, because `$0` needs one (DEV-0012).
- The heading in use here goes out, in the links to the authority too (DEV-0013).
- The screen is `tools/export.pl`, which Koha gives to `tools: export_catalog`; here it follows the permission of the authorities' other lists. What the search found replaces Koha's range of `authid`. Koha's authority page also saves one authority at a time: here, a search for its heading does.
- RDF has no counterpart in Koha, whose authorities leave only as MARC.

## 3. Edge cases

1. An authority without variants or links: `1XX` and the control fields.
2. A merged heading equal to the authorized form, or to a variant the record has: not repeated.
3. A name with a title (`$t`) or with subdivisions is a subject only, and keeps its subfields.
4. A subject heading with subdivisions: `$v`, `$x`, `$y`, `$z` by their kinds.
5. In RDF, an agent and a subject with the same number stay two resources (item 19).
6. A record whose agent was merged and whose subject was not: the agent's heading is the authorized form and the subject's becomes a variant.
7. The same number twice in one record, in a `024` and in the `1XX`, or in two spellings: once.

## 4. Tests

- App: the mapping (each rewrite of item 11, `$9`, the generated record of each class, identifiers, thesaurus).
- App, RDF: `crates/elzevir-app/src/rdf/authority_tests.rs`, the whole Turtle of each case, and RDF/XML.
- Store: `crates/elzevir-store/tests/authority_export.rs`: the round trip in an empty library (the second export equals the first), Koha's records, merges and renames, repeated keys, classes, small batches, and the RDF read back by the catalogue's own Turtle reader, with every link leading to a resource of the file.
- Oracle: `tools/authority-merge-recorder/record_export.pl` creates 12 fictional authorities in Koha 26.05.06, in a transaction rolled back at the end: the eight classes Koha has a type for, a name-title, a subdivided topic, a `5XX` with qualifiers, a `$9` that names no record, and a record without `003` in a library without `MARCOrgCode`. It writes the rows as Koha stored them, Koha's own export in ISO 2709 and MARCXML, and the export after a rename (`crates/elzevir-store/tests/data/koha-authority-export*`, recorded 2026-12-21). `crates/elzevir-store/tests/authority_export_koha/mod.rs` reads the rows with the switch and exports: the MARCXML is Koha's byte for byte once DEV-0011 and DEV-0012 are applied to it, in ISO 2709 the nine records they do not touch are Koha's byte for byte, before and after the rename, and `--class` keeps what `authtypecode` keeps.
- CLI: `crates/elzevir/tests/cli.rs`.
- Screen: `crates/elzevir/tests/entries/authorities.rs` on a running server: the entry in the hub, the classes, a search of more than one page, each refusal, the authorities left out, and who sees none of it.
- Another reader (2026-12-21): the 606 authorities of the 200 staff records of the Koha fixture, read with rdflib 7.6.0, give the same graph in Turtle and in RDF/XML (4,147 triples), and every class and property written is in the MADS/RDF ontology of the Library of Congress.
- Measure (2026-12-21, development build, container of 4 cores): 150,606 authorities, 100,000 of them agents and half of these paired with their subject, in 3.5 s.

## 5. Out of this version

- Reading authorities from MADS/RDF. The round trip this item promises is the MARC21 one, which keeps the notes Elzevir does not read; the RDF is for others to read.
- Naming these IRIs in the catalog's BIBFRAME export, whose agents and subjects are blank nodes unless a heading has an IRI of its own.
- Reading the `010` of an imported authority, and the identifiers of a UNIMARC one.
- Koha's range of `authid` and `dont_export_fields`. The range splits a large file by numbers that mean nothing outside one installation; classes and searches select by what the authorities are. Leaving fields out would break the round trip this item promises.
- Files over 8,192 records or 8 MiB go back in only by the switch or by parts: the limit is the review's ([universal import](universal-import-v4.md)), not the export's.
