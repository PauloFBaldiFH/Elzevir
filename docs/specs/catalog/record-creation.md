# Creating from the screen: "+ New" and continuous cataloging (v0)

> Status: v0, task 2.6, with the default values of evolution roadmap item W3-15 (items 37 to 46). Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §6.1, §6.2, and §20 (items 5, 7, and 9), [editing](editing.md), and the [bibliographic model](bibliographic-model.md). Task criterion: **a record created on screen exports as valid MARC and enters the index**.

Task 2.6 has two parts, each in its own PR:

- **2.6a, writes:** the `catalog.add_instance` command and the routes that create a new family or a new Instance of an existing Work (items 1 to 12).
- **2.6b, screen:** "+ New" in the Instance column, `Ctrl+N` for a new family, the new block already in editing mode, and continuous cataloging with values inherited from the preceding record (items 13 to 20).

Deferred: suggesting "Group into a Hub" for Works that already exist (§20 item 5), and adding a new item row, which belongs to the grid (2.7). Creating a Work in the same Hub is "+ Work" (items 23 to 28).

## 1. Behavior

### Command

1. `catalog.add_instance` (`CatalogCommand::AddInstance`) adds an Instance to an existing Work without Items. If the Instance category is omitted, the Work's category is used (as when adding a record).
2. Unknown Work: `CatalogRefusal::UnknownWork`, with no writes.
3. The new Instance gets ISBN and ISSN matching keys from its identifiers (as when adding a record) and is queued for indexing (`catalog.reindex_instance`). The Work and its other Instances keep their versions because their pages do not show siblings.
4. A new family uses the existing `catalog.add_record` command, with no source record and no Items.

### Routes

5. `POST /equipe/acervo/nova` creates a new family (Work and first Instance). The body is `{"work": [...], "instance": [...]}`, with changes in the same format used for editing ([editing](editing.md), item 16), applied to an empty Work and Instance.
6. `POST /equipe/acervo/obra/{id}/instancias` creates a new Instance of Work `{id}`. The body is `{"changes": [...]}` with Instance changes.
7. Both routes have the same requirements as editing: a session (401), the CSRF header, and the `cataloguing` permission (403) ([editing](editing.md), item 17). The `audit_log` records who created it.
8. The same validation applies as for editing ([editing](editing.md), item 19), plus the minimum required for existence (UI spec §20, item 9). Validation failures are returned together as 422 with one message per field:
   - Work title (new family) and Instance title.
   Selected classes (`Classes`) must be subclasses of `bf:Work` for the Work and of `bf:Instance` for the Instance. Empty or repeated rows are dropped, and a class outside the allowed set is rejected on the `classes` field ([complete BIBFRAME](complete-bibframe.md), item 14).
9. For a new family, if the Instance title is omitted, it inherits the Work title (UI spec §6.1: the Instance inherits title and language, and language belongs to the Work).
10. Successful creation responds with 201 and `{"instance": id}` so the screen can focus on the new family: once its page opens, its line has the focus, for the keyboard to go on from there. An unknown Work returns 404.
11. Converting the changes into a new record is a pure function in the app layer (`creating.rs`), tested on its own. The route just calls it.
12. An empty optional field never prevents creation (§20, item 9).

### Screen (2.6b)

13. For catalogers, each Work block has **"+ Instance"**, which opens the form for a new Instance of that Work. It starts with the title of the Instance it was opened from and the classes of the Work and that Instance (UI spec §6.1), with the cursor in the first empty field. The button sits in the Work rather than in the Instance column header because a family with a Hub has several Works. The form opens directly below the family blocks.
14. The bar has **"+ New family"**, and `N` (outside a field) does the same thing. With no family open, it opens a new empty family with Work and Instance blocks already in editing mode, starting as a printed book (Work `Text` and `Monograph` with content `txt`, Instance `Print`), which the cataloger can change. With a family open, it opens a new Instance of the focused Work (or of the first Work). `Ctrl+N` does the same where the browser lets the page use it. Chrome reserves it for a new window and does not pass it to the page, so `N` is the guaranteed shortcut.
15. The new block uses the same form as editing, with all properties grouped into sections (complete-bibframe.md, stage 6d). **Create** (`Ctrl+Enter`) saves. **Cancel** and `Esc` close the form.
16. A new block with any text entered follows the pending edit rule ([editing](editing.md), item 32). Nothing disappears without "Discard."
17. **Continuous cataloging** (§6.2, §20 item 7). After creation, `N` (or "+ New family") opens another new family using publisher, place, date, languages, subjects, classes, and content from the preceding record. Each inherited field is marked **"inherited"** until confirmed or changed.
18. To confirm an inherited field, edit it or tab through it with `Tab`. The marker disappears. An inherited field is submitted like any other.
19. Inheritance is kept in the tab's `sessionStorage` (the last Instance created). It lasts as long as the tab remains open, even after the screen goes to the newly created family, and is cleared when the tab closes. The form requests `GET /equipe/acervo/nova?from={instância}`, and the server constructs the inherited values from the saved record.
20. Creating a family opens the listing page that starts with that family, with the family already expanded (`/equipe/acervo?at=w{id}#f-w{id}`). Creating an Instance reloads the open family.
21. The forms come from the server: `GET /equipe/acervo/nova?from=&isbn=` (family) and `GET /equipe/acervo/instancia/{id}/nova` (Instance of the Work of `{id}`), only for users with the `cataloguing` permission (otherwise 403).
    - **21a.** Opened as a page of its own, as from "New → New record" of the header, `GET /equipe/acervo/nova` sends the browser to the catalog with the form open in it (`/equipe/acervo?novo=registro`). The form alone has neither the header nor the script that saves it.


### New Instance like this one (2.13)

22. For catalogers, each Instance block has **"+ Like this one"**, which opens a form for a new Instance of the same Work already filled with everything from the source Instance (title, edition, publication, extent, series, notes, classes, and statements), except for identifiers (the column and `bf:identifiedBy` statements), which name only that Instance, administrative metadata (`bf:adminMetadata`: control number and dates), which describe the source record, and items, which the form does not contain. The form comes from `GET /equipe/acervo/instancia/{id}/nova?copiar=1`, with the same permissions as item 21, and creates through the route in item 6. The new Instance repeats neither ISBN nor items and exports MARC generated from the model without the fields found only in the source record (such as `012`, `092`, `595`, `852`, and `942`). Checked against an oracle record.

### "+ Work": another expression or a related Work (catalog review, part 3)

23. For catalogers, the Work column header has **"+ Work"**. It opens, below the family, a form for a new Work and its first Instance beside the Work in focus, or the Work of the Instance in focus, or the family's first Work ([listing](listing.md), item 45g). The form comes from `GET /equipe/acervo/instancia/{id}/nova-obra` (the Work of Instance `{id}`), with the permissions of item 21.
24. The form starts by asking how the new Work stands to the stored one, as radio buttons named by the BIBFRAME property each one writes. The first is checked:
    - **Another expression of the same work** (`bf:expressionOf`): a revised text or another version. Both Works become expressions of one `bf:Hub`.
    - **Translation** (`bf:translationOf`): another expression in the same Hub, which also names the stored Work as its original.
    - **Adaptation** (`bf:derivativeOf`), **Part of this Work** (`bf:partOf`), **Supplement** (`bf:supplementTo`) and **Continuation** (`bf:continues`): a different work. It gets only the typed relation to the stored Work and no Hub, since a Hub gathers the expressions of one work and not related works. The new Work is a family of its own.
25. The new Work starts with the stored Work's classes, content, contributions, subjects and classification, each marked **"from the stored Work"** until confirmed or changed (as in item 18). Its title, languages and summary are its own, so they start empty. A contributor or subject whose kind and heading (and subdivisions) equal one of the stored Work's names **that same authority**, so the canvas shows it once with a cord to each Work; a heading the stored Work does not have is stored as when typed in a new family. The Instance part starts with the stored Instance's classes, and its title, when left empty, takes the new Work's title (item 9).
26. `POST /equipe/acervo/obra/{id}/obras` creates it, with the requirements of item 7 and the body of item 5 plus `relation`, the property chosen. An unknown property answers 422 on the `relation` field, and an unknown Work answers 404. An expression or a translation goes through `catalog.add_expression` (`CatalogCommand::AddExpression`), in one transaction:
    - If the stored Work is already in a Hub, the new Work joins that Hub, whose title does not change.
    - Otherwise a Hub is created with the stored Work's title, and the stored Work joins it. The stored Work's version and its Instances' versions go up, and its Instances are reindexed, because their pages now show the Hub. Its history shows the change.
    - The new Work and its Instance are stored as in `catalog.add_record`, with the Hub (`bf:expressionOf`, stored as the Work's Hub). A translation also stores `bf:translationOf` to the stored Work.
    A related Work goes through `catalog.add_related_work` (`CatalogCommand::AddRelatedWork`), with the relation and no Hub. An unknown stored Work is refused with nothing written.
27. Successful creation responds with 201, the new Instance, and the listing page that starts with the family: the Hub's family for an expression, whose place follows the Hub's title, or the new Work's family for a related Work (item 20).
28. Out of scope: moving a Work into or out of a Hub after creation (part 6 of the catalog review, with the drag commands), joining two Works that already exist under a new Hub, and renaming the Hub, which its own block edits.

### Possible duplicates (catalog review, part 7)

29. Creating never checks silently and never blocks: a record that may already be in the catalog is a warning, and **"Create anyway"** stores it as usual. The rule lives in one function of the app (`duplicates::candidates`), which the routes call; the screen only shows its answer.
30. **Same ISBN.** A new Instance (a new family, "+ Instance", "+ Like this one", or "+ Work") whose ISBN, in either form, is the ISBN of a stored Instance has that Instance as a candidate. The ISBN is compared as its 13-digit match key, the same key importing and the search field use ([record matching](record-matching.md); [barcode scan](barcode-scan.md)); the oldest Instance with the key is the one shown.
31. **Same title and author.** A new family also has as candidates the Works found by the catalog's own search for the words of the title proper and the main contributor's first name part (the surname, as the heading reads), as Koha's `FindDuplicate` searches title and author when there is no ISBN. A hit counts only when its title and the typed one read the same as the listing sorts them (case, accents and final punctuation ignored), whole or, when one of them has no subtitle, up to ` : `; and, when both name a main contributor, their first name parts read the same. Each Work counts once, with its best Instance. A Work with no Instance yet is a candidate by the same rule ([moving](moving.md), items 28 and 31), and "Add as Instance of this Work" gives it its first one. "+ Work" and "+ Instance" do not look for Works: the new Work is meant to stand beside the stored one, and the new Instance belongs to a known Work.
32. At most 5 candidates are listed, the ISBN ones first. Each shows the Instance title, the main contributor, the date, why it was found ("same ISBN" or "same title and author"), and **"Open"**, which opens its family in a new tab so the form stays as it is.
33. `POST /equipe/acervo/nova`, `POST /equipe/acervo/obra/{id}/instancias` and `POST /equipe/acervo/obra/{id}/obras` look for candidates after the body is valid and before the command. With candidates they answer **409** with `{"duplicates": html}`, the panel to show above the form's buttons, and write nothing. A body with `"confirmed": true` skips the look-up ("Create anyway").
34. In a new family, each candidate found by title and author also has **"Add as Instance of this Work"**: the form's Instance part goes to that Work through the route of item 6 (its ISBN is checked again there), and the page opens that Work's family. The Work part is left out, since the Work exists. A candidate with the same ISBN does not offer it: that Instance is already stored.
35. **While typing.** When an ISBN field of a new Instance loses focus, the check of [editing](editing.md) item 38 (`GET /equipe/acervo/isbn?q=…&nova=1`) also answers the stored Instance with that ISBN, and the field shows "Already in the catalog:" with its title and "Open". Editing an existing Instance does not ask.
36. Out of scope: candidates for authority headings (part 8), for records the capture station or the import bring (they have their own matching), and merging two records that already exist.

### Default values

37. **One set for each content type.** The library may keep the values a new record starts with: the language, the place, the carrier, whatever repeats in what it catalogs. There is one set for each content type of the official list (`bf:content`: text, performed music, two-dimensional moving image), and it belongs to the library, not to who saved it. A new library has none, and a new family starts as the printed book of item 14.
38. **Saved from the form.** In the form of a new family, who has the catalog policy permission sees **"Keep as default values"** beside Create. It keeps what the form holds, as the set of the content type chosen in it, and creates nothing. The form must name one content type; without one, or with several, it refuses on that field. The same validation as creating applies (item 8), except that the title is not asked for.
39. **What is never kept**, because it names one record and not a kind of record: the titles, the identifiers, the administrative metadata, the relations to other Works and "Contained in". The answer says so.
40. **Replacing asks first.** When the content type already has a set, nothing is written and the button becomes "Replace the default values". The second press replaces the set the person was told about: if someone else saved another one meanwhile, it asks again.
41. **Where they fill.** A new family (item 14), a new part, and an ISBN scanned that the catalog lacks start with the set of text, as they started with the printed book. When other content types have a set, the form offers to start with each of them ("Start with: text · performed music"), and changing after typing asks first (item 16). A draft approved from another catalog or a photograph is a description of its own and takes nothing from them. Neither does a new Instance of a stored Work, "+ Work", an import or the API.
42. **In continuous cataloging** (item 17) the set is the one of the previous record's content type, under what that record gives: a publisher carried over wins over the default one, and the defaults fill what the previous record left empty or does not carry.
43. **Never unseen.** Each value that came from the defaults is marked **"default value"** until confirmed or changed, as an inherited one is (item 18), unless it is what the printed book has anyway. A default is a proposal: it is stored only by creating the record, and changing the set changes no stored record.
44. **Headings follow their authority.** A person or a subject chosen from the authorities keeps the link, so a set saved before the authority was renamed fills the new heading. An authority that is gone leaves its words.
45. **The page** `/equipe/admin/valores-padrao` ("Default values of a new record", hub Administration, catalog policy permission) lists the sets by content type, with every value, and removes one. Changing a set is done in the form, where the values are seen as they will be. **History**, `/equipe/admin/valores-padrao/historico`: who saved or removed the set of each content type, and when.
46. **What Koha had.** Koha keeps a default per subfield in each framework (`defaultvalue`), and `ApplyFrameworkDefaults` says when it applies: new records, duplicates, changes of framework, imports. Here it is always new records and nothing else. `switch-from-koha` does not bring the values: they are MARC subfields, many of them local codes of that installation (branch, item type), and the library sets up in one form what it wants again.

## 2. Origin in Koha

- Adding: `C4::Biblio::AddBiblio` (called by `cataloguing/addbiblio.pl`).
- Possible duplicates: `C4::Search::FindDuplicate`, called by `cataloguing/addbiblio.pl` when a new record is saved; it searches the ISBN, else the title and the author, and the cataloguer confirms with `confirm_not_duplicate` to save anyway.
- Koha has no Work or Hub: the closest is the uniform title (MARC `130`/`240`), which LC's converter turns into a Hub. "+ Work" has no Koha counterpart.
- Koha does not have continuous cataloging. The closest equivalents are the cataloging framework with default values and record duplication (`addbiblio.pl?op=duplicate`).

## 3. Parity

`livre`: creation is an interface and internal model concern. The record created on screen has no source record. Export constructs it solely from the mapping ([mapping](marc21-mapping.md)), and the test verifies that the resulting MARC is valid.

Tests: `crates/elzevir-app/src/creating.rs` (conversion and validation), `crates/elzevir-app/src/expression.rs` and `crates/elzevir-store/tests/expression.rs` ("+ Work"), `crates/elzevir/tests/creating.rs` (command, keys, index, and export, end to end), and `crates/elzevir-web/tests/staff_catalog.rs` (routes). Default values: `crates/elzevir-app/src/record_defaults.rs` (what is kept), `crates/elzevir-store/tests/quality_rules.rs` (replacing, removing, and headings that follow their authority), `crates/elzevir/tests/quality_rules_page.rs` (the form, the page, permission and History through the server) and, in the browser, `e2e/record-defaults.mjs`.
