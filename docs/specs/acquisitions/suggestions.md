# Purchase suggestions (v0)

> Status: v0, task 11.1 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 11, approved by Paulo on 2026-12-06 with PR #537). Base: [patron account in the OPAC](../opac/patron-account.md), [message preferences](../circulation/message-preferences.md), [notices](../circulation/notices.md), [staff profiles](../operations/staff-profiles.md), [LGPD](../circulation/lgpd.md). Criterion: **a reader suggests a title in the OPAC within the library's limits, staff work through the suggestions by status, the reader hears of each decision, and the switch brings Koha's suggestions**.

A reader asks the library to buy a title it does not have; staff check the suggestion, accept or reject it, and later order and receive it (Koha's purchase suggestions, `suggestion` on by default and on in the copy). Task 11.1 is delivered in three parts:

- **11.1a**: the suggestion, the reader's form and list in the OPAC, staff suggesting for a patron, the reason lists, and the permission they need (items 1 to 14 and 23), in three pull requests:
  - **11.1a1**: the suggestion's table (migration 120), its rules and writes, the permission, and the reasons page (items 1 to 3, 11 to 13 in the writer, and 23);
  - **11.1a2**: `[suggestions]`, the reader's pages in the OPAC and the record's link (items 4 to 11 and 14);
  - **11.1a3**: the staff form for a patron or for the library itself (item 12).
- **11.1b**: the staff worklist: statuses, manager, archive, and the reader's notice of each decision (items 15 to 22 and 24), in three parts:
  - **11.1b1**: the worklist, the status change, archive and delete of selected rows (items 15 to 17 and 20).
  - **11.1b2**: the edit page and the manager (items 18 and 19).
  - **11.1b3**: the reader's notice of each decision (item 24), in two parts:
    - **b3a**: the "purchase suggestion" message in the message preferences, with migration 128 and the switch;
    - **b3b**: the notice queued when the status changes, its built-in and library texts, and its short text for the phone.
- **11.1c**: search, LGPD, retention, and the switch with its proof on the oracle (items 25 to 31), in three parts:
  - **11.1c1**: the reader's data, anonymizing and retention (items 26 to 28);
  - **11.1c2**: search (item 25), in two parts: **c2a** the index, its triggers and its indexer (migration 134); **c2b** the worklist's search box (`busca` in its address, kept by its tabs, filters and changes);
  - **11.1c3**: the switch, `verify-koha` and the proof on the oracle (items 29 to 31), in three parts: **c3a** reading `suggestions` and the two reason lists from the dump; **c3b** the writer, Koha's keys, the report and `verify-koha`; **c3c** the proof on the oracle, in two parts: **c3c1** the switch and the letters of each change of status, recorded in a transaction that is undone; **c3c2** the reader's limits through Koha's OPAC form over HTTP, on a backed-up copy.

The order line made from a suggestion and the receipt that makes it available belong to tasks 11.4 and 11.5; items 21 and 22 say what they do to the suggestion.

## 1. Behavior

### The suggestion (11.1a)

1. **An entity of its own.** A suggestion is not a bibliographic description: it is what a reader typed, kept apart from the catalog in `suggestions` until a record is ordered from it. It never enters the BIBFRAME graph, the RDF or the MARC export. It holds:
   - the title, required, 1 to 255 characters;
   - author, publisher, place of publication and series, each up to 255 characters;
   - ISBN, up to 30 characters as typed (Koha `isbn` is `varchar(30)`); the duplicate check (item 9) reads it as ISBN-10 or ISBN-13 when it is one;
   - year of publication, 1 to 9999;
   - quantity, 1 to 999, none by default;
   - format: one of the content categories of the official list, with its icon ([complete BIBFRAME](../catalog/complete-bibframe.md), items 14 and 15), or none. The library does not invent formats;
   - the reader's reason, one of the library's reader reasons (item 13), or none;
   - the reader's note, up to 2,000 characters;
   - the branch where the reader wants it;
   - the Instance it was suggested from, or that was ordered for it (items 8 and 21), or none;
   - the patron who suggested it, or none once that patron is anonymized (item 27);
   - status, the days and staff accounts of item 15, the staff reason, the staff note, the manager and the archive flag (items 15 to 20).
   - the fund, price and currency staff give it, and its total ([budgets, funds and currencies](budgets.md), item 21).

   Text is stored as typed, trimmed at the ends, with control characters refused, and escaped on every page. Koha scrubs HTML out of the reader's fields (`C4::Scrubber`); escaping keeps what the reader typed and shows it as text.
2. **One rule, one place.** The status machine, the limits and the identical-suggestion check are pure functions in `elzevir_domain::suggestion`, with today's date passed in. The web and the writer call them; no handler decides on its own.
3. **Writes.** Every change is a writer command and goes to `audit_log` with who sent it: `suggestions.create`, `suggestions.update`, `suggestions.set_status`, `suggestions.set_manager`, `suggestions.archive`, `suggestions.delete`, and the reason commands of item 13. Koha logs suggestions only with `SuggestionsLog`, off by default; the Elzevir audit log keeps every write.

### Configuration (11.1a)

4. **`[suggestions]` in `elzevir.toml`.** On by default, as Koha's `suggestion`:
   - `enabled` (default `true`). Off, the OPAC has no link, the OPAC routes answer 404, and the staff worklist still shows what exists;
   - `required` (default `["title"]`, Koha `OPACSuggestionMandatoryFields`) and `hidden` (default `[]`, `OPACSuggestionUnwantedFields`): field names among `author`, `publisher`, `place`, `series`, `isbn`, `year`, `quantity`, `format`, `reason`, `note` and `branch`. The title is always shown and required. A field both required and hidden, or an unknown name, stops the server at start with the reason;
   - `max_open` (Koha `MaxOpenSuggestions`, none by default): how many pending suggestions a reader may have;
   - `max_total` with `period_days` (Koha `MaxTotalSuggestions` with `NumberOfSuggestionDays`, none by default): how many suggestions a reader may make in that many days. One without the other stops the server at start, where Koha ignores both;
   - `excluded_categories` (Koha `suggestionPatronCategoryExceptions`, empty by default): patron categories, by name, whose patrons cannot suggest. A name that is not a category stops the server at start;
   - `keep_days` (Koha `PurgeSuggestionsOlderThan`, none by default): item 28. It applies even with `enabled = false`, as Koha's cron purges whatever `suggestion` says; 0 stops the server at start.

### The reader in the OPAC (11.1a)

5. **Who.** A signed-in patron who is not anonymized and whose category is not excluded. For anyone else, the routes of items 6 to 11 answer as Koha: no session redirects to `/conta/entrar`; an excluded category answers 404 (Koha redirects to `errors/404.pl`). Koha's anonymous suggestions (`AnonSuggestions`) and seeing other readers' suggestions (`OPACViewOthersSuggestions`) are both off in Koha by default and on the copy, and are left out (item 31).
6. **The list.** `/conta` links to `GET /conta/sugestoes` (`Cache-Control: no-store`): the reader's own suggestions, newest first, with title, author, the day suggested, the status in the reader's words (item 15), and the staff reason when there is one, as Koha's OPAC list shows it. Archived suggestions are listed too, as Koha does. An empty list says so and offers the form.
7. **The form.** `GET /conta/sugestoes/nova` shows the fields of item 1 that `[suggestions]` does not hide, the required ones marked, and the branch preset to the patron's branch.
8. **From a record.** The OPAC record page links to `/conta/sugestoes/nova?registro={id}`, the same link for every visitor, so the page stays cacheable. The form opens with title, author, publisher, place, series, ISBN and year read from the Instance, and the suggestion keeps the Instance (Koha: `opac-suggestions.pl` with `biblionumber`). An Instance hidden from the OPAC answers 404.
9. **Checks, in Koha's order.** `POST /conta/sugestoes/nova` with the session token:
   1. refuses a missing required field or a field outside item 1's limits, keeping what was typed;
   2. with `max_total`, refuses when the reader's suggestions made today and in the `period_days - 1` days before reach it ("You have reached the number of suggestions allowed for this period"). Koha compares the stored day with the moment `NumberOfSuggestionDays` ago, so the day at the start of the period counts only at midnight; counting whole days gives the same answer for every suggestion made after midnight;
   3. with `max_open`, refuses when the reader's pending suggestions (status pending, item 15) reach it ("You have reached the number of open suggestions allowed");
   4. refuses an identical suggestion: one of the reader's own, in any status, with the same value in every field the form sent, text compared with case and accents aside but punctuation kept (Koha: `Koha::Suggestions->search($suggestion)`, which MySQL compares under the column's `utf8mb4_unicode_ci`), and names it. On the oracle Koha's form missed a match whose only difference was an accent (`Rios do ínterior` against `Rios do interior`), though it found one in another case; the Elzevir follows the collation and refuses both;
   5. when the suggestion does not come from a record, looks for the title in the catalog: by ISBN when the suggestion has one, otherwise by title and author (Koha: `C4::Search::FindDuplicate`). Titles compare without accents, case or punctuation; the author matches a contributor when every word of one is a word of the other, in any order, so "Machado de Assis" finds "Assis, Machado de, 1839-1908". A match shows the record found, with its link, and a "Suggest anyway" button that sends the form again with confirmation (Koha's `need_confirm`). The look-up uses the OPAC search, so hidden Instances are never shown.
10. **Saving.** A suggestion that passes is stored as pending, on today's date in the library time zone, with the chosen branch or the patron's, and the page returns to the list with "Your suggestion was sent". Fields the configuration hides are not stored even when a forged form sends them (Koha deletes `OPACSuggestionUnwantedFields` before storing).
11. **Deleting.** The list offers "Delete" for the reader's own pending suggestions. `POST /conta/sugestoes/{id}/remover` with the session token deletes it with `suggestions.delete`. Koha lets the reader delete their own suggestion in any status (`DelSuggestion`); the Elzevir keeps a suggestion that staff have started working on, so that an order or a decision never loses its origin. A suggestion of another reader answers 404.

### Staff suggest for a patron (11.1a)

12. **The staff form.** With the suggestions permission (item 23), `GET /equipe/aquisicao/sugestoes/nova` takes the patron's card number, or none for a suggestion of the library itself, and the fields of item 1, all shown. The checks of item 9 apply except the limits (2 and 3), which Koha applies only in the OPAC. The patron's record links to the form with the card filled in. Koha's staff form records the librarian's own patron when no reader is named; the Elzevir's staff accounts are not patrons, so the suggestion then has none. An unknown card number is refused with the form kept. A saved suggestion returns to the worklist (item 16) with "Suggestion saved", as Koha returns to its suggestions list; the worklist and the patron's record link to the form.
12a. **From a hold queue** (`W2-21`). The hold queue of a title links to `/equipe/aquisicao/sugestoes/nova?fila={instance}` ([holds](../circulation/holds.md), item 61). The form opens with what the record gives (item 8), the quantity that would bring the queue down to three holds for each Item, when it is longer than that, and a note that cites the queue: the day, how many holds, and for how many Items. No patron is named. Staff change what they want before saving. The suggestion keeps the Instance it came from, and the check for a title the catalog already has (item 9) is skipped, as it is for a reader who suggests from a record. Koha's report only lists how many copies to buy.
13. **Reasons.** Two lists the library keeps on `/equipe/aquisicao/motivos`, with the suggestions permission: reader reasons (Koha `OPAC_SUG`, 2 on the copy), offered on the reader's form; and staff reasons (Koha `SUGGEST`, 7 on the copy), offered when staff change a status. Each works as the hold cancellation reasons ([holds](../circulation/holds.md), items 20 to 22): a name of 1 to 100 characters, unique ignoring case, added, renamed or removed, each a write in the audit log (`suggestions.change_reason`). A suggestion keeps the name as it was when chosen, so renaming or removing a reason later changes no suggestion. Both lists start empty.
14. **The record's link.** The OPAC record page offers item 8's link only while `[suggestions]` is enabled, and never for an Instance hidden from the OPAC.

### The staff worklist (11.1b)

15. **Statuses** (Koha's six built-in `STATUS` values; the copy has no custom `SUGGEST_STATUS`):

    | Status | Koha | Reader sees | Set by |
    |---|---|---|---|
    | pending | `ASKED` | Requested | the reader or staff, when created |
    | checked | `CHECKED` | Checked by the library | staff |
    | accepted | `ACCEPTED` | Accepted by the library | staff; an order cancelled (item 21) |
    | rejected | `REJECTED` | Declined | staff |
    | ordered | `ORDERED` | Ordered by the library | an order line (item 21) |
    | available | `AVAILABLE` | Available in the library | the receipt (item 22) |

    Staff may move a suggestion from any status to pending, checked, accepted or rejected (Koha's `suggestion.pl` also offers ordered and available by hand). Ordered and available are set only by the order and the receipt, so that a suggestion never claims an order that does not exist. Any status change records the day and the staff account as managed; accepted and rejected also record their own day and account (Koha `manageddate`, `accepteddate`, `rejecteddate` and the `...by` columns).
16. **The worklist.** `GET /equipe/aquisicao/sugestoes`, with the suggestions permission, shows one tab per status with its count, pending first (Koha's default `displayby=STATUS`), filtered by branch and, with item 25, by text. Each row has title, author, ISBN, format icon, the patron's name and card number, branch, the day suggested, manager and staff reason. Archived suggestions are hidden unless "Show archived" is ticked. The worklist is a staff page of its own; no patron data reaches the catalog's pages. The staff bar offers it to whoever has the permission. The patron who made a suggestion is named, with a link to the record, only to staff who may see patrons (the patrons or the circulation permission); to the others the row and the suggestion's page say "Suggested by a patron" (doc 05, section 6, rule 3; [LGPD](../circulation/lgpd.md), item 30).
17. **Changing the status.** Selected rows take a new status, an optional staff reason from the list or typed as "Other" (Koha stores the reason's text, and so does the Elzevir), and an optional staff note, in one command for all of them (`suggestions.set_status`): every row changes or none does. A row already in that status keeps its days. Staff set only pending, checked, accepted and rejected; ordered and available come from items 21 and 22. One change takes 1 to 500 rows, so one request cannot hold the writer for long.
18. **Editing.** A suggestion opens on `/equipe/aquisicao/sugestoes/{id}`, linked from its worklist row: staff edit every field of item 1, the staff note and the manager, with `suggestions.update`, which records the day and account of the last change (Koha `lastmodificationdate`, `lastmodificationby`) and leaves the status and its days alone. The page shows the status, the patron, the staff reason and what happened, each with its day and account: suggested, accepted, rejected, last status change and last edit. The status changes only on the worklist (item 17), so one rule records its days. The reader reason stays offered when its list no longer has it, so saving keeps it (item 13). The fields are checked as in item 9 without the limits and the identical check, as Koha's edit does; a refused save keeps what was typed.
19. **Manager.** Staff assign a staff account as manager, or none, to selected rows (`suggestions.set_manager`; Koha `cud-update_manager`) or on the suggestion's page. Only an active account with the purchase suggestions permission may manage (Koha refuses a manager without `suggestions_manage`, `manager_not_enough_permissions`); the select offers only those. Assigning a manager leaves the managed day alone, as in Koha. Koha's e-mail to the new manager (`NOTIFY_MANAGER`) needs a staff e-mail address the Elzevir does not keep; it is left out (item 31).
20. **Archive and delete.** Selected rows are archived or brought back (`suggestions.archive`; Koha `archived`), and deleted for good (`suggestions.delete`), each with the permission of item 23. A suggestion with an order line (item 21) cannot be deleted, whatever its status, since staff may move an ordered suggestion back to pending or rejected while the line stays; it can be archived. An ordered or available suggestion without a line (the switch brings those from Koha) cannot be deleted either. The delete button first opens a warning in the page itself, without a script dialog.
21. **Ordering** (with task 11.4). An order line made from a suggestion sets it to ordered and links the ordered Instance; cancelling that line sets it back to accepted (Koha: `Koha::Acquisition::Order::cancel` reverts `ORDERED` to `ACCEPTED`).
22. **Receiving** (with task 11.5). Receiving the order line sets the suggestion to available (Koha: `ModReceiveOrder` sets `AVAILABLE` on the suggestion of the record).
23. **Permission.** A new staff permission, **purchase suggestions**, covers items 12, 13 and 15 to 20 (Koha's `suggestions` module: `suggestions_create`, `suggestions_manage`, `suggestions_delete`). The migration gives it to every account and profile with administration, as news and pages did ([staff profiles](../operations/staff-profiles.md), item 10), and the switch gives it to Koha staff with `suggestions_manage`. The writer checks it on every command of item 3 a staff member sends.
24. **The reader's notice.** A change to accepted, rejected, ordered or available queues a notice to the patron who suggested it, when there is one (Koha: `ModSuggestion` with the letters `ACCEPTED`, `REJECTED`, `ORDERED` and `AVAILABLE`; Koha has no letter for checked, so it sends nothing then, and neither does the Elzevir). It is a seventh message of the [message preferences](../circulation/message-preferences.md), "purchase suggestion", by e-mail or to the phone, without digest or days. Koha sends it by e-mail to every reader who has an address (by SMS only with `FallbackToSMSIfNoEmail`, off on the copy), so the migration gives the message by e-mail to every patron and category, and the patron may turn it off. Each of the four notices has a built-in text and a library text as the other notices ([notices](../circulation/notices.md), items 34 to 37), with the placeholders `{name}`, `{library}`, `{title}`, `{author}` and `{reason}`, and a short text for the phone (message preferences, items 16, 21 and 23). The message shows on the three screens of the preferences (message preferences, item 6) only while the library takes suggestions (`[suggestions]` enabled); otherwise saving keeps what is stored. Migration 128 gives it by e-mail to every patron and category, the switch gives it by e-mail to every patron and category it brings, and a new category starts with it, so a new patron does too. That message alone does not keep a category from being deleted; it goes with the category. The notice (part b3b, migration 132):
    1. It is queued when the status changes, in the same transaction, after the reason given with the change is stored, so the notice says the new reason; a row already in the status queues nothing. Today staff set accepted and rejected on the worklist (item 17); the order line and the receipt of tasks 11.4 and 11.5 queue ordered and available the same way.
    2. It goes by each transport of the reader's "purchase suggestion" message: e-mail and the phone. Without the address or number it is queued as failed, as Koha's queue ends a letter without an address. There is no printed copy, since Koha prints none. Without a reader (a suggestion of the library itself) or without that message, nothing is queued.
    3. It comes from the suggestion's branch, or the reader's own when the suggestion names none (Koha: `branchcode` of the suggestion for the letter).
    4. It keeps the title, author and reason as they are when queued, as Koha writes the letter when it queues it: editing or deleting the suggestion later does not change a notice already queued. The kinds are `SUGGESTION_ACCEPTED`, `SUGGESTION_REJECTED`, `SUGGESTION_ORDERED` and `SUGGESTION_AVAILABLE`.
    5. The built-in text greets the reader, names the title and author, says the decision (the reason only in the rejected one, as Koha's `REJECTED` letter), and ends with the branch's name. An author or reason not given reads "not given". The notices screen shows the four texts and their short texts only while the library takes suggestions.
    6. The reader's data export lists what each of their notices kept (`notice_suggestions`).

### Search, LGPD, retention and the switch (11.1c)

25. **Search.** Suggestions are documents of their own in a Tantivy index beside the catalog's, kept by the same effect outbox, holding only title, author, publisher, series, ISBN, status, branch and archive flag, never the patron. The worklist's search box finds a suggestion by every word typed, each a word of its title, author, publisher or series, or by ISBN with or without hyphens, with the catalog's word rules (accents and case ignored). The whole text, trimmed, is also compared with card numbers, and the store adds that reader's suggestions, so no patron data enters the index. The search narrows every tab and every count; the branch and archive filters still apply, the text goes in the address as `busca` (at most 200 characters), and a change of selected rows returns to the same search. Catalog and OPAC searches never return a suggestion. Later tasks of the phase add orders and vendors to the same index. Triggers on `suggestions` note each suggestion added, deleted or changed in a field the index holds, and the command that made the change turns the notes into `acquisitions.reindex_suggestion` effects, whichever screen, batch or switch made it; a change of another field (the manager, the note) queues nothing. The index lives in `index/acquisitions` inside the catalog's index directory, so backups, restores and rebuilds treat both as one, and the server's indexer thread fills both, each with its own cursor. A new or dropped index is filled again from the outbox, and migration 134 queues the suggestions stored before it once. Results come in suggestion order, at most 1,000.
26. **The reader's data.** The patron's data export ([LGPD](../circulation/lgpd.md), items 8 and 9) lists their suggestions with every field.
27. **Anonymizing** a patron removes them from their suggestions and removes the reader's note, which is free text in the reader's words; the rest of the suggestion stays for the library's history (Koha's foreign key sets `suggestedby` to null when a patron is deleted).
28. **Retention.** `keep_days` in `[suggestions]` (Koha `PurgeSuggestionsOlderThan`, off by default and on the copy) deletes, once a day with the other retention work (LGPD, item 15), the suggestions that are not pending and whose last status change is before today minus that many days (Koha: `DelSuggestionsOlderThan`). A suggestion with an order line stays, whatever its status (Koha deletes it, since it finds an order's suggestion through the record rather than a link; deviation, on purpose, so a line keeps its suggestion). A suggestion never managed (no day of a status change, as one Koha brought without `manageddate`) stays, as in Koha, whose `NULL` date compares false. The run is the daily retention run (`patrons.apply_retention`), and `patrons.retention_applied` counts the suggestions deleted.
29. **The switch.** `switch-from-koha` and `migrate-koha` bring `suggestions`:
    - every built-in status as item 15; a custom `SUGGEST_STATUS` value comes as pending and the report counts it;
    - the patron, branch, Instance and staff accounts through the keys the switch already keeps, or none when Koha's row is gone or was not brought, counted in the report;
    - the reader's and staff reasons as text, and the `OPAC_SUG` and `SUGGEST` authorised values as the two reason lists (item 13);
    - the format through the library's translation of Koha item types ([complete BIBFRAME](../catalog/complete-bibframe.md), item 23e) when the code has one, otherwise none, counted in the report;
    - Koha's `budgetid`, `price` and `currency` as the suggestion's fund, price and currency, with the total computed again ([budgets, funds and currencies](budgets.md), item 22);
    - text longer than item 1 allows is cut at the limit and counted, and so is text with a control character item 1 refuses, which is taken out;
    - Koha's `managedby` is both the account of the last status change and the manager (item 19), since Koha keeps one column for both; `lastmodificationby` and `lastmodificationdate` are the last edit. A staff number whose account the switch does not bring (no login, or not staff) comes as none, counted;
    - the year is `publicationyear`, or `copyrightdate` when that is empty or 0; a year or quantity of 0 is none, and one outside item 1's limits comes as none, counted; `collectiontitle` is the series; `volumedesc`, which no field keeps, is counted;
    - a suggestion without a title or without a `suggesteddate` does not come, counted by why;
    - the reason lists take each `OPAC_SUG` and `SUGGEST` value's description, or its code when it has none, cut at 100 characters and once each ignoring case; a reason the list already has is not added again, so switching twice adds nothing;
    - a suggestion an earlier switch brought is found by its Koha number (`koha_keys` kind 11) and left as it is; one deleted since then comes again.
    `verify-koha` compares the suggestions by Koha number: status, title and patron, where a patron that did not come or was anonymized since is expected to be gone; a row left out is explained by its reason, and a suggestion under a Koha number the dump lacks is a difference. The report gives counts only and names no patron or title.
30. **The proof.** On the oracle's copy, backed up with `mysqldump` and restored afterward, `tools/koha-parity/suggestions-setup.sql` adds fictional patrons and suggestions in every status, and a recorder drives Koha's OPAC form over HTTP with fictional readers: for the same limits, reader and day, the Elzevir accepts and refuses the same suggestions as Koha, and for each status change Koha's `message_queue` and the Elzevir's notices name the same patron and letter. The switch then brings every suggestion of the copy with the same status and links.
    - **c3c1** (done): `tools/koha-parity/suggestions_switch.pl` with `suggestions-switch-setup.sql` runs inside one transaction it undoes, so no backup is needed. Koha's own code makes four fictional suggestions (`Koha::Suggestion->store`) and changes their status as the staff page's "update status" does (`suggestion.pl`, `cud-update_status`, then `ModSuggestion`). The recording `crates/elzevir-store/tests/data/koha-suggestions-oracle.sql` keeps the letters Koha queued for each change and the rows in the shape of a dump. The switch brings them with the same status, reader, branch, record and staff marks, `verify-koha` finds no difference, and for each change item 24's rule names the letter Koha queued, or none: checked and back to pending have no letter, a change to the same status and a suggestion without a reader queue nothing. Koha queues the letter by e-mail even for a reader without an address, as item 24 does with a failed notice. Koha keeps a rejection's day, staff member and reason after a later acceptance, and so does the switch.
    - **c3c2** (done): `tools/koha-parity/suggestions_limits.pl` backs up the copy with `mysqldump`, signs a fictional reader in to the OPAC over HTTP, posts the form (`cud-add_confirm`, as "Suggest anyway" does) under each scenario's limits and earlier suggestions, and restores every table whose checksum or next id changed, then checks all of them again. The recording `crates/elzevir-store/tests/data/koha-suggestion-limits-oracle.tsv` holds 18 scenarios: the period counts today and the `days - 1` days before it, in any status; the open limit counts only pending ones; the period is checked first; another reader's suggestions count for neither; and the identical check compares only the fields the form sent, ignoring case. For each, the Elzevir accepts or refuses as Koha did, except the accent noted in item 9, check 4.

## 2. Edge cases

1. `max_total = 2`, `period_days = 1`: two suggestions today refuse a third today; tomorrow the reader may suggest again.
2. `max_open = 1` with one pending and one accepted suggestion: refused; once staff check the pending one, accepted.
3. The same title twice by the same reader with the same fields: the second is refused as already suggested; with a different note, it is accepted.
4. A title whose ISBN the catalog has: the record is shown, and "Suggest anyway" stores the suggestion.
5. A forged form with a hidden field filled: the suggestion is stored without it.
6. The reader deletes a checked suggestion: refused; a pending one: deleted.
7. Staff set ordered by hand: refused, since only an order line sets it.
8. A suggestion moved to accepted twice: one notice, since the second is no change.
9. A patron without e-mail and without a phone channel: the notice is queued as failed, as Koha's queue ends with no address.
12. A suggestion accepted, then rejected, then sent back to pending: two notices, the second with the rejection's reason; back to pending sends nothing.
10. Anonymizing a patron with three suggestions: all three stay, without the patron and the note.
11. `keep_days = 30` with a rejected suggestion changed 31 days ago and a pending one from last year: the rejected one goes, the pending one stays.

## 3. Origin in Koha

- `opac/opac-suggestions.pl`: the OPAC list, form, limits, identical-suggestion and catalog checks, and deletion.
- `Koha::Suggestion::store` (status default and allowed values, `suggesteddate`, `EmailPurchaseSuggestions`), `Koha::Suggestions` (`search_limited`, `filter_by_pending`), `Koha::Patron::Category::can_make_suggestions`.
- `C4::Suggestions::ModSuggestion` (notice on a status change), `DelSuggestion`, `DelSuggestionsOlderThan`, `MarcRecordFromNewSuggestion`, `C4::Search::FindDuplicate`.
- `suggestion/suggestion.pl`: the staff worklist, status, reasons, manager and archive.
- `Koha::Acquisition::Order::cancel` and `C4::Acquisition::ModReceiveOrder` for items 21 and 22.
- `misc/cronjobs/purge_suggestions.pl`.
- Tests: `t/db_dependent/Suggestions.t`, `t/db_dependent/Koha/Suggestions.t`.

## 4. Parity

Purchase suggestions are not a parity area (CLAUDE.md, Koha parity): the interface and configuration are the Elzevir's own. The proof of item 30 still checks that the same readers are refused for the same limits and get the same notices, so a library that moves keeps its rules. The intentional differences are escaping in place of scrubbing (item 1), whole days in the period limit (item 9.2), deletion by the reader only while pending (item 11), and the order-only statuses (item 15).

## 5. Out of this version

- Anonymous suggestions (`AnonSuggestions`) and seeing other readers' suggestions (`OPACViewOthersSuggestions`): off on the copy; both would show or take suggestions without a signed-in reader.
- Filling the form from an ISBN service (`OPACSuggestionAutoFill`, off on the copy).
- Custom statuses (`SUGGEST_STATUS`, none on the copy).
- E-mail to the library on a new suggestion (`EmailPurchaseSuggestions`, off on the copy), to a new manager (`NOTIFY_MANAGER`), and the reminder of unprocessed suggestions to a fund's owner (`TO_PROCESS`, `misc/cronjobs/notice_unprocessed_suggestions.pl`), which needs the funds of task 11.3.
- A hold placed for the reader when the order arrives (`PlaceHoldsOnOrdersFromSuggestions`, off on the copy).
