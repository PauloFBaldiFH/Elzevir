# Lists in the OPAC

> Status: task 9.8, approved by Paulo on 2026-12-11 (decision card: Instance lists, patron lists private only, sharing by link off by default). Based on Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9 table, row 9.8), [batch actions](../catalog/batch.md) items 15 to 22 (the staff lists of task 2.17c), [patron account](patron-account.md), [citation formats](../catalog/citation-and-interchange.md) and [LGPD](../circulation/lgpd.md). Parts: library lists published in the OPAC (a), each patron's own lists, sharing and the switch (b).

A list gathers catalog records to read or show later: "New this month", "Summer reading", "For my thesis". Elzevir has three kinds, kept apart on purpose:

- **Staff lists** (task 2.17c) gather families for catalog work. They stay as they are, inside the staff catalog, and never reach the OPAC.
- **Library lists** (part a) belong to the library. Staff with the new permission fill them with Instances and publish them in the OPAC for everyone.
- **Patron lists** (part b) belong to one patron, are private, and are shown only to their owner and to the patrons they share them with.

Library and patron lists hold **Instances**, the unit of OPAC results and record pages (`/record/{id}`), as Koha lists hold biblios. One model serves both, with the owner as an enum: `ListOwner::Library` or `ListOwner::Patron(PatronId)`.

## 1. Behavior

### What a list is (parts a and b)

1. A list has a name, a sort, the moment it was created and the moment its contents last changed. Its entries are Instances, each with the moment it was added and, on a patron list, the patron who added it. An Instance appears at most once in a list; adding it again changes nothing and is not an error (Koha: `Koha::Virtualshelf::add_biblio`).
2. **Name.** 1 to 100 characters after trimming spaces at both ends. A library list's name is unique among library lists, and a patron list's name is unique among the lists that patron owns or has shared with them, letters compared without case (Koha: `is_shelfname_valid`, which compares the same groups). Koha allows 255 characters; the switch shortens longer names (item 43).
3. **Sort.** One of title, author, publication date, call number, or date added (newest first), title by default (Koha: `sortfield`, the same five, `title` by default). A reader may view a list in another of these sorts with `?ordem=` without changing the list's own sort. Title and author are compared by the same collation as OPAC results; an Instance without the value comes last. Publication date and call number go up, the oldest and the first on the shelf first, as Koha's list sorts do by default; the index that orders OPAC results orders lists too, so the keys are the same.
4. **Limits.** A list holds up to 5,000 entries, and a patron owns up to 100 lists. A change that would pass either limit is refused whole, with the limit in the message. Koha has no limits.
5. **What a reader sees.** Only Instances the OPAC shows ([OPAC visibility](../catalog/opac-visibility.md)). An entry whose Instance is hidden from the OPAC stays in the list, is not shown and is not counted, and comes back when the Instance is shown again. Deleting an Instance deletes its entries (Koha: `ON DELETE CASCADE` on `virtualshelfcontents.biblionumber`). Merging two Instances moves the entries to the one kept, once per list.
6. **Pages.** A list page shows its entries 20 at a time (Koha: `OPACnumSearchResults`, 20 by default) with the same row as an OPAC result (cover, title, author, publication, availability), each linking to its record page.
7. **Export.** Every list page that a reader may see has "Save list", with the OPAC's four formats ([citation formats](../catalog/citation-and-interchange.md), item 2): `GET {list address}/export?format=ris|bibtex|mods|dc`. The file holds every entry the reader sees, in the list's sort: RIS and BibTeX records one after another, MODS in one `<modsCollection>`, Dublin Core in one `<collection>` element of `oai_dc:dc` records. Files are `elzevir-lista-{id}.ris`, `.bib`, `-mods.xml` and `-dc.xml`. An Instance that cannot be written is left out, as in batch export ([batch actions](../catalog/batch.md), item 8). Koha's `downloadshelf.pl` offers BibTeX, ISBD, MARC, MARCXML, RIS and CSV profiles; Elzevir offers in the OPAC the formats its record page offers, and the staff export MARC from the catalog.

### Library lists (part a)

8. **Permission.** A new staff permission, "Library lists" (`public_lists`), allows creating, changing, publishing and deleting library lists (Koha: `lists` with `edit_public_lists`, `delete_public_lists` and `edit_public_list_contents`, kept as one permission). Its migration grants it to every staff profile that has cataloguing, so nothing that works today stops working.
9. **Staff page.** `GET /equipe/listas` (with the permission) shows the library lists in name order with the number of entries, whether each is published, and its sort, with "New list". `GET /equipe/listas/{id}` shows a list's entries (every entry, hidden ones marked "Hidden from the OPAC"), and lets staff rename it, change its sort, publish or withdraw it, remove the selected entries, add copies by barcode (one per line, up to 500; the Instance of each copy is added; unknown barcodes are listed back), and delete it, which asks for a second click.
10. **Adding from the catalog.** The Instance card in the staff catalog has "Add to library list", and the selection bar of the staff listing ([batch actions](../catalog/batch.md), item 3) has "Add to library list", which adds every Instance of the selected families, family by family in selection order and, within a family, in listing order (as the batch export, [batch.md](../catalog/batch.md), item 7). Both open one dialog that offers the existing lists, read when it opens, and "New list…"; a list made there starts unpublished, sorted by title, as on the lists page (item 11). Titles already in the list are skipped, and the answer names the list and how many titles it holds now. Only staff with the library lists permission see these controls.
11. **Published or not.** A new library list is not published. Staff publish it when it is ready, and may withdraw it later; an unpublished list is seen only by staff. Koha has no such step: a public list is in the OPAC as soon as it is saved.
12. **In the OPAC.** `GET /listas` shows the published library lists in name order with the number of entries a reader sees, and the OPAC header has "Lists" while at least one is published. `GET /listas/{id}` shows one, for anyone, signed in or not (Koha: `can_be_viewed` is true for a public list and any viewer). An unknown or unpublished list answers 404.
13. **One command.** `catalog.change_library_list` creates, renames, sets the sort, publishes, withdraws, adds Instances, removes Instances and deletes. It is recorded in `audit_log` with the person who ran it and does not change any Instance's version or history (as `catalog.change_saved_list`, [batch actions](../catalog/batch.md), item 21). `POST /equipe/listas` and `POST /equipe/listas/{id}` take the forms of item 9 with the page's CSRF token; a refused name or a passed limit shows the form again with the reason (status 422).
14. **Index.** Library lists are few and are read by number, so they get no Tantivy index; their entries are found through the Instances, which are indexed already. A list's name is not searched in the OPAC (as in Koha).

### Patron lists (part b)

15. **Who.** A signed-in patron ([patron account](patron-account.md), items 1 to 32) has "My lists" in their account, `GET /conta/listas`: the lists they own and the lists shared with them, each with the number of entries they see and, for a shared list, the owner's given name. "New list" asks for a name and a sort.
16. **Private only.** A patron list is always private: it is seen by its owner and by the patrons it is shared with (Koha: `can_be_viewed`, owner or sharee). Patrons do not publish lists in the OPAC; that is what library lists are for. Koha's `OpacAllowPublicListCreation` (on by default) lets patrons publish; Elzevir leaves it out (deviation, §5).
17. **Its page.** `GET /conta/listas/{id}` shows a list to its owner and to its sharees. For anyone else, signed in or not, it answers 404, so a list's existence is not told to strangers (Koha shows "You do not have permission to view this list").
18. **Changing it.** The owner may rename it, change its sort, add and remove entries and delete it (Koha: `can_be_managed` and `can_be_deleted`, owner only, for a private list). The owner also chooses "Who may add and remove titles": "Only me" (the default) or "Me and the people I share it with" (Koha: `allow_change_from_others`). A sharee never renames, re-sorts, shares or deletes it.
19. **Adding from the OPAC.** Each OPAC result and the record page have "Save to a list", a link to `GET /conta/listas/adicionar?registro={id}`, which works without JavaScript (Koha: `opac-addbybiblionumber.pl`). Results also have a checkbox on each row and "Save selected to a list", which sends the checked records to the same page (`registro` repeated, up to 100). The page shows the records and the lists the patron may add to (item 18), with "New list…". A visitor who is not signed in goes to the sign-in page (`/conta/entrar?voltar=...`) and comes back to it afterwards; the sign-in leads back only to a page of the account (a path under `/conta/` written with the characters of our own addresses), so the parameter cannot send the patron to another site. The records come in the order asked, without repeats; none checked shows "Check at least one title first" (status 400), and a request no page sends (a value that is not a number, more than 100 records) answers 400. A new list made here takes the default sort, title. A record hidden from the OPAC is refused as unknown (404), as is a list the patron neither owns nor shares; a shared list only its owner changes answers 403.
20. **Commands.** `opac.change_patron_list` creates, renames, sets the sort, sets who may change, adds, removes and deletes; it runs for the signed-in patron, with no staff actor. `audit_log` keeps the patron, the list number (none yet for a new list, nor for accepting a link, which carries only its key's hash) and the kind of change (`create`, `rename`, `sort`, `who_may_change`, `add`, `remove`, `delete`, and for sharing `invite`, `cancel_invitations`, `accept`, `remove_sharee`, `leave` and `transfer`), never the list's name or its records, since a reading list says something about the person. `POST /conta/listas` and `POST /conta/listas/{id}` take the forms with the account page's CSRF token, as the other account forms do.

### Sharing a patron list (part b)

21. **Off by default.** The library turns sharing on with `list_sharing = true` in `[opac]` (Koha: `OpacAllowSharingPrivateLists`, off by default). It needs the OPAC's public `address` in the same section, as password recovery does ([patron account](patron-account.md), item 28); without it the configuration does not load. Off, the list page has no "Share" and the routes of items 22 to 25 answer 404; lists already shared stay shared.
22. **An invitation link.** The owner presses "Share" and gets a link to copy and send as they like (`{address}/conta/listas/convite?chave=...`). The key is 32 random bytes written as 64 hexadecimal characters; the server keeps only its SHA-256, with the moment it stops working, 14 days later (Koha: `SHARE_INVITATION_EXPIRY_DAYS`, 14). A link works once. A list has up to 20 links waiting; the owner sees how many wait and may cancel them all. Koha e-mails the invitation (`SHARE_INVITE`) to addresses the owner types; Elzevir sends nothing, so no address leaves the owner's hands.
23. **Accepting.** `GET /conta/listas/convite?chave=...` asks the patron to sign in, then shows the list's name and the owner's given name with "Accept". Accepting makes the patron a sharee and the key stops working. It is refused with a reason when the key is unknown, used or past its time ("This link no longer works; ask for a new one", status 410), when the patron owns the list, or when they already share it (Koha: `opac-shareshelf.pl`, `cud-accept`, which refuses the owner and an expired key). A list has up to 50 sharees. Koha e-mails the owner (`SHARE_ACCEPT`); Elzevir shows the sharee on the list page.
24. **Sharees.** The owner sees each sharee's given name and the day they accepted, and may remove one (Koha: `cud-remove_share`). A sharee may leave a shared list from its page, and the list leaves their account (Koha: `cud-remove_share` by the sharee). The owner cannot leave their own list: they delete it or pass it on ("The owner cannot leave the list; delete it or pass it on", status 422). Removing someone who no longer shares the list is refused with "This person no longer shares the list" (status 422).
25. **Passing a list on.** The owner may give the list to one of its sharees (Koha: `transfer_ownership` from `opac-shelves.pl`, `cud-transfer`, which allows only a private list and only to a sharee). The new owner stops being a sharee and the former owner becomes one, as in Koha. The new owner's name rule (item 2) and list limit (item 4) apply; when either refuses, nothing changes. Someone who does not share the list is refused as in item 24. The links still waiting stop working, since the former owner made them; who may change titles stays as it was. Koha e-mails the new owner (`TRANSFER_OWNERSHIP`); Elzevir shows the list in their account.

### Privacy (part b)

26. **Staff do not see patron lists.** No staff page shows a patron's lists, their names or their entries, and the patron record shows none of it. Only the data export (item 28) carries them, to the patron, through staff, as with every other personal datum.
27. **Anonymizing a patron** ([LGPD](../circulation/lgpd.md), item 2) deletes the lists they own, with their entries, sharees and waiting links, removes them as a sharee of other lists, and clears them as the patron who added entries to other lists, which keep the entries. This is Koha's patron deletion with `ListOwnershipUponPatronDeletion` set to `delete`, its default (Koha: `Koha::Virtualshelves::disown_or_delete`). Koha's `transfer` and `transfer_public` would give public and shared lists to `ListOwnerDesignated`; Elzevir patrons own no public lists, and a shared list is passed on by its owner (item 25) or ends with them.
28. **Exporting a patron's data** ([LGPD](../circulation/lgpd.md), item 9) adds `lists`: each list the patron owns (`"owner": "self"`) with its name, sort, dates, who may change it (`sharees_change`), entries (Instance number, title, moment added) and sharees' given names with the moment each accepted, then each list shared with them (`"owner": "other"`) with only its name, the owner's given name and when the patron accepted it, since its contents are the owner's. Waiting links are listed by their expiry, without the key's hash. A patron without lists has `"lists": []`.
29. **Merging patrons** ([patrons](../circulation/patrons.md), item 32) moves the duplicate's lists, shares and added-by marks to the patron kept (Koha: `Koha::Patron::merge_with`, which moves `virtualshelves.owner`, `virtualshelfshares.borrowernumber` and `virtualshelfcontents.borrowernumber`). A moved list whose name the kept patron already uses gets " (2)", " (3)" and so on (the name cut so the whole stays within 100 characters), and a share of a list the kept patron owns or already shares is dropped. A merge is never refused for lists: the kept patron may end past 100 lists, and item 4 then refuses new ones until they are back under it.

### The switch from Koha (part b)

30. `elzevir migrate-koha` reads `virtualshelves`, `virtualshelfcontents` and `virtualshelfshares` after patrons and records, and `koha_keys` keeps each list's `shelfnumber`, so a second run updates instead of doubling.
31. **Public lists** (`public = 1`) become library lists, published, whoever owned them. Their `allow_change_from_*` flags are not brought: staff with the permission of item 8 change them.
32. **Private lists** (`public = 0`) become lists of the patron who owns them. `allow_change_from_others = 1` becomes "Me and the people I share it with". A list whose owner is empty, was not brought, or is anonymized is not brought and is counted in the report.
33. **Entries.** Each `biblionumber` becomes the Instance the switch made from that record, with `dateadded`; an entry whose record was not brought is counted in the report. `borrowernumber` becomes the patron who added it when that patron was brought.
34. **Names and limits.** A name longer than 100 characters is cut at 100; a list without a name is not brought and is counted. A name that two lists of the same group share gets " (2)", " (3)" and so on, in `shelfnumber` order. A list past 5,000 entries or a patron past 100 lists is brought whole and reported; the limits of item 4 then refuse further additions until it is back under them. `sortfield` is brought (`title`, `author`, `copyrightdate` as date, `itemcallnumber` as call number, `dateadded` as date added); an unknown value becomes title. A title listed twice in one list comes once.
35. **Shares.** An accepted share (`borrowernumber` set) makes that patron a sharee of a private list, once, with `sharedate` as the moment they accepted; a share naming the list's owner is dropped. A waiting invitation (`invitekey` without `borrowernumber`) is not brought: its link points at Koha and lasts 14 days. Shares of a public list are dropped.
36. **Report.** The switch prints how many lists, entries and shares it read, brought and left out, with the reason of each count. These counts are what task 9.0 checks against production.
37. **Preferences.** `elzevir import-koha-prefs` writes `list_sharing = true` for `OpacAllowSharingPrivateLists` 1 when `OPACBaseURL` is an address the invitation links can point at, and writes that address as `address` ([Koha preferences](../migration/koha-preferences.md)); without one it writes nothing and the report says to set `address`, then `list_sharing`. It writes no setting, and says so in the report, for `OpacAllowPublicListCreation` 1 (patrons cannot publish here, item 16), `ListOwnershipUponPatronDeletion` other than `delete` (item 27), and `virtualshelves` 0 (lists are always on here); those away from Koha's default stay in `[koha_legacy]` like any other preference.

## 2. Origin in Koha

- Model: `Koha::Virtualshelf`, `Koha::Virtualshelves`, `Koha::Virtualshelfshare`; tables `virtualshelves` (`shelfname` 255, `owner` with `ON DELETE SET NULL`, `public`, `sortfield` `title` by default, `allow_change_from_owner` 1, `allow_change_from_others` 0, `allow_change_from_staff` 0, `allow_change_from_permitted_staff` 0), `virtualshelfcontents` (`dateadded`, `borrowernumber`) and `virtualshelfshares` (`invitekey` 10 characters, `sharedate`).
- Rules: `can_be_viewed` (public, owner or sharee), `can_be_managed` (owner, or a public list with `edit_public_lists`), `can_be_deleted` (owner, or a public list with `delete_public_lists`), `can_biblios_be_added` and `can_biblios_be_removed` (the owner with `allow_change_from_owner`, staff flags, or anyone with `allow_change_from_others`; a public list also needs `edit_public_list_contents`), `cannot_be_transferred`, `transfer_ownership`, `is_shelfname_valid`.
- Pages: `opac/opac-shelves.pl` (`add_form`, `edit_form`, `cud-add`, `cud-edit`, `cud-delete`, `cud-remove_share`, `cud-add_biblio` by barcode, `cud-remove_biblios`, `cud-transfer`, sorts and `OPACnumSearchResults`), `opac/opac-addbybiblionumber.pl`, `opac/opac-shareshelf.pl` (`SHARE_INVITATION_EXPIRY_DAYS` 14, letters `SHARE_INVITE` and `SHARE_ACCEPT`), `opac/opac-downloadshelf.pl`, `t/db_dependent/Virtualshelves.t`.
- Preferences: `virtualshelves` 1, `OpacAllowPublicListCreation` 1, `OpacAllowSharingPrivateLists` 0, `ListOwnershipUponPatronDeletion` `delete`, `ListOwnerDesignated` empty (defaults).
- Oracle (Koha 26.05.05, 2026-12-11, counts only): 0 lists, 0 entries, 0 shares; preferences at the defaults above, with `OPACShelfBrowser` 1; letters `LIST`, `SHARE_ACCEPT`, `SHARE_INVITE` and `TRANSFER_OWNERSHIP` present. The copy has no lists, so the proofs of §3 use fictional rows.

## 3. Parity

`livre` (OPAC), with the rules of viewing, changing and sharing proven against Koha. Planned evidence:

- `elzevir-domain` (unit and `proptest`): the rule matrix of items 16 to 18 and 23 to 25 for owner, sharee, other patron and visitor, with "who may change" both ways; name uniqueness per group without case; limits; sorts with missing values last.
- Oracle proof (part b6): a recorder creates fictional patrons, records and lists in a transaction it rolls back, and records Koha's `can_be_viewed`, `can_be_managed`, `can_be_deleted`, `can_biblios_be_added`, `can_biblios_be_removed`, `cannot_be_transferred`, `is_shelfname_valid` and the share expiry for each case; Elzevir's rules give the same answers for the cases it keeps, and the rest are the deviations of §5. The same recorder writes fictional `virtualshelves` rows that the switch test reads, proving items 30 to 35.
- `elzevir-store`: commands through the writer, cascades of item 5, anonymization and export of items 27 and 28, merge of item 29.
- `elzevir-web` and `crates/elzevir/tests`: pages, 404 for strangers, CSRF, sign-in round trip of item 19, the four export formats of item 7, library lists absent from the OPAC until published.

## 4. Edge cases

1. A sharee who may change a list adds a record that is later hidden from the OPAC: the entry stays, nobody sees it, and the owner's count does not include it.
2. The owner passes a list on and later leaves it: they lose it like any sharee.
3. A patron is anonymized while their invitation link waits: the link stops working with the list.
4. A key accepted twice at the same time: the writer takes the first; the second gets status 410.
5. Library staff add an Instance hidden from the OPAC to a library list: the staff page shows it marked, the OPAC does not.
6. Sharing turned off after lists were shared: sharees keep seeing them, the owner can still remove sharees, and no new link can be made.

## 5. Deviations (to be recorded in `docs/known-deviations.md` with the code)

1. Patrons cannot publish lists (Koha: `OpacAllowPublicListCreation`, on by default). Library lists belong to the library, not to a staff member, so they survive staff changes.
2. Invitations, acceptances and transfers send no e-mail; the invitation is a link the owner sends.
3. "Who may add and remove titles" on a patron list reaches only sharees. Koha's `allow_change_from_others` lets any patron who knows the list number add to it, without seeing it. Koha's `allow_change_from_owner = 0` (the owner cannot change their own list) is not kept.
4. A list that a reader may not see answers 404, not a message.
5. Limits on names, entries, lists and sharees (item 4 and items 22 to 23), which Koha does not have.
6. Library lists have a published step (item 11).

## 6. Outside this version

- Patron lists in the staff interface, and staff changing patron lists for a patron.
- Library lists by branch, and a list shown on the OPAC home: the carousel of task 9.12 takes a published library list as its source, and the page builder's Showcase block (task 9.13, part g) follows it.
- Turning a staff list (task 2.17c) into a library list.
- The cart (`opac-basket.pl`), sending a list by e-mail (`LIST` letter) and CSV export profiles.
- `OPACShelfBrowser` (browsing the shelf by call number), which is not about lists.
- Lists through the REST API.

## 7. Parts

Each part is finished before the next, and each is a pull request of about 500 lines or a short chain.

- **a1** domain rules for lists (items 1 to 5), store and migration for both owners, permission of item 8 with its grant, command of item 13.
- **a2** staff pages and adding from the catalog, in two pull requests: a2a the pages and adding by barcode (item 9), a2b adding from the Instance card and the listing's selection (item 10).
- **a3** OPAC pages of library lists, sorts, export (items 6, 7, 11 and 12), in two pull requests: a3a the pages, the sorts and the bar's "Lists" (items 3, 5, 6 and 12), a3b "Save list" (item 7).
- **b1** patron list command and rules (items 15 to 18 and 20), with the table of sharees that items 2 and 18 read; sharees arrive with b3. A staff account never sends the command (item 26).
- **b2** "My lists" pages and saving from results and the record page (items 15, 17 and 19), in two pull requests: b2a "My lists", a list's page and the owner's forms (items 15, 17 and 18), b2b "Save to a list" from results and the record page, with the return after signing in (item 19).
- **b3** sharing, leaving and passing a list on (items 21 to 25), in two pull requests: b3a the switch, invitation links and accepting them (items 21 to 23, table `record_list_invitations`), b3b the sharees on the owner's page, removing one, leaving and passing the list on (items 24 and 25).
- **b4** anonymization, data export and patron merge (items 26 to 29).
- **b5** the switch and preferences (items 30 to 37), in three parts:
  - **b5a** reads the three tables and fits each list: its kind, name, sort, titles and accepted shares (items 31 to 35, as far as the dump alone tells);
  - **b5b** writes them: finds the patrons and records the switch brought, tells names apart within each account, keeps `koha_keys`, and prints the report (items 30, 32 to 34, 36);
  - **b5c** the preferences (item 37).
- **b6** oracle proof (§3).
