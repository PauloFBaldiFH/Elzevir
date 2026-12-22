# Authorities (v0)

> Status: v0, task 2.9: rename an agent (2.9a), link an authority by role (2.9b), rename a subject (2.9c), and place of publication and external identifiers (2.9d); unlink an authority from a Work (catalog UX review PR 6c, items 17 to 27); the Works of an authority (task 9.4c2, items 28 to 32); find an authority from the top bar (evolution roadmap item W1-7, items 33 to 41). Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md), §16.3, and [editing](editing.md). Task criterion: **renaming an agent increments the `row_version` of linked Instances and appears in the OPAC and exported MARC**.

## 1. Behavior

1. One agent (`bf:Person`, `bf:Family`, `bf:Organization`, or `bf:Meeting`) is shared by all records that name it as a contributor. Editing it changes all of them at once.
2. For catalogers, the authority card of the focused family opens the agent block (`GET /equipe/acervo/autoridade/{id}/campos`; no session: sign-in page; missing `cataloguing` permission: 403; unknown agent: 404). The block has the authorized name and shows before saving how many Works and how many records (Instances of those Works) the change affects.
3. Saving sends `catalog.update_agent` (`POST /equipe/acervo/autoridade/{id}`, with the session and CSRF token, as with other edits) with the version read. The command:
   - rejects an old version (409, as with other edits);
   - rejects a name that is empty or over 2,000 characters;
   - rejects another agent's name of the same type because combining them is a merge (§7 of the interaction spec), rather than a rename;
   - in the same transaction, increments the version of the agent, every Work naming it, and every Instance of those Works, and records a reindexing effect for each Instance. This rejects a save from a Work form opened before the rename rather than writing the old name back, the OPAC cache keyed by version shows the new name, and search finds it after indexing.
4. MARC export writes the new name in `100`/`110`/`111`/`700`/`710`/`711` of the linked records because the contribution differs from the source record. The rest of the record is exported as received. The dates and other parts of the name follow the rename ([exporting authorities](authority-export.md), item 17).
5. The command is written to `audit_log` with the operator and time, like other commands. The history of a Work or Instance omits the rename because it did not edit the Work.

### Link an authority (2.9b)

6. For catalogers, the Authorities column header has a "+ Authority" button. It opens a panel below the family (non-modal), for the focused Work or, if none has focus, the first Work of the family. The panel title identifies the Work (`GET /equipe/acervo/obra/{id}/autoridade/nova`; no session: sign-in page; missing `cataloguing`: 403).
7. The panel has one row: **class** (person, family, organization, event, topic, place, title, genre/form, period), **name**, **role** in the Work (contributor or subject), **contributor role** (relator code such as `ill`), and **thesaurus** for the subject (such as `lcsh`). While a name is typed, the panel suggests saved agents for the contributor role and subjects for the subject role. Choosing a suggestion fills in the class (and thesaurus). A name without an identical suggestion is a new authority and is marked as such.
8. Linking sends `catalog.link_authority` (`POST /equipe/acervo/obra/{id}/autoridades`, with session and CSRF token). The role rule lives in the command rather than JavaScript. The command type accepts only agents as contributors (`bf:contribution`) and any class as subjects (`bf:subject`). It rejects the request (422 on the field) when the name is empty or longer than 2,000 characters, when a non-agent class is sent as a contributor, or when the Work already has that authority in that role (same name and class, same relator for contributors, same thesaurus for subjects). Unknown Work returns 404.
9. The authority is found by class and name (and thesaurus, for subjects) or created, and goes **after** the Work's other contributions or subjects. A contributor linked this way is never the main entry. The main entry is chosen in the Work form because it changes the call number and MARC `1XX`.
10. In the same transaction, the Work's version (a form opened before the change cannot write the old list back) and every Instance's version increase, with a reindexing effect. The OPAC page and exported MARC (`700`/`710`/`711`, `600`/`610`/`611`/`630`/`648`/`650`/`651`/`655`) show the link. The Work's history lists the change as "Contributions" or "Subjects." After linking, the screen reloads.

### Subjects in the column (2.9c)

11. The Authorities column also shows the subjects displayed by the family's Works (the first three per Work, as on the Work card), once each, with the class icon (topic, place, period, genre/form; an agent as a subject uses the agent icon) and a "Subject" badge. Each connects to the Work by a line labeled "about." The main contributor's line remains "written by." The family row summary still lists agents only.
12. For catalogers, a subject card opens the subject block (`GET /equipe/acervo/assunto/{id}/campos`), with the heading and scope (how many Works and records the change affects), as for an agent.
13. Saving sends `catalog.update_subject` (`POST /equipe/acervo/assunto/{id}`), which follows item 3 with two differences: a heading is taken if another subject has it in the same class, thesaurus, and subdivisions (combining them is a merge), and a subject with typed subdivisions (`madsrdf:ComplexSubject`) accepts only a heading with the same number of parts after ` -- `, because the type of each subdivision is positional. Subdivisions are changed in the Work form. The subject version comes from migration 40.
14. Exported MARC writes the new heading to `6XX` in linked records. The OPAC and search show it after indexing.

### Place of publication and external identifiers (2.9d)

15. The "+ Authority" panel has a third role, **place of publication** (`bf:place` of `bf:provisionActivity`), which only accepts the place class and applies to **one Instance** of the Work: the first, or the one selected from a panel list when the Work has more than one, using title, publication, and ISBN from the card (`?instancia=` in the panel and on submission). No Instance or a different class is rejected on the field. An Instance from another Work gets 404. The same place already on the Instance gets "already linked." The Instance's place is saved, its version increases, and only that record is reindexed. Its history lists "Place." Exported MARC writes the place to `260`/`264 $a`. The OPAC page still omits the place (showing publisher and date only), as before.
16. Under the scope, an agent or subject block shows **identifiers in other databases** (`bf:identifiedBy`, MARC `$0` and `$1`) carried by the Works that name it, each once and up to 50, as chips. A web address opens in a new tab with the database name (LC, VIAF, Wikidata, ISNI, ORCID, GND, WorldCat) or domain. A control number appears as is. Identifiers remain attached to each Work's contributions and subjects, as in MARC. They are edited in the Work form.

### Unlink an authority (catalog UX review PR 6c)

An agent or a subject linked to the wrong Work is unlinked from it on the canvas, without opening the Work form. The authority is shared (bibliographic-model.md, item 5), so unlinking removes an edge of the graph, not the node.

17. For catalogers, an agent or subject block that has a stored authority (the blocks that open an editable block, item 2) has an "Unlink…" button in its top bar. It opens the unlink dialog (`GET /equipe/acervo/autoridade/{id}/desvincular?obras=…` for an agent, `GET /equipe/acervo/assunto/{id}/desvincular?obras=…` for a subject). The screen sends the family's Works, at most 64 ids separated by commas; the dialog lists those that name the authority, in the order sent. No session: sign-in page; missing `cataloguing`: 403; unknown authority: 404.
18. **The dialog** (`<dialog>`, as the move dialogs, [moving](moving.md) item 12) names the authority (icon, class and heading) and lists each Work with a checkbox, its title and Work number, how it names the authority (the contributor roles, such as "author" or "illustrator", or "subject") and how many records it has. When only one Work names it, that Work is checked; with several, none is, so the cataloger chooses. "Unlink" stays disabled until a Work is checked; "Cancel" or `Esc` closes the dialog. When no Work sent names the authority, the dialog says so and offers no checkbox. On a phone the dialog sits at the bottom of the screen.
19. When the agent is the main entry of a checked Work, the dialog warns that the Work will have no main entry: its title becomes the main entry in MARC, and the call numbers already on its Items do not change. The dialog also says that the authority stays in the catalog.
20. "Unlink" sends `catalog.unlink_authority` (`CatalogCommand::UnlinkAuthority`, `POST` to the dialog's path with the session and CSRF token) with the authority and the checked Works, each with its `row_version` as the dialog read it. In one transaction, for each Work, it removes every link of the authority: for an agent, each contribution that names it (main or added, whatever its role), with the identifiers the contribution carried (`$0`, `$1`); for a subject, each subject entry that names it, with its identifiers. The Work's other contributions and subjects keep their order.
21. A Work whose main entry goes keeps no main entry: no other contributor takes its place, because the main entry is chosen in the Work form (item 9). The canvas still shows its first contributor in the Authorities column, but its cord reads "contribution": only a main entry is "written by".
22. Each Work gets a new `row_version` (an open form cannot write the old list back), and each of its Instances gets a new `row_version` and is reindexed, so search, the OPAC page and the canvas stop showing the authority on those records.
23. The authority stays, with its id, heading, version and the links of the other Works. An authority no Work names any more is still found by the "+ Authority" panel (item 7).
24. The audit log records the command, and the history of each Work shows "Contributions" or "Subjects", as linking does (item 10). After unlinking, the page reloads with the family open.

**Refusals (nothing is written).**

25. Unknown agent or subject: `CatalogRefusal::UnknownAgent` or `UnknownSubject` (404). Unknown Work: `UnknownWork` (404). A Work changed after the dialog read it: `Stale` with both versions (409, "changed by someone else, reload"). A Work that does not name the authority: `CatalogRefusal::NotLinked` (422). No Work: `CatalogRefusal::NothingToUnlink` (422). A refusal is shown in the dialog in words.
26. **MARC.** The exported records of the Works lose the authority's `1XX` or `7XX` (agent) or `6XX` (subject). When the main entry goes, the `245` first indicator becomes `0` unless the Work has a preferred title of its own (`130`/`240`), as for a record catalogued without a main entry.
27. Readers without the cataloguing permission see no "Unlink…" button, and both routes answer 403.

Out of scope (6c): linking by dragging an authority block onto a Work, and moving a link by dragging a cord's end onto another Work (the "+ Authority" panel links today); deleting authorities that no Work names; unlinking a place of publication (it is edited in the Instance form).

### The Works of an authority (task 9.4c2)

Paulo, 2026-12-06: "a way to click somewhere and see the other Works the authority has".

28. An agent or subject block that has a stored authority shows **"Works"** under its heading, for every staff member who can open the catalog. It opens the authority's Works dialog: `GET /equipe/acervo/autoridade/{id}/obras` for an agent, `GET /equipe/acervo/assunto/{id}/obras` for a subject. No session: sign-in page. Unknown authority, or one a merge removed: 404. The dialog only reads, so it needs no permission beyond the staff session.
29. **The dialog** (`<dialog>`, as the unlink dialog, item 18) names the authority (icon, class and heading) and says how many Works name it. It lists up to 50 of them by title, as the listing sorts titles. Each row shows the title as a link to its family on the catalog screen, the publication date of its first Instance that has one, how it names the authority (as in item 18), and how many records it has. "Close" or `Esc` closes it.
30. Under the list, **"Search the catalog for it"** opens the catalog filtered by the Author facet (agents) or the Subject facet (subjects) with the heading. That filter is by heading, so it also finds a homonym with the same heading. When more than 50 Works name the authority, the dialog says that the search shows them all.
31. The same dialog opens from:
    - each suggestion while a name is typed (editing.md, item 33), through a small "Works" button on the suggestion. The button does not choose the suggestion, and closing the dialog returns to the field with the typed name kept;
    - the count of Works on each row of the list of likely duplicates ([authority merge](authority-merge.md), item 17).
32. An authority no Work names opens the dialog with "No Work names it" and still offers the search.

### Find an authority from the top bar (evolution roadmap item W1-7)

The Authorities scope of the top bar (interface §22 items 6 and 13; `Alt+A`) searches the authorities' own index (editing.md, items 61 to 63) and opens their list.

33. **The list** is `GET /equipe/acervo/autoridades?q=&classe=&pagina=`, a screen of the Authorities hub. Every staff member may open it, as the catalog and the Works dialog (item 28): it only reads headings that the catalog already shows. No session: sign-in page. An installation without the authorities' index connected answers the not-found page (interface §22 item 16), and its header has no Authorities scope.
34. **The bar sends there.** With the Authorities scope, `Enter` sends what was typed as `q` (`/equipe/busca?escopo=autoridades&q=…` answers 303 to the list). An empty field opens the list without a search, which says what to type.
35. **What is found.** An authority is found when every word typed starts a word of its heading or of one of its variant forms, case and accents ignored, as in the editor's suggestions (editing.md, item 61). The variant forms are those the authority record keeps: the headings that merges removed and an independent record's own forms. An authority without variant forms is found by its heading alone. A word in the middle of another word is not a match ("achado" does not find "Machado").
36. **Agents and subjects apart.** Agents (persons, organizations, meetings, families) and controlled subjects are two tabs, each with how many it finds, because they are linked by different roles (§16.3 of the interaction spec). The list opens on Agents, or on Subjects when only subjects are found; `classe=assuntos` asks for subjects. Uncontrolled subject terms are not authorities and are never listed.
37. **Order and pages.** First the authorities whose heading begins with what was typed, then the others; within each part, those that more Works name first. The list shows the true count ("25 of 120"), the order it uses, and pages of 25 with "Previous" and "Next"; the search, the tab and the page are in the address, so going back returns the list as it was. A page past the last one shows no rows, the count and "Previous". The counts of both tabs and the rows come from one state of the index, so they agree while the indexer is catching up. A search is read as at most 200 characters.
38. **Each row** shows the class icon, the heading, and, when the heading does not hold every word typed, the variant forms that do ("Also known as"), so the operator sees why it was found. It says how many Works name it. The heading leads to the catalog filtered by the Author facet (agents) or the Subject facet (subjects) with the heading, as the Works dialog's search (item 30). For cataloguers the row also leads to the authority's History, and the list to the [export](authority-export.md) of everything the search found.
39. **Keyboard.** `↓` from the search field goes to the first row, `↓` and `↑` move between rows, `↑` on the first row returns to the field, and `Enter` opens the row with the focus (interaction patterns §1.1). The page's field has the focus when the page opens.
40. **Nothing found** says so with the text typed and suggests fewer or shorter words. If the index cannot be read, the page says the search is unavailable (status 503) and keeps the field.
41. Out of scope (W1-7): suggestions while typing in the bar (`W4-20`, after the measure `T-MED-04`); a search inside words, by a single field of the heading, or of the whole authority record (Koha's "contains", "main heading" and "entire record"); sorting by heading. The index is a word-start index, kept for the editor's suggestions; a "contains" search would need another index and the measure that `T-MED-04` makes first.

## 2. Origin in Koha

- `C4::AuthoritiesMarc::merge` propagates an authority change to bibliographic records linked by `$9`, in batches (`AuthorityMergeLimit`, above which it uses the `merge_authorities.pl` cron job). Here the agent is the row that records reference. Renaming changes one row, and only version updates and reindexing propagate.
- Koha's authority page says how many records use the authority and links to a catalog search for them ("Used in N record(s)", `authorities/detail.tt`, a search `q=an:{authid}`). Here the dialog lists the Works and the catalog search filters by heading.
- Koha unlinks by deleting the heading field (or its `$9`) in the bibliographic editor, one record at a time; the authority record stays (`C4::AuthoritiesMarc::DelAuthority` is a separate action). Unlinking here removes the Work's edge to the shared authority, which every Instance of the Work exports.

- Koha's authority search (`authorities/authorities-home.pl`, `C4::AuthoritiesMarc::SearchAuthorities`) searches the main heading, all headings (the `1XX` and the see-from `4XX`) or the whole record, with "starts with", "contains" or "is exactly", and sorts by heading (A to Z or Z to A) or not at all; each result says how many records use it. The bar's list is the "all headings, starts with" search by word, with the count of Works (item 37); what it leaves out is in item 41.

## 3. Parity

`livre`: interface and model. LCGFT labels (2.9e) are in the complete BIBFRAME spec, item 12. A dedicated place registry (the Instance's place is currently text) is deferred until after Phase 2.

Tests: `crates/elzevir-app/src/authorities.rs` (rename and role validation), `crates/elzevir-store/tests/authority_works.rs` (the Works of an authority), `crates/elzevir/tests/opac.rs` (renaming an agent and a subject and linking in the real store: versions, position, rejections, OPAC page, search, and exported MARC), and `crates/elzevir-web/tests/staff_catalog.rs` (routes, permissions, scope, form, and rejections).
