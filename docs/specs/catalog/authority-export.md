# Exporting authorities (v0)

> Status: v0, item `W3-12` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), finding P2-AUT-01. Part 1: MARC21 from the command line, and the round trip. Part 2: RDF and the staff screen. Part 3: the scenario recorded on the oracle. Criterion: **exporting and importing into an empty library reproduces the same authorities, variant forms and links, and the comparison with the oracle's export of the same authorities is a recorded scenario**.

The authority file is the library's own work: names told apart, variant forms gathered, terms chosen. Until now it had a way in ([universal import](universal-import-v4.md), [the switch](authority-merge.md)) and no way out: the catalog export writes the heading each record carries, not the authorities. MARC21 stays at the boundary: the core knows agents, subjects, variant forms and links, and this export writes them as records.

## 1. Behavior

### The command

1. `elzevir export-authorities --data-dir DIR [--output FILE] [--format marc21|marcxml] [--class CLASS]... [--agency CODE]` writes the authority file, to a file or to standard output. The count goes to standard error. It takes the data directory's lock, as every role does ([command line](command-line.md), item 10), and writes nothing in the database.
2. `--format marc21` (the default) is ISO 2709 in UTF-8; `--format marcxml` is a MARCXML collection.
3. `--class` keeps only the authorities of a class and may be repeated: `person`, `family`, `organization`, `meeting`, `title`, `period`, `topic`, `place`, `genre-form`. Without it, every class goes out. A link to an authority of a class left out keeps the number of its target.
4. `--agency` is the MARC organization code that numbers the authorities Elzevir made (item 9), `Elzevir` when absent. It must not have parentheses or control characters.
5. The authorities are read 1,024 at a time, so memory use does not grow with the file.
6. A record that does not fit in ISO 2709 or whose stored original cannot be read is named on standard error with the reason and left out; the others go on. The exit code is 0, as in the catalog export.

### What goes out

7. **Authorities with a record** ([universal import](universal-import-v4.md), "Confirmation of independent authorities"; [the switch](authority-merge.md), item 36), in the order they were stored: one record each, with the key it came with (`001` the number, `003` the agency).
8. **Authorities without a record**, which cataloguing and catalog imports made: every agent, then every subject. An agent and a subject that are the same name (same kind, same heading, same links, the subject without subdivisions or title) are **one** record, because an authority record of a name serves both uses. Uncontrolled index terms ([local subjects](local-subjects.md), item 3) are not authorities and stay out. Authorities no Work uses go out too.
9. **Numbers of the second group.** `003` is the agency of item 4 and `001` is `agent-` or `subject-` with the authority's number here. When a record of the first group already has that key, `-1` is added until it is free.
10. **One key, one record.** Two records from two installations may have the same agency and number. The one stored first keeps the key; the other goes out under the agency of item 4 as `record-` with its number, and its first key goes to a `035 $a`.

### How a record is written

11. **From its original.** A record with a MARC21 original (ISO 2709, MARCXML, mnemonic text or a row of Koha's `auth_header`) keeps its fields, in their order, notes and fields Elzevir does not read included, and only what differs from the model is rewritten:
    - the `1XX`, when the authority was renamed: the heading's subfields are written again and the others stay;
    - a `4XX` more for each variant form the authority gained (from merges, [authority merge](authority-merge.md), item 5), after the ones it has;
    - each `5XX` that is a link: `$0` holds the key of the record it leads to, and the heading follows that authority when it was changed here;
    - `008/11` and `040 $f`, when the subject gained a thesaurus;
    - `001`, `003` and the leader's coding (UTF-8), when they differ.
12. **Koha's `$9`.** In a `5XX`, `$9` is the `authid` of the target in one Koha. It goes out as `$0` with the target's key, also when the relation's qualifiers (`$w`, `$i`) kept the switch from storing it as a link. A `$9` that names no record is dropped: the heading stays as text.
13. **From the model.** An authority without a record, or whose original is UNIMARC or a table, is written with:
    - leader `nz`, encoding level `o` (incomplete), and `008` with the export's date, an established heading, and the fill character in every position Elzevir does not know;
    - `040 $a` and `$c` with the agency of the record, and `$f` with the subject's thesaurus;
    - the heading in `100`, `110`, `111`, `130`, `148`, `150`, `151` or `155`, cut into its subfields as the catalog export cuts it;
    - its variant forms as `4XX`, its links as `5XX` with `$0`, and its sources as `670`;
    - the identifiers its headings carry in the catalog: an address as `024 7_ $a … $2 uri`, with `$1` when it names the entity itself and `$0` when it names a record; a control number with its agency as `035 $a`; anything else as `024 8_ $a`. The authority format has no `$0` or `$1` in the `1XX`.
14. **The thesaurus** goes in `008/11` when the format has a code for it (`a` lcsh, `b` lcac, `c` mesh, `d` nal, `k` cash, `r` aat, `s` sears, `v` rvm), else `z`, and always in `040 $f`.

### What the import reads now

15. For the round trip, the MARC21 authority import ([universal import](universal-import-v4.md)) reads `040 $f` as the thesaurus of the record's subject. `008/11` alone is not read: Koha writes `a` there in every record it makes. An authority imported before this version is still recognized as unchanged.
16. A `5XX` that names no record by one `$0` with its agency, or whose qualifiers Elzevir does not interpret, no longer stops the import: it stays in the original and the review counts it among the fields not projected, as the switch does ([authority merge](authority-merge.md), item 38). A `$0` that names a record neither in the file nor in the library still stops it.

### Renaming a name with parts

17. An agent's or subject's name keeps where each of its parts starts (dates, titles, subordinate units). A rename now moves the parts that end the new name as they ended the old one, and forgets the others, so an exported `1XX`, `6XX` or `7XX` no longer cuts the new name where the old one had its dates.

## 2. Origin in Koha, and the differences

`tools/export.pl` and `misc/export_records.pl` with `record_type=auths` (`Koha::Exporter::Record`): the stored `auth_header.marcxml` of each authority, as ISO 2709 or MARCXML, for all, one `authtypecode`, or a range of `authid`.

- `--class` is the `authtype` option: Koha's types are, by default, one for each `1XX` tag.
- `$9` of a `5XX` becomes `$0` with the agency (item 12). `$9` means something only inside the Koha that wrote it, and Koha itself gives new numbers when it imports the file.
- `003` is always there, because `$0` needs an agency.
- The heading in use here goes out, not the one of the last import.

## 3. Edge cases

1. An authority without variants or links: `1XX` and the control fields.
2. A merged heading equal to the authorized form, or to a variant the record has: not repeated.
3. A name with a title (`$t`) or with subdivisions is a subject only, and keeps its subfields.
4. A subject heading with subdivisions: `$v`, `$x`, `$y`, `$z` by their kinds.
5. A record whose agent was merged and whose subject was not: the agent's heading is the authorized form and the subject's becomes a variant.

## 4. Tests

- App: the mapping (each rewrite of item 11, `$9`, the generated record of each class, identifiers, thesaurus).
- Store: `crates/elzevir-store/tests/authority_export.rs`: the round trip in an empty library (the second export equals the first), Koha's records, merges and renames, repeated keys, classes, small batches.
- CLI: `crates/elzevir/tests/cli.rs`.
- Measure (2026-12-21, development build, container of 4 cores): 150,606 authorities, 100,000 of them agents and half of these paired with their subject, in 3.5 s.

## 5. Out of this version

- RDF and the staff screen (part 2), the oracle scenario (part 3).
- Reading `024` and `035` of an imported authority as identifiers: item `W3-13`.
- Koha's range of `authid` and `dont_export_fields`. The range splits a large file by numbers that mean nothing outside one installation; selection by search comes with the screen. Leaving fields out would break the round trip this item promises.
- Files over 8,192 records or 8 MiB go back in only by the switch or by parts: the limit is the review's ([universal import](universal-import-v4.md)), not the export's.
