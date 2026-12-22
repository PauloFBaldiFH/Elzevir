# Linking entries: the relations of MARC21 `760` to `787`

> Status: v0, item `W3-11` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Part a, this version: the MARC21 and UNIMARC fields read into relations and written back, the pass over the records already stored, and search. Part b (items 13 to 18): the link to the record in the catalog and the list of cords. Part c (items 19 to 21): the family, the OPAC and the subscription (the cord in the family, "Continued by" in the OPAC, a closed subscription that points to its successor).

A serial changes its name, splits, merges with another or absorbs it. MARC21 says so in the **linking entry fields**: `780` names what came before and `785` what came after, each with the title, the publication, the ISSN and the control number of the other record. The other fields of the block name a translation, a supplement, another physical form. Elzevir kept them only in the original record, so no screen, search or RDF knew that one title continues another.

`773` and `774` (a host and its parts) have their own spec, [parts and host](parts-and-host.md). `775` (another edition) was already a relation ([complete BIBFRAME](complete-bibframe.md), item 29, part 5d) and is unchanged.

## 1. Model

1. **One `bf:relation` for each field**: a `bf:Relation` with its `bf:relationship` from the Library of Congress `relationship` list and the other resource described in place, as `775` has it. This is the form of the LC conversion (`marc2bibframe2`, `ConvSpec-760-788-Links.xsl`). A relation whose other resource is not in the catalog is complete: it keeps the text of the source, and nothing is created for it.
2. **What each field relates.** The LC conversion makes a Work of every one. Elzevir differs for the two fields that relate manifestations of one content, which the ontology itself puts on the Instance (`bf:issuedWith` has the domain `bf:Instance`).

   | MARC21 | Relationship | Between |
   |---|---|---|
   | `760` main series | `series` | Works |
   | `762` subseries | `subseries` | Works |
   | `765` original language | `translationof` | Works |
   | `767` translation | `translatedas` | Works |
   | `770` supplement or special issue | `supplement` | Works |
   | `772` supplement parent | `supplementto` | Works |
   | `773` host, `774` part | `partof`, `part` | Instances ([parts and host](parts-and-host.md)) |
   | `775` other edition | `otheredition` | Works |
   | `776` additional physical form | `otherphysicalformat` | Instances |
   | `777` issued with | `issuedwith` | Instances |
   | `780` preceding, `785` succeeding | by the second indicator (item 3) | Works |
   | `786` data source | `datasource` | Works |
   | `787` other relationship | `relatedwork` | Works |

3. **The second indicator of `780` and `785`** chooses the relationship. The LC conversion gives `2` and `3` the general term, and one term to "absorbed" and "absorbed in part". The list has a term for each, so Elzevir keeps them apart, and an edited record goes out with the indicator it came with.

   | | `780` | `785` |
   |---|---|---|
   | `0` | `continuationof` | `continuedby` |
   | `1` | `continuedinpart` | `continuedinpartby` |
   | `2` | `replacementof` | `replacedby` |
   | `3` | `replacementinpartof` | `replacedinpartby` |
   | `4` | `mergerof` | `absorbedby` |
   | `5` | `absorptionof` | `absorbedinpartby` |
   | `6` | `absorptioninpartof` | `splitinto` |
   | `7` | `separatedfrom` | `mergedtoform` |
   | `8` | | `continuedby` ("changed back to") |
   | other | `precededby` | `succeededby` |

4. **A merger or a split into several titles** is one relation for each field, in the order of the record. The LC conversion joins the `785 _7` fields into one relation, the last as the result and the others as `bf:mergedWith`. The order says the same, and each field keeps its own relation, which can be linked, edited and written back alone.
5. **The description of the other resource.** The title from `$t`, then the uniform title `$s` as a second title; the author from `$a`; and on its Instance the edition `$b`, publication `$d`, series `$k`, physical description `$h`, ISSN `$x`, ISBN `$z`, CODEN `$y`, report number `$r`, standard technical report number `$u`, other number `$o`, each control number `$w` as written with its agency, and notes `$n`. For `776` and `777` the other resource is the Instance itself, with the author as its statement of responsibility. On the relation go the related parts `$g` and the relationship text `$i`, as in `773`. The LC conversion puts the ISSN on the Work; Elzevir puts it on the Instance, where it keeps every ISSN.
6. **What stays in the original record only:** the first indicator (print or hide the note), `$7`, `$6`, `$8` and `$5`, which are MARC coding, and `$c`, `$e`, `$f`, `$j`, `$m`, `$p`, `$q`, `$v`, `$3` and `$4`, which are rare in these fields. A field with neither a title nor a number names nothing: it gives no relation and also stays in the original record.

## 2. MARC21 export

7. **From the original.** As for every list ([MARC21 mapping](marc21-mapping.md), section 1.5, item 4), an entry whose relation did not change goes out as the original field, byte for byte, with its indicators and the subfields of item 6. This also holds for a field whose relation a new field would say with another tag: a `787` with a title alone says what a `740` says, and stays a `787`.
8. **A new or changed entry** is written with first indicator `0` and, in this order, `$i $a $t $s $b $d $k $h $x $z $y $r $u $o $w $n $g`. The second indicator of `780` and `785` is that of item 3, `0` for the two general terms and for "changed back to". For the other fields it is blank, or `8` when there is a relationship text.
9. **By generation.** A record written by item 8 and read again gives the same relations.
10. **A related Work known by its title alone** (`relatedwork`) is written as `740`, as before.
10a. **UNIMARC** entries `411` to `488` are read and written through the MARC21 fields of item 2, by the table of [UNIMARC](unimarc.md), item 9a.

## 3. Records already stored

11. **A pass over the kept source records**, in the schema migration that comes with this version. Without it the export would take the fields out of every record imported before, since the original record would say what the catalog does not. Each stored Work and Instance gets the relations its source records say and it does not hold, after the statements it has. Nothing already described changes, and only the fields of this spec are read, so a relation from another field that a cataloger removed does not return. A Work with several records gets the relations of them all. A changed Work and its Instances get a new version, so the OPAC's pages and the OAI-PMH datestamps follow, and are indexed again. A record read from UNIMARC keeps its original and a MARC21 projection of it, made by the version that read it: the projection first gains the entries of the original it lacks, so the record still goes out as it came. The pass is one transaction with the change of version: interrupted, it leaves the database as it was, and run again, it finds nothing to add. A record deleted before it and restored after gets the same, as it comes back ([deleting and restoring](record-bin.md), item 13a).

## 4. Search

12. **A title finds what came after it, and what came before.** The titles of the resources in `780` and `785` are searched as other titles of the record, as Koha's `Title` index holds both fields. The titles of the other linking entries are not, as in Koha: a supplement is not found by its parent's name.

## 4a. The link to the catalog

13. **The link is found when it is read, and never stored.** The description stays the only source. An index keeps the numbers each entry gives (`work_link_keys`, `instance_link_keys`), and the writer replaces the rows of an entity in the transaction that writes its statements; its migration builds the whole index from the stored statements. So the order in which records arrive does not matter, a record that leaves turns the entries that name it into text, one that returns is found again, and none of this changes another record or its version. The index is not catalog data, and an import's digest does not cover it.
14. **What a number names.** The numbers of an entry are tried in order: each control number `$w` by the rule of a host's ([parts and host](parts-and-host.md), item 8), then the ISSN, then the ISBN, normalized as record matching has them. An ISSN or ISBN names a record when only one Work has it, or only one Instance for an entry between Instances. The first number that names something decides, and an entry that names its own record is not a link. A title is never enough: it is shown as text.
15. **The other way round.** A record also has the relations that other records say of it, with the inverse relationship of the table, after its own. When both say it, it shows once, as the record itself says it: same record at the other end, same side in time.

    | Said | Read from the other record |
    |---|---|
    | `continuationof`, `continuedinpart` | `continuedby`, `continuedinpartby` |
    | `replacementof`, `replacementinpartof` | `replacedby`, `replacedinpartby` |
    | `mergerof` | `mergedtoform` |
    | `absorptionof`, `absorptioninpartof` | `absorbedby`, `absorbedinpartby` |
    | `separatedfrom` | `splitinto` |
    | `precededby` | `succeededby` |
    | `translationof`, `supplementto` | `translatedas`, `supplement` |
    | `otheredition`, `otherphysicalformat`, `issuedwith` | the same |
    | `relatedwork`, `datasource` | `relatedwork` |

    The table is read in both directions. Series and subseries are not in it: they have [their own specification](series.md).
16. **The list of cords** ([cord list](cord-list.md)) of a Work and of an Instance has a line for each link, after its other relations, with the relationship in words, the entry's own words (`$i`) when it has them, and the related parts. A line whose record is in the catalog goes to it.
17. **The chain of a title** is every title before and after a record, the earliest first, with the record itself in its place: the relations of item 3 followed from Work to Work on each side, and those a cataloger made with "continuation of". Each Work appears once, so a circle ends. A title that is not in the catalog appears as text, and the chain does not go past it. A side has at most 100 titles.
18. **Hidden records.** The OPAC names a record hidden from it by its title alone, without a link, as a host ([parts and host](parts-and-host.md), item 24).

## 4b. The screens

19. **The family.** The Work and the Instance blocks of the canvas have a line for each link, after their fields and in place of the ontology's raw statement: the relationship, or the entry's own words (`$i`), and the other title. A title of the catalog opens its family; one that is only described shows its author, its publication and its numbers, by which it can be looked for. When the serial had more than two titles, the Work also shows its **title history**: the whole chain in order, with "this title" in its place. The lines are read when the family opens, so the listing keeps its fixed number of queries ([listing](listing.md), item 11).
20. **The OPAC.** The record has the same lines and the same history, each title opening its record: "Continued by: Revista da Costa", in Portuguese "Continua como". They are read for each request, like the hosts, so a title that arrives shows without changing the pages of the others.
21. **The subscription.** Its page has the history of its title. A closed subscription also says "This title continues as" the title that continued it: the first later title with an open subscription, with a link to it for who may open subscriptions, else the first later title.

## 5. Origin in Koha

- `koha-tmpl/intranet-tmpl/prog/en/xslt/MARC21slim2intranetDetail.xsl` and its OPAC twin: the display of `765`, `770`, `772`, `775`, `776`, `777`, `780`, `785` and `787`, with a label for each second indicator (items 2 and 3).
- `etc/zebradb/marc_defs/marc21/biblios/biblio-koha-indexdefs.xml` and the search field mappings: `780` and `785` in `Title`, `Title-former`, `Title-later` and `Related-periodical`; `$w` in `Record-control-number` (item 12).

## 6. Proof

- `crates/elzevir-app/tests/marc_linking.rs`: each field and each second indicator read; an unedited record back byte for byte; one entry edited, the others untouched; a new record written, read and written again; a field that names nothing.
- `crates/elzevir-app/src/unimarc/tests.rs`: the UNIMARC entries both ways.
- `crates/elzevir/tests/linking_search.rs`: a serial that changed its name twice is found by its earlier and later titles, and not by its supplement's; a catalog stored by the version before gains the relations, the search and a new version of each record, exports every record byte for byte, and a second pass adds nothing; an interrupted pass changes nothing; a record read from UNIMARC gains its relations and goes out as it came. `measure_the_pass_over_a_large_catalog` (run by hand) times the pass.
- `crates/elzevir-store/tests/links.rs`: a serial renamed twice, imported in both orders; each inverse; what a number names; circles, mergers and splits; a record that leaves and returns; the index after an edit and built whole; the list of cords.
- `crates/elzevir/tests/title_history.rs`: the chain of a serial renamed twice in the family, in the OPAC, with a hidden title and one that is not in the catalog, and on the page of the closed subscription.

## 7. Out of scope

- Moving a subscription to the title that continued it: the staff opens the new one.
- `580`, the note that says a complex link in words: it stays a note of its own.
- `880`, the same entry in another script: it stays in the original record, as for every field.
