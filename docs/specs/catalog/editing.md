# Editing Works and Instances (v0)

> Status: v0, task 2.2. Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §9, the [bibliographic model](bibliographic-model.md), and [MARC21 mapping](marc21-mapping.md). Task criterion: **editing and exporting changes MARC only in the edited fields. Concurrent editing is rejected**.

## 1. Behavior

### Commands

1. `catalog.update_work` (`CatalogCommand::UpdateWork`) changes parts of a Work. `catalog.update_instance` (`CatalogCommand::UpdateInstance`) changes parts of an Instance. Both go through the writer thread like any `WriteCommand::Catalog` and are recorded in `audit_log` with that `kind`.
2. Each edit carries a list of changes, one per part, as an `enum` with data:
   - Work (`WorkChange`): preferred title, classes, classification (number and scheme together), summary, target audience, languages, contributions, and subjects.
   - Instance (`InstanceChange`): title, classes, edition, place, publisher, date, physical description, series, identifiers, notes, and the flag hiding it from the OPAC ([OPAC visibility](opac-visibility.md)).
3. Lists (languages, contributions, subjects, identifiers, notes) are replaced in full in the new order. Existing Agents, Subjects, and vocabulary terms are reused, as when adding a record.
4. If the same part appears twice in the list, the last one wins.
5. Parts omitted by the edit stay as they are: Hub, relationships between Works, Items, and the source record.

### Version and concurrency

6. A Work edit specifies the Work's `row_version` (`InstanceView::work_version`) and an Instance edit specifies the Instance's `row_version` (`InstanceView::version`), read when the screen opened.
7. If the stored version differs, the command is rejected with `CatalogRefusal::Stale { read, current }` and nothing is written: the change, `audit_log`, and effects are all omitted. The screen shows "Changed by someone else. Reload."
8. The Instance version is the version of the whole record. It increases when the Instance, its Work, or one of its Items changes (the OPAC cache uses the same version). Therefore, an Instance edit opened before any of those changes is rejected. The Work version only increases when the Work itself changes.
9. An accepted edit increments the version of what was edited and returns the new version (`CatalogOutput::WorkUpdated` or `InstanceUpdated`), so the screen can continue editing without rereading.
10. Editing the Work also increments the version of **all** its Instances and queues `catalog.reindex_instance` for each one, because their page and MARC show the Work. Editing an Instance does the same just for that Instance.
11. Empty change list: accepted if the version matches, without writing anything or incrementing the version. An edit that did change something can be undone until the next one ([undo](undo.md)).
12. Unknown Work or Instance: `UnknownWork` or `UnknownInstance`.

### Export and matching

13. The source record stays the same. Export starts from that record and rewrites only the fields the model maps ([mapping](marc21-mapping.md) §1.5), so an unedited field is exported as received and other records are exported byte for byte.
14. Changing identifiers rebuilds the ISBN and ISSN matching keys for that Instance. Koha's `biblionumber` key comes from the source record and is retained.

### Permission

15. All catalog commands require the `cataloguing` permission (`WriteCommand::permission`). Staff accounts require `administration`. The check happens where the person's request becomes a command (staff routes, task 2.5). The writer trusts what it receives. `elzevir staff add --cataloguing` grants the permission (and `--circulation` and `--patrons` grant the patron permissions, [patrons](../circulation/patrons.md)).

### Editing from the screen (task 2.5)

Task 2.5 has three parts, each in its own PR:

- **2.5a, writes:** staff routes that become commands, with who edited in `audit_log`, validation, and per-field rejections (items 16 through 24).
- **2.5b, form:** the focused block becomes an inline form with book and serial profiles and "Fields not yet filled in" (UI spec §4.1 and §4.2).
- **2.5c, lists:** agents, subjects, languages, and identifiers as *chips*, with autocomplete from existing entities (UI spec §4.1, items 5 and 6).

16. `POST /equipe/acervo/obra/{id}` edits the Work and `POST /equipe/acervo/instancia/{id}` edits the Instance. The body is JSON: `{"version": n, "changes": [...]}`, with a change per part in the same format as the command stored in `audit_log` (`{"Title": "..."}`, `{"Languages": ["por"]}`, `{"Summary": null}` to clear). What the screen sends is what is recorded.
17. The route requires a staff session (missing: 401), an `X-Elzevir-Csrf` header matching the session token (mismatch: 403), and the `cataloguing` permission (missing: 403). This is the check from item 15.
18. `audit_log` stores the account that made the edit (`audit_log.actor`, migration 9). Commands from outside a staff session (import, command line) have an empty `actor`.
19. Before the command, validation checks the contents and rejects everything at once without writing anything, with a message per field (422 response, `{"errors": [{"field": "...", "message": "..."}]}`):
    - the Work and Instance titles cannot be empty (spaces at the ends are trimmed);
    - ISBN has 10 or 13 digits with a valid check digit (hyphens and spaces are ignored and discarded);
    - ISSN has 8 characters with a valid check digit and is stored as `NNNN-NNNC`;
    - a language code has three lowercase letters (MARC/ISO 639-2);
    - empty text in an optional field clears it.
20. `Stale` returns 409 with `{"current": n}`, and the screen shows "Changed by someone else. Reload" without closing the form. A missing Work or Instance returns 404.
21. An accepted edit returns 200 with `{"version": n}` (the new version of what was edited), and the block rereads its fields.
22. Message text comes from Fluent. The JSON includes the message key and text already in the interface language.
23. Validation is a pure app-layer function (`validate_work_changes`, `validate_instance_changes`), tested on its own. The route just calls it.
24. Editing the same part twice in a list follows item 4. The last one wins.

#### Form in the focused block (2.5b)

25. For users with the `cataloguing` permission, the focused Work or Instance block displays its fields as an **inline form**, in profile order. For other users, it continues to display only populated fields for reading (listing, item 42).
26. There is no profile by category ([complete BIBFRAME](complete-bibframe.md), items 24 and 25). A new identifier starts as ISSN if the Work has the `bf:Serial` class, and as ISBN otherwise.
27. All fields are always shown, filled or empty, with no collapsible section (complete-bibframe.md, items 24 and 25). The Work and Instance show each ontology property in fixed sections (stages 6a and 6b).
28. Lists (contributions, subjects, identifiers, notes, languages) are rows with "+" to add and "×" to remove. Autocomplete *chips* are part 2.5c.
29. **Done** (button or `Ctrl+Enter`) sends only changed parts in one edit, with the version read when the form opened. With no changes, nothing is sent.
30. A rejection appears beside the field (item 19) or at the top of the block ("Changed by someone else. Reload," item 20). The form stays open with the person's entries.
31. An accepted edit returns the block to the saved values (reread from the server) and updates the card title. The block says "Saved" until the next edit is sent.
32. A pending edit is never discarded silently. Pressing `Esc`, clicking another block, or closing the family with unsubmitted changes shows "Discard changes?" in the block with **Discard** and **Keep editing**. Nothing disappears without that choice. A closed family keeps its unsubmitted changes: opening it again shows them, and when another row asks about them, the family that has them opens so that the question is seen.

#### Lists with autocomplete (2.5c)

33. When typing the name of an agent (contributions) or a subject, after two characters the screen suggests up to 10 **existing entities** found as items 61 and 62 say: every word typed starts a word of the heading or of a variant form, case and accents ignored. Source: `GET /equipe/acervo/sugestoes/agentes?q=` and `.../assuntos?q=`, with a staff session only. (Until task 9.4c1 the names had to begin with the text entered, accents counted, in alphabetical order.)
34. Choosing a suggestion (click, or `↓`/`↑` and `Enter`) fills the name and type (and the thesaurus for a subject), and the command links the row to the existing entity (item 3).
35. A name that matches no existing entity gains the **"new"** marker next to the field, so creating an agent or subject is visible instead of a typing accident (UI spec §4.1, item 6).
36. `Alt+↑` and `Alt+↓` move the row under the cursor. List order is saved order (item 3).
37. Suggestions do not scan the tables: they ask the authorities' search index (item 63). The `NOCASE` indexes of migration 10 still serve exact heading lookups.


#### ISBN in the field (2.12)

38. On leaving the value field of an ISBN identifier, the screen asks the server (`GET /equipe/acervo/isbn?q=`, staff session only), which checks the same rule as the edit command: hyphens and spaces do not count, digits only except for `X` as the last ISBN-10 character, valid check digit, and `978` or `979` prefix for ISBN-13 (the `isbn13` rule, the same as matching. Previously the command accepted an ISBN-13 with a different prefix). The response says what the field stores and what to show, already in the display language. JavaScript just applies it.
39. An invalid ISBN is marked in the field before saving, with "This ISBN is invalid." The edit command still rejects it (item 19). A valid ISBN-10 becomes an ISBN-13 in the field with the note "Converted from ISBN-10 …," and is stored and matched in that form. A valid `978` ISBN-13 shows its corresponding ISBN-10 as a note. `979` has no ISBN-10.
40. Without the script, the command stores the ISBN as typed, without separators. Matching already compares it as ISBN-13. Imported records keep the ISBN as it came in the MARC record. Only the field the cataloger visited changes.

#### ISBN review (IA8a)

When the field check in item 38 refuses an Instance ISBN, help the
cataloguer compare the entry with the publication. Only explain a checksum
mismatch for one complete ISBN-shaped entry of at most 64 bytes. Accept
ASCII digits, spaces and hyphens with X/x only as the last ISBN-10 symbol.
For ISBN-13 require 978 or 979 and exclude the 9790 music identifier range.
Use the catalog's existing check digit calculation. A matching checksum
does not establish assignment, publisher range or identity of an edition.

Show the compact input, the expected last character assuming the preceding
digits are correct, and the resulting candidate. Ask for verification of
the entire number against the publication. Keep this in the localized
error only. Never populate the field, check for duplicates, ask a provider
or save on the strength of a candidate. Malformed values keep the generic
error. Empty and valid values keep the existing behavior.

Bind each answer to its own identifier row and the checked value. Changing
the kind or value clears the old feedback immediately, even if the next
check fails. Editing a different row must not cancel this one.

#### ISSN review (IA8b)

When the cataloguer leaves an Instance ISSN value, check that row with
`POST /equipe/acervo/issn`. Send only the field as UTF-8 text, never in
the URL. Require the edit session (401), cataloguing permission and the
current catalog CSRF token (403). Bound the body to 64 bytes (413).
The result is private and must not be cached.

- Use the edit command's checksum, also used by import recognition.
  Leave empty and valid entries alone, including a lowercase final x.
  For the all-zero placeholder, explain that it does not identify a serial
  in a status note. Preserve the edit and import policies for that value.
- For a complete number with an incorrect check character, show the entered
  and comparison numbers in four-character groups. Explain which character
  follows from the first seven digits and ask staff to check the entire
  number on the serial. Limit candidates to ASCII digits, hyphens, spaces
  and an optional final X/x. Never propose the all-zero placeholder.
  Other invalid values receive the ordinary error without echoing them.
- Return only an error, a note or an empty object. No replacement, matching,
  provider call or write. Changes to the value or kind clear the alert and
  invalidate the pending answer for that row. The command always validates
  on save, including when the review is unavailable.

#### The authority component (catalog review, part 8)

41. One component serves every name of an authority typed in the catalog: the contribution and subject rows of the Work form and of the new-record form, and the heading of the "+ Authority" panel. It is the list of items 33 to 35, with what follows.
42. Each suggestion shows the heading and one line of detail, written by the server in the screen's language: the kind, the thesaurus of a subject, the **source** of its authority links, and **in how many Works** it appears. The source is read from the links (MARC21 `$0` and `$1`) that tell the authority apart: `id.loc.gov/authorities/names` is LCNAF, `id.loc.gov/authorities/subjects` is LCSH, `viaf.org` is VIAF, `wikidata.org` is Wikidata, another address is its host, and a control number shows the organization code in its parentheses (`(DLC)` is LC). An entity with no link is "local". Homonyms (one heading, different links) are separate suggestions that these two facts tell apart. Order: heading, then the one in most Works first.
43. Choosing a suggestion keeps the stored entity's number in the row. The command links **that** Agent or Subject when it still has the row's kind and heading (and, for a subject, its thesaurus); otherwise the row is a typed heading, as in item 3. Changing the name or the kind after choosing drops the choice. This is what makes item 34 hold for homonyms: before, a linked authority chosen from the list was joined to the unlinked heading of the same name. The "+ Authority" panel shows the same list and still links by heading and by the control number of an approved source record.
44. When the screen sends the row's kind with the lookup (`&kind=`), the list ends with **"Create “typed name” as Kind"** (UI spec §16.1) unless the typed name is exactly a suggestion of that kind. Choosing it keeps the name as typed, drops an earlier choice and shows the "new" marker (item 35). It is reached with the keyboard as any suggestion.
45. The relator of a contribution, and of the "+ Authority" panel, offers the LC relator vocabulary (`id.loc.gov/vocabulary/relators`, vendored, without its deprecated terms) as a list that narrows as the code or the term is typed. The value kept is the code; the term is shown beside it in English, as the vocabulary has it. A term outside the list, as imported records may carry (`autor`), stays as written.
46. **Subdivisions as typed pieces** (part 8b). A subject row holds the main term, then each subdivision as a piece with its kind (topic, place, period, or genre/form, the `madsrdf:ComplexSubject` components that MARC21 `$x`, `$z`, `$y`, and `$v` carry) and its text, in order. "+ Subdivision" adds a topic piece after the last; "×" removes one. Typing ` -- ` in the main term moves what follows into topic pieces when the field is left. A stored subject shows its pieces with their kinds, and a subdivision without a stored kind as a topic.
47. The row sends the heading as before (main term and pieces joined by ` -- `, empty pieces dropped) and the kind of **every** piece, so a kind the cataloguer changed is never replaced by the one stored (a subject sent with no kinds keeps its stored ones, as before). The command refuses a list of kinds whose length is not the number of subdivisions, and a piece kind other than these four ("edit-error-subdivision-kind" beside Subjects). Subdivisions that are all topics are stored as no kinds, as import stores them, so typing a heading of topics and importing it give the same Subject.
48. Choosing a suggested subject fills the main term and the pieces with the stored kinds. The "+ Authority" panel keeps the heading as one text.
49. **Classification scheme as a choice** (Paulo, 2026-12-06). The scheme of a classification is a select: none, DDC, UDC, LCC (the schemes of MARC21 `082`, `080`, and `050`, `bf:ClassificationDdc`, `bf:ClassificationUdc`, `bf:ClassificationLcc`), or "Other…", which shows a field for the scheme's source code (`bf:source`, the `$2` of `084`, from the LC classification scheme source codes, such as `cutterc` or `nlm`). A stored scheme outside the list shows as "Other…" with its code. The value kept is the code, as before. An other code goes to MARC as `084` with `$2`, and import reads the first `084` as the main number when the record has no DDC, UDC, or LCC number, so it comes back the same.
50. **Classifications as named fields, not statements** (Paulo, 2026-12-06: the nested `source: {Source} code: 22` lines meant nothing to a cataloguer). The Work's classifications are one field of rows, the main one first (its number is the Work's own and the call number's). Each row is the number, the scheme (item 49) and, for the DDC and the UDC only, the edition (`bf:source` code, the `$2` of `082` and `080`, such as `23`) and whether the number is of the full or the abridged edition (`bf:edition`, the first indicator). A Work without a classification shows one empty DDC row. The row keeps what it does not show (an item part, the Library of Congress as assigner) as it was; a row whose scheme changed loses the edition and version of the old one. A row without a number stores nothing; removing the first row makes the next one the main. A version other than full or abridged is refused (`edit-error-classification`). The rows are not the generic statement rows of item 26, which the Work's other properties keep until the structured form (part 9 of the review).
51. **Authority sources in the component** (part 8c). When an authority source is configured ([authority sources](authority-sources.md), item 1), the list of a contribution or subject row ends with **"Search “typed name” in the authority sources"**, after "Create …" (item 44), reached with the keyboard as any suggestion. Without a source, the entry is not there. In the "+ Authority" panel the entry runs the panel's own search ([authority sources](authority-sources.md), items 16 to 19).
52. Choosing it opens, under the row and in place of the list, one answer per source, each asked on its own with the row's name and kind and shown on arrival (authority sources, items 17 and 18: matches with "Next page", no matches, no response, refused). A contribution row asks with its agent kind (person, organization, meeting, family); a subject row with its subject kind. "×" or `Esc` closes it; the row keeps what was typed.
53. **"✓ Approve" writes nothing.** It fills the row with the record's heading (a subject's subdivisions become pieces of the kind their subfields say, `$x` topic, `$z` place, `$y` period and `$v` genre/form, item 46) and its class when the row's kind offers it, keeps the record's control number in the row, and shows "From <source>: <number>" under it. It drops an earlier choice from the suggestions (item 43) and the "new" marker. A record of a class the row cannot hold (a topic in a contribution) has no "Approve" button. Changing the name or the kind afterwards drops the number, as in the panel (authority sources, item 19).
54. The row sends the number as the heading's link to an authority record (MARC21 `$0`, `AuthorityLinkKind::AuthorityRecord`). A row without an approved number sends no links, and the command keeps the links the stored heading had (items 41 to 43, as before). The command refuses an empty link or one longer than 256 characters (`edit-error-authority-link` beside Contributions or Subjects). A heading with a link is an authority of its own, the same for every Work linked to the same record from the catalog (`bibliographic-model.md`, items 5 and 6): approving the same record twice links the same Agent or Subject. A contribution that changed keeps what the row does not show of the one it changes: the same name in another role keeps its links and the parts of its name; a corrected name (one with a word or a date in common, in the same role) keeps the words of its role and its parts, such as the unit of an organization, and not its links, because the name may now be of another authority ([mapping](marc21-mapping.md), section 7, items 4a and 4b).
55. Not in this part: authority records of Elzevir's own; sources other than SRU and Z39.50 (id.loc.gov, VIAF, Wikidata).
56. **The parts of a typed name** (part 9). A contribution or a subject naming a person or a family that comes from the screen without name parts (typed, or approved from a source) gets them from its text, so it goes to MARC21 as an imported one does ([complete BIBFRAME](complete-bibframe.md), 5f, name parts): the text after the last `, ` is the dates (`$d`) when it is a year, an open or closed range of years (`1903-1962`, `1939-`, `-1900`), maybe doubtful (`1920?`) or after `b.`, `d.`, `ca.`, `fl.`, `born`, `died`, `active` or `approximately`, a final full stop allowed; and, for a person only, a group in parentheses that ends the name before the dates is the fuller form (`$q`). A subject's name is read before its subdivisions. `Portinari, Candido, 1903-1962` exports as `$aPortinari, Candido,$d1903-1962`; `Smith, J. R. (John Robert), 1900-1980` as `$aSmith, J. R.$q(John Robert),$d1900-1980`. A row that already has parts (an imported heading) keeps them, and an agent keeps the parts it was stored with. An organization's or a meeting's typed name gets no parts: its subordinate units, numbers and places cannot be told apart in text.
57. **Details as named lines** (part 9; [complete BIBFRAME](complete-bibframe.md), item 26). The statements of a nested resource (a publication's place and date, the administrative metadata's status and conventions, a note's type) are no longer typed as `property: value` lines in one box. Each statement is one line: the property's label as the ontology names it, then the field its value takes: a text for a literal (and its language, when it has one); a select of the vocabulary, for a property with one (status, description conventions, country); for a resource, its name, with its own statements as the lines under it, indented. A name that starts with `http://` or `https://` is a link to an outside resource and shows beside the field as a link that opens it. A value of the catalogue (a Work, an Instance) shows as it is and is kept. "×" removes a line and the lines under it.
58. "+ Detail" under a row's lines, and "+" on a resource line, offer the properties of that resource's class by their labels: first those whose domain or suggested use is the class or a class above it, then those the ontology gives to no class (date, place, agent, note, source, code, status and the others). Choosing one adds its line with the field its property takes; a resource line has the class of its property's range, or the class named like the property. A line left empty is not stored.
59. The form sends a row's lines as the resource's statements. A row whose lines and cells did not change keeps its stored value as it was; changed lines keep the stored resource's class. The command checks the statements as before (properties of the ontology, depth, sizes), and a refused row is refused at its field.
59a. **The kind of a number and of a provision** (findings BF-3 and EXEM-3 of the cataloguing study; Paulo, 2026-12-31). An identifier and a provision activity say nothing without their class, so their rows open with "Type", a select with an empty choice first. An identifier offers every class of `bf:Identifier` but those with a field of their own: the standard numbers of an Instance (ISBN, ISSN, LCCN, EAN, DOI, ISMN, OCLC), and the barcode and call number of an Item. An Instance's `bf:Local` needs its source, because without one it is the control number of another system, which has its field. A provision offers production, distribution, manufacture and modification; the publication has its own fields. A stored class that is not offered, such as a cancelled ISBN, stays choosable in its field. The new row of a provision shows at once the lines of its place (a name), agent and date; its name and IRI boxes, and the IRI box of an identifier, show only when a stored value has them. The block of the record says the kind beside each value. A modification has no field in MARC21, and is not exported as the manufacture.
59b. **A refused row says which and why.** The message starts with the row ("Row 2:"), the row is marked, and what is missing is named: the type, the number, the source of a local number, one of place, agent and date, the type of a note, or an address where only one is taken. A row where only the type was chosen is refused, never dropped. Several refused fields are told at once; of one field, its first refused row. The focus goes to it (`e2e/statement-kinds.mjs`).
60. The lines, like the fields, show the labels of [the ontology in the language of the interface](complete-bibframe.md) (item 27b). Not in this part: choosing an entity of the catalogue as a nested value.

**Finding an authority while typing** (task 9.4c1; Paulo, 2026-12-06: "when the person adds the authority, the box must let them search whether it already exists, listing as they type").

61. An agent or a subject is suggested when **every word typed starts a word** of its heading or of one of its variant forms (an independent record's `4XX`, a merge's removed heading), with case and accents ignored and punctuation separating words. "mach assis" finds "Assis, Machado de, 1839-1908"; "lia" finds "Ribeyro, Lía"; "hortas urb" finds "Hortas urbanas". Uncontrolled terms stay out ([local subjects](local-subjects.md), item 13).
62. Order: first the authorities whose heading begins with the text typed (case and accents ignored), then by how many Works name them (most first), then by heading; up to 10. Homonyms stay apart by the detail line of item 42.
63. **The authorities' search index** (`index/authorities`, beside the catalog's, as the acquisitions' index is). It holds one document per agent and per controlled subject: class, heading, variant forms, and how many Works name it. Triggers note every authority whose heading, variants or usage change, whichever command or import changes them (agents, subjects, their variants, independent records' variants, contributions, Work subjects); the command handler turns the notes into `authorities.reindex_authority` effects in the same transaction, and the server's indexer fills the index with its own cursor. The migration queues every stored authority once, so a new or dropped index is filled again from the outbox. Until the indexer has caught up, a new authority may be missing from the list for a moment; the command never depends on the index. If the index fails, the list falls back to the headings that begin with the text typed, so typing a name never ends in an error.

#### Finding a field in the whole form (W3-09)

The form shows every class and property ([complete BIBFRAME](complete-bibframe.md)), with no "expand", no profile and no reordering by use. These items make it possible to go through it.

64. **One line per empty field.** A field of rows that has none takes one cell of the form's columns: "+" and its label, with its term. With a row it takes the whole width, as before. "+" keeps its text ("Add") for screen readers. At 1366 × 768 the form of a new Work and Instance, which was 22.3 screens high, is 5.8; the 255 fields are the same, in the same order.
65. **The index of the groups.** Beside the fields, a column lists the form's groups in the form's order, under "Work" and "Instance" where the form has both. It stays in view while the form scrolls. A dot (and "has a value" for screen readers) marks each group with a value, as stored and as typed. The group with the focus is highlighted. A click, or `Enter` on the group's name, puts the focus on the group's first control. In a block too narrow for a column, the index is a strip above the fields that scrolls sideways. A form with one group (an authority's heading) has no index.
66. **From one group to the next.** `Alt+PgDn` and `Alt+PgUp` go to the first control of the next or the previous group from anywhere in the form, and from the block itself after `E` or `F2` opened its form. `Alt+↓` and `Alt+↑` do the same outside a row and outside a list of choices: in a row they move the row (item 36), and on a list the browser opens it.
67. **Go to field.** `/` with the focus on a button or a check box of the form, or on the block whose form is open, or `Ctrl+/` from anywhere in it, goes to the index's search box. What is typed finds the fields whose label in the interface's language, label in the ontology's English, or BIBFRAME term (`bf:` is optional) has words that begin with each word typed, case and accents ignored. Fields whose name begins with the text come first; the rest keep the form's order. Every match is listed, with its number, its term and its group. `↑`, `↓` and `Enter`, or a click, put the focus on the field: its first control, or its "+" when it has no row. With no match the box says so. The first `Esc` clears the box; the next is the form's own (item 32). The box is not a field of the record, so it is never sent and never counts as a pending change. Outside a form `/` goes to the top bar, as before.
67a. With a [record template](record-templates.md), the index and the keys go by the groups that show. The search box finds the other fields too, and going to one shows them (record templates, item 4).
68. The form of a new record opens with the focus on the first empty field that shows, which is the title of the Work in a new record ([record creation](record-creation.md), item 13).

#### Content warnings and what a field is (W3-09)

69. **Content warning.** A note of the Work whose type is "content warning" ([mapping](marc21-mapping.md), section 1.6) is typed in the form as any other note: the note's text, and its type, where the box offers "content warning". Readers see it apart from the other notes, as "Content warning": in the record, above the summary; and in each line of the results of the OPAC. Staff see it in the Work's card, above the summary. The search finds its words. The kinds of note the OPAC leaves out ([visibility](opac-visibility.md), item 30) never include it, since it is for the public. A warning on a note of the Instance shows the same way.
70. **What a field is.** The ontology's term beside each label (`bf:title`) is a link to the page that explains it, opened in another tab. `F1` with the focus in a field opens the same page; the link is out of the `Tab` order, so going through the form costs no extra stop. Without a choice of the library the page is that of the term in the BIBFRAME ontology, at the Library of Congress. The choice `technical.cataloging.field_help_address` gives the library's own: an `http` or `https` address, up to 500 characters, with `{TERM}` where the term goes and `{LANG}` where the language of the interface goes (`en`, `pt-BR`). An address with another name in braces is refused, with the two that exist.

## 2. Origin in Koha

- Help for a field: `MarcFieldDocURL` (`cataloguing/addbiblio.tt`), an address with `{MARC}`, `{FIELD}` and `{LANG}`. The first two are a flavour of MARC and a tag, which no field of this form has: a Koha address that uses them is not brought by the switch, and its report says so. One without them is.

- Editing: `C4::Biblio::ModBiblio` (called by the `cataloguing/addbiblio.pl` editor), which rewrites the whole MARC record from the form.
- Permission: `editcatalogue` (`installer/data/mysql/mandatory/userflags.sql`, flag 9).

## 3. Parity

`livre`: editing is interface and internal model. Elzevir intentionally differs from Koha in two ways: it writes only the edited parts (Koha rewrites the entire MARC record from the form) and rejects concurrent editing based on version. Required parity remains MARC export, preserved by item 13.

Tests: `crates/elzevir-store/tests/editing.rs` (commands, version, export, keys) and `crates/elzevir-app/src/commands.rs` (permission).

## 4. Outside this part

- Editing the Hub, relationships between Works, and Items (2.7, item grid).
