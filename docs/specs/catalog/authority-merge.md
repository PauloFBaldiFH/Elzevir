# Merging authorities, duplicates and usage (v0)

> Status: v0, task 9.4 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, A18), after the catalog UX review. It follows the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md), §7 (merging) and §16.3, and extends [authorities](authorities.md). Part a: merge two agents or two subjects of the same class. Part b: likely duplicates in a staff worklist. Part c: usage counts, unused authorities, linking typed headings in a batch, and standalone Koha authorities in the switch. Criterion: **a merge leaves no record pointing at the removed authority, and the OPAC and search show the kept heading after reindexing; a merge on the oracle gives the same linked records as Koha's; the duplicate list finds every repeated heading the 9.0 count reports**.

An agent (`bf:Agent`) or a subject is one row that every Work naming it shares ([authorities](authorities.md), item 1). Importing and cataloguing create a new row for each heading they do not find, so one person can end up as two rows ("Silva, Ana" and "Silva, Ana, 1950-"). Renaming one to the other's heading is refused, because joining them is a merge ([authorities](authorities.md), items 3 and 13). This task adds that merge, finds the pairs that need one, and tidies the authorities no Work uses.

## 1. Behavior

### Merge (part a)

1. **Command.** `catalog.merge_authorities` (`CatalogCommand::MergeAuthorities(AuthorityMerge { pair, from_version, into_version })`) merges the authority `from` into the authority `into`, where `pair` is `MergedPair::Agents { from, into }` or `MergedPair::Subjects { from, into }`, so an agent and a subject cannot be paired. `into` is kept and `from` is removed. Both versions are the ones the screen read. The answer names the kept authority and the Works whose links changed.
2. **Same class.** Two agents merge only when they have the same kind (person, family, organization, meeting), and two subjects only when they have the same kind (topic, place, period, genre/form, or an agent kind). The class decides the MARC tag and the BIBFRAME class, so a different kind is refused (`CatalogRefusal::MergeKindDiffers`). For subjects, the thesaurus, the subdivisions and the uncontrolled mark ([local subjects](local-subjects.md), item 3) may differ: `into` keeps its own. Merging an uncontrolled term into a controlled heading is how a typed term gets its authority.
3. **Links move in place.** In one transaction, every contribution that names `from` names `into`, and every subject entry of a Work that names `from` names `into`. Each keeps its position, its role, its main-entry mark and the identifiers it carries (`$0`, `$1`), as Koha keeps the field in its place (`merge should not reorder too much`, `t/db_dependent/Authority/Merge.t`).
4. **A Work that names both.** When a Work already names `into` in the same way, the link to `from` is removed instead of doubled: for an agent, a contribution with the same role (relator); for a subject, any subject entry. The link that stays is the one with the lower position. It gets the identifiers of the removed link it lacks, and the main-entry mark when the removed link had it. An agent named in two different roles keeps both contributions. The other links keep their order.
5. **Variant form.** The heading of `from`, and its own variant forms, become variant forms of `into` (`agent_variants` and `subject_variants`, §10 of the interaction spec), after the ones `into` already has, without repeating a form `into` has as heading or variant. A variant is only a name: it carries no class or thesaurus of its own.
6. **Independent authority record.** When `from` has an independent authority record ([universal import v4](universal-import-v4.md), "Confirmation of independent authorities") and `into` has none, the record moves to `into`. When both have one, the merge is refused (`CatalogRefusal::MergeBothHaveRecords`), because the two records' identities would need a review first.
7. **The removed authority.** `from` is deleted after its links moved. The merge records the pair in `authority_merges` (class, removed id, kept id and the audit entry of the merge), so a link to the removed authority's block answers with a redirect to the kept one instead of 404. The audit log keeps the command and the removed heading. The block's path (`/equipe/acervo/autoridade/{id}/campos`, `/equipe/acervo/assunto/{id}/campos`) of a removed authority answers 301 to the kept one's.
8. **Versions and index.** `into` gets a new `row_version`. Every Work that named `from` or `into` gets a new `row_version`, and every Instance of those Works gets a new `row_version` and a reindexing effect, as a rename does ([authorities](authorities.md), item 3). An open Work form cannot write the old list back, the OPAC cache keyed by version shows the kept heading, and search finds the records by it.
9. **Search by a variant.** The index writes an agent's or subject's variant forms into the same field as its heading (contributors or subjects, [search](search.md), item 2), so a search for the removed heading still finds the records, now under the kept one. Suggestions in the "+ Authority" panel and the Work form find an authority by its variant forms, as they find independent records' variants today.
10. **MARC and RDF.** The exported records of the Works that named `from` carry the heading of `into` in their `1XX`, `7XX` or `6XX` field: the contribution or subject differs from the source record, so that field is written from the model ([MARC21 mapping](marc21-mapping.md)). The rest of the record is exported as received. Variant forms are not part of a bibliographic record. They go into MARC authority records (`4XX`) and RDF (`madsrdf:hasVariant`) when Elzevir exports authorities, which is outside this version.
11. **History.** Each Work that changed shows "Contributions" or "Subjects" in its history, as linking and unlinking do ([authorities](authorities.md), item 10).
12. **Refusals (nothing is written).** Unknown agent or subject: `UnknownAgent` or `UnknownSubject` (404). The same authority twice: `CatalogRefusal::MergeIntoItself` (422). Different kinds: `MergeKindDiffers` (422). Both with independent records: `MergeBothHaveRecords` (422). A changed authority: `Stale` with both versions (409).

### Merge screen (part a)

13. For catalogers, an agent or subject block that opens an editable block ([authorities](authorities.md), item 2) has a "Merge into…" button in its top bar, beside "Unlink…". It opens the merge dialog (`GET /equipe/acervo/autoridade/{id}/fundir` for an agent, `GET /equipe/acervo/assunto/{id}/fundir` for a subject; no session: sign-in page; missing `cataloguing`: 403; unknown: 404).
14. **The dialog** (`<dialog>`, as the unlink dialog) names the authority (icon, class, heading and how many Works name it) and has one search field that suggests authorities of the same class (by heading or variant, with their usage count). Choosing one shows the decision: "from → into", how many Works and records change, how many Works name both, and that the removed heading becomes a variant. A "Swap" button keeps the other one instead. "Merge" stays disabled until an authority is chosen; "Cancel" or `Esc` closes. On a phone the dialog sits at the bottom of the screen. The search lists up to 8 authorities of the same kind whose heading or a variant form starts with the text typed (2 characters or more), the authority removed left out; a choice is sent back as `bf:Agent/{id}` or `bf:Subject/{id}`.
15. A rename refused because another authority of the same class has the heading ([authorities](authorities.md), items 3 and 13) says so with a "Merge with it…" link to the same dialog, with that authority chosen. This link comes with part b, which opens the same dialog from the duplicates list.
16. "Merge" sends the command (`POST` to the dialog's path, with the session and CSRF token, as JSON `{into, from_version, into_version}`). The answer names how many Works changed and the kept authority's block path. The page then reloads, so the family shows the kept heading in place of the removed one. A refusal is shown in the dialog in words; a changed authority asks to reload.

### Likely duplicates (part b)

17. A staff page (`/equipe/acervo/autoridades/duplicadas`, `cataloguing`) lists groups of authorities of the same class that are likely one: the same heading after folding case, accents, spacing and final punctuation (`.`, `,`, `;`, `:`, `/`), or the same external identifier (`$0`/`$1` of their links, or an independent record's identifier). Each group shows the headings, their usage counts and why they are grouped. "Merge…" opens the dialog of item 14 with the group's most used authority as the one kept.
18. Groups are computed from the database when the page opens, in pages of 50 groups, most used first. A pair a cataloger marks "Not the same" stays out of the list (`authority_distinct`).

### Usage and unused authorities (part c)

19. The agent and subject blocks already show how many Works and records name them ([authorities](authorities.md), item 2). The authority suggestions show the same count (Koha: `Koha::Authority::get_usage_count`).
20. A staff page lists the authorities no Work names (left by unlinking, by editing Works or by a merge's variants never being used), with "Delete" for one and for the selected ones. Deleting refuses an authority that a Work names by the time the command runs. Koha deletes authorities one by one (`C4::AuthoritiesMarc::DelAuthority`).
21. **Linking typed headings in a batch** (Koha: `misc/link_bibs_to_authorities.pl`, `C4::Linker::Default`): a command and staff action that, for the independent authority records of a confirmed import, finds the catalog headings of the same class whose heading equals the record's authorized form or one of its variants, and merges each into the heading the record names, with a report of what was linked, what was ambiguous (two candidates) and what found nothing. It writes nothing for an ambiguous heading.
22. **Standalone Koha authorities in the switch.** The switch reports `auth_header` rows as outside its migration today ([Koha cutover](../migration/koha-cutover.md), item 8). The copy has 1 such row (2026-12-06), and the count from production comes from task 9.0. Whether the switch brings them, as independent authority records, is decided with Paulo before part c.

## 2. Edge cases

1. Merging an agent that is the main entry of a Work into one that is an added entry of the same Work, in the same role: one contribution stays, at the lower position, with the main-entry mark (item 4).
2. A Work naming `from` as author and `into` as illustrator keeps both contributions, now both naming `into` (item 4).
3. Merging a subject with subdivisions (`madsrdf:ComplexSubject`) into one without them: the Works now carry the kept subject, without the subdivisions. The dialog shows the two headings in full, so the cataloger sees the change.
4. Merging `A` into `B`, then `B` into `C`: `C` has the variants `B` and `A`, and both redirects lead to `C` (item 7).
5. A heading equal to the kept one after folding (item 17) is still stored as a variant when it differs in any character (item 5), so suggestions and search find the exact old spelling.
6. A merge while a Work form is open on a Work that named `from`: saving the form is refused as stale (item 8).
7. Two catalogers merge the same pair at once: the writer thread runs one command, and the other is refused as stale or as unknown.

## 3. Origin in Koha

- `C4::AuthoritiesMarc::merge` rewrites every bibliographic field linked by `$9` to the removed authority with the kept authority's heading and `$9`, keeping the field's position and controlled indicators. Above `AuthorityMergeLimit` linked records (50 on the copy) it postpones the work to `misc/cronjobs/merge_authorities.pl` (`Koha::Authority::MergeRequest`). `authorities/merge.pl` lets the cataloger build the kept record from fields of both and deletes the other. `AuthorityMergeMode` (`loose` on the copy) keeps the bibliographic subfields that the authority does not control.
- `C4::AuthoritiesMarc::FindDuplicateAuthority` warns, while an authority is added, when another of the same type has the same heading.
- `Koha::Authority::get_usage_count` counts the linked records; `misc/link_bibs_to_authorities.pl` with `C4::Linker::Default` links bibliographic headings to authorities by heading.

Differences, by design (interface and model, not a parity area):

- The merge runs in one transaction whatever the number of Works, because a link is a row and the version updates are cheap. There is no postponed merge.
- The removed heading is kept as a variant automatically (interaction spec, §16.3), where Koha needs the cataloger to copy it into a `4XX` by hand.
- A different class is refused (item 2), where Koha can merge across authority types.
- A record that names both authorities keeps one link per role, or one subject entry (item 4). Koha rewrites each linked field in place and keeps both, so the oracle's record shows the kept person twice as `100` and `700` in the same role, or the kept topic twice as `650` (recorded in task 9.4a3).

## 4. Proof

- **Oracle (part a), done in task 9.4a3.** `tools/authority-merge-recorder/fictional.py` writes 5 fictional records (`crates/elzevir-store/tests/data/authority-merge-fictional.mrc`) that name the removed person alone, the kept one alone, both in different roles, both in the same role, both topics, and neither. On the oracle, `record.pl` runs inside one transaction rolled back at the end. It creates the four fictional authorities, links the records to them by `$9`, merges "Ribeyro, Lia" into "Ribeiro, Lia, 1950-" and "Hortas" into "Horticultura" as `authorities/merge.pl` does (`C4::AuthoritiesMarc::merge`, then `DelAuthority` with `skip_merge`), and prints every `100`, `700` and `650` with the authority its `$9` names (`crates/elzevir-store/tests/data/koha-authority-merge.tsv`, recorded 2026-12-06). No field links the removed authorities, and the relator terms (`$e`) stay. The store test `the_records_name_what_koha_s_merge_leaves_them_one_link_each` imports the same file, merges in Elzevir, and finds in each exported record the headings and relator terms of Koha's, once the doubled links of the last difference above are joined.
- **Duplicates (part b).** On the copy (counts only), the duplicate groups are counted on the scratch catalog and compared with the repeated headings of the 9.0 count.

## 5. Out of this version

- Undoing a merge from the notice or the audit screen (interaction spec, §7.4). The audit log keeps what an undo needs.
- Quarantine of the removed authority (interaction spec, §7.2): the removed heading lives on as a variant and a redirect, so nothing is lost.
- Merging by dragging a block onto another (interaction spec, §7.1).
- Exporting authority records (MARC `4XX`, RDF variants).
- Merging Hubs, Works or Instances (interaction spec, §7.3).
