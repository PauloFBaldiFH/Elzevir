# Local subjects and uncontrolled index terms

> Status: v0, task 9.3 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, gap G8 of the [cutover gaps](../migration/gaps.md)). Part a: the model, MARC import and export, RDF and the staff form. Part b: the proof against Koha, recorded on a fictional catalog and checked on the oracle copy (subject search and export). Criterion: **a subject search finds the 115 and 21 records of the copy as Koha's subject search does; each of them exports back to its original `690` or `653` byte for byte**.

A library describes what a book is about with headings from a thesaurus (`650` and the other `6XX` fields), and many Brazilian libraries also add their own terms: words of a local collection, of the town, or of a course, which no thesaurus has. MARC21 has two places for them. `653` is an **uncontrolled index term**: a word or phrase taken from no list. `690` is a **local subject**, a field MARC21 leaves to each library, which Koha's default frameworks define like a `650`. Koha indexes both as subjects and shows both under "Subject(s)", so a reader who clicks one finds the other records with it. Before this task the Elzevir read neither, so a subject search missed those records and the switch dropped the terms from the Work.

**What the oracle copy has** (counted on 2026-12-06, counts only): 115 records with `690` (140 fields, each with only `$a`, both indicators blank; 4 of them end with a period) and 21 records with `653` (71 fields, each with only `$a`; second indicator always blank; first indicator blank in 56, `0` in 13 and `1` in 2).

## 1. Behavior

### The model (part a)

1. **What they become.** Each local subject and each uncontrolled index term is a subject of the Work (`bf:subject`), like a `650`, in the same list and in the record's field order. Nothing about them lives on the Instance or in a separate list, so search, facets, the OPAC, the staff catalog, the citation formats and the RDF export take them as they take any subject.
2. **Local subject.** Its source is the code `local`, "Locally assigned term", of the LC list of subject heading and term source codes (`id.loc.gov/vocabulary/subjectSchemes/local`), kept as a subject's thesaurus is kept. It is a controlled heading of the library's own list, so it is linked, shared between Works and suggested in the staff form like any other subject.
3. **Uncontrolled term.** It is marked **uncontrolled** and has no source: a source names a list, and an uncontrolled term comes from none. An uncontrolled subject with a source is refused by the command ("an uncontrolled term has no source"). It has no subdivisions and no name parts. Two Works with the same uncontrolled term share it, as two Works with the same `650` share their heading; an uncontrolled term and a heading of the same words and kind with no source stay two subjects.
4. **Kind.** A local subject is a topic. An uncontrolled term has the kind its `653` second indicator gives, as LC's conversion does (`ConvSpec-600-662.xsl`): blank or `0` a topic, `1` a person, `2` an organization, `3` a meeting, `4` a period, `5` a place, `6` a genre or form.

### MARC21 import (part a)

5. **`690`.** Read like a `650`: the heading is `$a` followed by the subdivisions `$v`, `$x`, `$y` and `$z` with ` -- `, in field order, and `$0` and `$1` are its links. Its source is `$2` when the field has one, and `local` otherwise. The indicators carry nothing.
6. **`653`.** Each `$a` is one uncontrolled term, in order, as in LC's conversion; `$0` and `$1` are the links of each. The first indicator (the level: no level, primary, secondary) has no place in BIBFRAME and is not kept in the model (as for `650`), but the original field keeps it (item 8).
7. **Punctuation.** The heading drops final punctuation as every heading does, so "Cultura." and "Cultura" are one subject in search, facets and display, and Koha's OPAC shows the term without the period too (`chopPunctuation` in `MARC21slim2OPACDetail.xsl`).

### MARC21 export (part a)

8. **From the original.** As for every list ([MARC21 mapping](marc21-mapping.md), section 3, item 4), a subject that the original record's field maps to exactly reuses that field without change: indicators, final period and any other subfield stay. So a record whose subjects were not edited exports its `690` and `653` byte for byte. `653` and `690` are part of the list of subject fields, so a subject removed in the staff form removes its field.
9. **New or changed.** A local topic is written as `690` with both indicators blank, its heading and subdivisions as in a `650`, its links, and no `$2`. A local subject of another kind is written in its own `6XX` tag with second indicator `7` and `$2 local`. An uncontrolled term is written as `653` with first indicator blank, second indicator by its kind (item 4, a topic blank), `$a` and its links. A `653` with several `$a` whose subjects change is written again as one `653` per term.

10. **UNIMARC.** A `653` is a UNIMARC `610` (uncontrolled subject terms, the level kept) and a `690` a `606` with `$2 local`, and back ([UNIMARC](unimarc.md)). UNIMARC keeps fields in tag order, so a local subject comes back among the topical subjects, before a place it followed; and a `610` comes back as an uncontrolled topic, since UNIMARC does not say which kind of term it is.

### RDF (part a)

11. **Writing.** An uncontrolled term is its class (`bf:Topic`, `bf:Person`…) and also `bflc:Uncontrolled`, with its `rdfs:label` and no `bf:source`, as LC's conversion writes a `653`. A local subject has `bf:source` with `bf:code "local"`, as any subject with a thesaurus.
12. **Reading.** A subject node of type `bflc:Uncontrolled` is read back as uncontrolled, and its source, if any, is ignored.

### The staff form (part a)

13. **Uncontrolled.** Each subject row has an "Uncontrolled" box next to its source. Checking it with a source filled is refused at the row ("An uncontrolled term has no source"). A local subject is a row with the source `local`, and is suggested as the row is typed like any heading; an uncontrolled term is not suggested, since a suggestion is a heading to choose from a list.

### Already existing records (part a)

14. **Backfill.** A store migration reads the source record of each Work (the first Instance with one, as the other backfills do). When the Work's subjects are still exactly those its source record gave before this task, they are replaced by the full list in field order, with the local and uncontrolled ones in their place. When the Work's subjects were edited, the local and uncontrolled ones it does not hold yet are added after them, so running the backfill again adds nothing. Each Work changed this way gets a new `row_version` and is indexed again.

### Proof (part b)

15. **Search.** Koha's subject search is the proof, in two parts:
    - **Recorded, in the repository.** A fictional catalog of 24 records (`tools/local-subjects-recorder/fictional.py`) has `690` with a final period, a subdivision and a `$2` source, `653` with every second indicator and several `$a`, and controlled headings sharing their words. It was imported into the oracle, and 19 subject searches of the Koha OPAC (`idx=su` words and `idx=su,phr` phrases) were recorded with `tools/advanced-search-recorder/record.pl` into `crates/elzevir/tests/data/koha-local-subjects.tsv`. The fictional records were then removed from the oracle. `crates/elzevir/tests/local_subjects_search.rs` imports the same file and requires the same records for each search, and all 19 match.
    - **On the copy (2026-12-06, counts only).** The copy uses Zebra. Its 115 records with `690` and 21 with `653` have 112 distinct terms (the `690 $a` and each `653 $a`). For each term, Koha's `su,phr` search and the Elzevir's subject phrase search (SRU `dc.subject adj`) were compared on the copy imported into a scratch Elzevir on the oracle VM. For 79 terms the records are the same. For the other 33 the Elzevir finds every record Koha finds, plus 1,318 records that have the same words with another ending in a subject heading (singular and plural, such as a `650` in the plural for a `653` in the singular). Koha's phrase search does not stem and the Elzevir's does ([search](search.md), item 2), as for the other indexes. No record is found only by Koha. Every one of the 136 records is found by at least one of its own terms. The copy, the terms and the scratch catalog stayed on the VM and were removed afterwards.
16. **Export.** Each of the 115 and 21 records, imported and exported, gives its `690` and `653` fields byte for byte. On the copy (2026-12-06) all 136 records export byte for byte, whole. The fictional catalog of item 15 exports byte for byte in `local_subjects_search.rs`, and Koha exports its subject fields unchanged.

## 2. Edge cases

1. A `690` with `$2 larpcal` has the source `larpcal`, not `local`.
2. A `690` with only `$9` (no `$a`) gives no subject, as a `650` without a heading.
3. A `653` with three `$a` gives three subjects; the record exported unchanged keeps the one field; a record whose second term is removed writes two `653`.
4. A `653` with second indicator `1` ("Silva, Maria") is a person, uncontrolled, with no name parts.
5. "Cultura." in a `690` and "Cultura" in another record's `690` are one local subject; each record exports its own form.
6. A staff edit that adds a source to an uncontrolled term is refused, and the record is not saved.
7. An RDF file with a `bflc:Uncontrolled` topic that also has `bf:source` reads it as uncontrolled, without the source.
8. A Work whose subjects were edited after import keeps its edits, and the backfill only appends what is missing.
9. A subject phrase finds headings whose words differ only by ending (`Contrato` finds `Contratos`), which Koha's subject phrase search does not. This is the stemming of every Elzevir word field ([search](search.md), item 2), kept because the extra records are relevant (item 15).

## 3. Origin in Koha

- Zebra indexes `653$a` in `Subject` and `Index-term-uncontrolled`, and the whole `653` and `690` fields in `Subject` (`etc/zebradb/marc_defs/marc21/biblios/biblio-koha-indexdefs.xml`).
- The OPAC lists every `6XX` but `655` under "Subject(s)", each a link to `su:` with its `$a` (`MARC21slim2OPACDetail.xsl`), with final punctuation chopped.
- The copy's frameworks define `653 $a` and `690 $a $b $d $e $v $x $y $z $2 $9`, with `690 $a` linked to the authority type `TOPIC_TERM` in two of them; no record of the copy has `$9` in a `690`.

## 4. Out of this version

- The level of a `653` and of a `650` (first indicator), which has no BIBFRAME property.
- `691` to `699`, which the copy does not use.
- A separate facet or index for uncontrolled terms: they are subjects, as in Koha's `Subject` index.
