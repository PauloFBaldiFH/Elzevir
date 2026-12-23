# LGPD: patron privacy tools

> Status: task 5.4 complete, parts a (anonymize a patron), b (export patron data), and c (retention periods for history and expired patrons). Items 22 to 30, the declaration of personal data and the mark per route, come from evolution roadmap item W2-09. Items 40 to 47, deleting a record made by mistake, come from item W2-27. Based on Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5 table, row 5.4), and [patrons](patrons.md) §6.

## 1. Behavior

### Anonymizing a patron

1. The `patrons.anonymize` command takes a patron ID. It is irreversible, and the command itself in `audit_log` stores only the ID.
2. It is rejected for patrons with an open loan (`patron-error-has-loans`) or active hold (`patron-error-has-holds`), and for missing or already anonymized patrons. On success, the record loses card number, surname, given name, CPF, external identifier, date of birth, email, phone, address, staff note, and OPAC password. Card number becomes `anon-` followed by the ID (it is unique and required), surname becomes empty, reading history is turned off, and `anonymized_at` stores the time. Branch, category, enrollment, and expiry remain for statistics.
3. Returned loans (`returned_loans`) and ended holds (`ended_holds`) remain without the patron. Purchase suggestions remain without the patron and the reader's note ([suggestions](../acquisitions/suggestions.md), item 27). The patron's own lists go, with their titles, sharees and links; they stop sharing other people's lists, and titles they added to those stay without them ([OPAC lists](../opac/lists.md), item 27). Their own message preferences go, and so does the record of where an import plan brought them from ([import recipe](../catalog/import-recipe.md)). Their entries in card batches go, since an anonymized patron gets no card ([patron cards](patron-cards.md), item 33). The notes they wrote about loans and nobody has seen go too ([notes about loans](loan-notes.md), item 14). They leave every routing list, and each list is numbered again ([routing lists](../serials/routing-lists.md), item 19). The account (debits, credits, and amounts paid) stays linked to the anonymized record because it is a library financial record.
4. Notices already generated remain (what was notified and when), without their destination address.
5. **`audit_log`.** Every logged command carrying the patron's card number or CPF loses personal fields from the object representing that patron (the fields in item 2 and the password hash from Koha migration). The rest of the command remains, and a namesake with a different card number and a different CPF is untouched. The lines of the patron's loans and holds lose the patron too (item 35). Identifiers come from the current record and logged edits (`patrons.update`). If an object for the patron carries another of their identifiers (old card number alongside CPF), that identifier is searched too, until no new ones appear. The external identifier is cleared but finds nothing: another institution gives it, so a corrected one may be another patron's by then, and every command that carries it carries the card number too. The values the Koha migration gives patrons, external identifiers and additional fields, never enter the log, only how many. The restrictions the staff place and lift name the patron by number and not by card, so their entries are found through the patron's History and lose the reasons and the text for the patron ([suspension](suspension.md), item 21). The reasons of manual charges and credits and the notes of voids go the same way ([account](account.md), item 44).
6. **On screen.** The edit form (`/equipe/leitores/{id}/editar`, patron permission) has an "Anonymize" section explaining what will be erased and a checkbox "I understand this cannot be undone." Submission goes to `POST /equipe/leitores/{id}/anonimizar`. An unchecked box returns 422 with the notice. A rejection redisplays the form with its message (422). On success, redirect (303) to patron search with "The patron has been anonymized."
7. An anonymized patron disappears from search, the record page (404), the form, OPAC login, and SIP2. Rerunning Koha migration does not restore loans or holds for that patron.

### Exporting a patron's data

8. The `patrons.export` command receives the patron ID and only records in `audit_log` that staff made a copy (who and when), as with opening the record. A missing or anonymized patron is rejected.
9. The copy is a JSON document (`"format": "elzevir-patron-export/1"`) containing everything Elzevir stores about the patron:
   - `patron`: the whole record, with full CPF and branch and category names. The OPAC password appears only as `opac_password` (yes or no), never as the hash;
   - `loans`, `returned_loans`, `holds`, `ended_holds`: open and returned loans, active and ended holds, each item with barcode and title, and an active hold with when the patron asked to cancel it (`cancellation_requested_at`; [holds](holds.md), item 41);
   - `loan_notes` and `notice_loan_notes`: the notes about the loans they have, and what a message to the library that has not gone says of one ([notes about loans](loan-notes.md), item 14);
   - `account_lines` and `account_offsets`: the account line by line and movements between lines;
   - `restrictions`, `notices`, and `notice_items`: suspensions and blocks, generated notices, and the items in each notice;
   - `suggestions` and `notice_suggestions`: the patron's purchase suggestions, and what each decision notice kept of its suggestion ([suggestions](../acquisitions/suggestions.md), items 24 and 26);
   - `notice_payments` and `notice_payment_lines`: what each payment receipt sent by e-mail says ([messages about the account](account-messages.md), item 5);
   - `notice_placed_holds`: the title and the pickup branch of a hold just placed, until its message goes ([notices of a renewal and of a hold placed](renewal-and-hold-placed-notices.md), item 6);
   - `former_cards`: the numbers of the patron's replaced cards, with the day of each replacement ([patrons](patrons.md), item 30);
   - `detail_request`: the patron's request to change their details that waits, with the fields asked and when ([patron account](../opac/patron-account.md), item 52);
   - `policy_consent`: what the patron answered to the library's privacy policy, with the day and the address of the policy ([privacy policy](../opac/privacy-policy-consent.md), item 10);
   - `erasure_request`: the patron's request to erase their data, with the day asked and the library's answer ([patron account](../opac/patron-account.md), item 83);
   - `card_batches`: each card batch entry naming the patron, with the batch's number, description and the entry's position ([patron cards](patron-cards.md), item 33);
   - `routing_lists`: each routing list naming the patron, with the subscription's title and branch and the patron's position ([routing lists](../serials/routing-lists.md), item 19);
   - `lists`: the patron's own lists with their titles, sharees and waiting links, and the lists shared with them by name and owner ([OPAC lists](../opac/lists.md), item 28);
   - `message_preferences`: the patron's own choices of messages, without the category's defaults ([message preferences](message-preferences.md));
   - `messages`: the messages for the patron and those about the patron for the desk, with their days ([patron messages](patron-messages.md), item 7);
   - `batches`: what each batch changed in the patron, with its number and day and the value before and after ([changing many patrons](patron-batches.md), item 2);
   - `donor`: whether the patron is a donor of the library, with the staff's notes and the day registered ([gifts](../acquisitions/gifts.md), item 12);
   - `origins`: where an import plan brought the patron from, with the ID they have in that system;
   - `record_access`: when the record was opened, the CPF shown, or a copy made, without identifying who did it (the login is staff data, not patron data).
   Each list includes every table column, so a new column appears automatically.
10. Audit entries appear only as `record_access`. Registration and edit commands are represented by the record itself.
11. **On screen.** The edit form (patron permission) has a "Patron data" section with a "Download data" button submitting to `POST /equipe/leitores/{id}/exportar`. The response is `leitor-{id}.json` for download (`Content-Disposition: attachment`, `Cache-Control: no-store`). The `audit_log` write happens before data leaves the server. The library is responsible for delivering the file to the requesting patron (LGPD, art. 18, II, and art. 19).

### Retention periods

12. Three periods in `[privacy]` in `elzevir.toml`, in days, both off by default:

    ```toml
    [privacy]
    reading_history_days = 730      # histórico com leitor por até 2 anos
    anonymize_expired_days = 1095   # leitor vencido há 3 anos é anonimizado
    donor_days = 1825               # doador (pessoa) de há 5 anos perde nome e contato
    ```

    The third is for the donors who are not patrons ([gifts](../acquisitions/gifts.md), item 11).

    An unknown key in the section is a server startup error.
13. **History.** With `reading_history_days`, a returned loan or ended hold dated (in the library time zone) before today minus the period loses its patron link, even for a patron who consented to retention. The record stays without the patron, as in item 3. The lines of the audit log follow item 37.
14. **Expired patrons.** With `anonymize_expired_days`, a patron whose expiry is today minus the period or earlier is anonymized as in item 2, with `audit_log` cleanup (item 5). A patron with an open loan, active hold, or outstanding debt on the account stays as is and is counted separately. Staff resolve the outstanding issue and the next run anonymizes the patron.
15. **When it runs.** The server applies retention on startup and then hourly, alongside fines and notices, via `patrons.apply_retention`. The command only acts on the first run each day (`daily_runs`). The operational log records `patrons.retention_applied` with counts of history entries that lost their patron links, patrons anonymized, patrons skipped for outstanding issues, and purchase suggestions deleted under `keep_days` of `[suggestions]` ([suggestions](../acquisitions/suggestions.md), item 28), and donors whose data was erased (`donors`), or `patrons.retention_failed`.
16. An anonymized patron is never deleted. The record stays for statistics and the account. Deletion exists only for a record made by mistake (items 40 to 47).

### What the browser never keeps

17. **No patron data stays in the browser (evolution roadmap item W1-17).** Every answer of a private area carries `Cache-Control: no-store`, so the browser keeps it neither in its HTTP cache nor in the page cache that "back" reads: after signing out, going back asks the server again and gets the sign-in page. The rule is decided in **one place, by the kind of route** (`security::RouteClass`, applied by the router's `keep_private` layer), and not handler by handler:
    - **Private:** the staff interface (`/equipe` and everything under it), the patron's account (`/conta` and everything under it), the patron's API (`/api/v1/patron` and everything under it), and **any address the list below does not name**, so that a new route is private until someone declares it public.
    - **Public:** the OPAC home, `/search`, `/record`, `/listas`, `/news`, `/page`, `/media`, `/capa`, `/repository`, `/oai`, `/sru`, `/cgi-bin` (the Koha addresses), `/static`, and the rest of `/api/v1`. A public page that shows something of the signed-in patron (the home panel with the first name) still sets the header itself, as before.
    - It covers every answer of the area, whatever its status: pages, HTMX fragments (the patron card, the patron search, the bar), downloads and exports, refusals, redirects to the sign-in page, and "not found".
    - **A handler's own `Cache-Control` stands.** The answers that already say `no-store` (the route that reveals the CPF, the exports, the reports) keep their header. A private-area answer that is a file without patron data may say otherwise, and keeps what it says: the relator list of the cataloguing form (`private, max-age=86400`) and the print images (`private, no-cache`). Nothing else in a private area may set a weaker policy: `crates/elzevir/tests/private_pages.rs` asks the running server for every route of the three areas, signed in and not, and names one by one the exceptions it meets.
18. **Signing out clears the cache.** The answer to `POST /equipe/logout` and to `POST /conta/sair` carries `Clear-Site-Data: "cache"`, which makes the browser drop what it kept of the site, pages kept for "back" included. A browser that ignores the header keeps nothing private anyway, by item 17.
19. Session expiry by inactivity keeps its fixed period here; the period, the warning before it and the kept draft become library choices in item `W2-28`. The mark "personal data" per route, which lived in code here, is in the screen registry since item `W2-09` (items 28 to 30).

### Reading a patron's History

20. **Reading the History is an opening (evolution roadmap item W1-15).** The History of a patron ([history](../catalog/history.md), section 5) is logged as an opening of the record (`patrons.view`) before it leaves the server, so who read a patron's trail is itself in that trail. An anonymized patron's History is shown to no one. Koha keeps `action_logs` after deleting a patron and shows them in its log viewer; the Elzevir empties the personal fields of the log on anonymization (item 5), takes the patron off their loans and holds there (item 35) and does not show the trail at all. For the same reason an Item's History names a patron only for staff who may see patrons and only when the patron keeps a reading history ([history](../catalog/history.md), section 6).

### The patron reading their own history

21. **Own history, under consent, within the period (evolution roadmap item W1-13).** The OPAC account shows a patron their own reading history only while they keep one ([patron account](../opac/patron-account.md), items 54 to 58). The page applies the retention period of item 13 when it reads: a return dated before today minus `reading_history_days` is not shown even if the daily run of item 15 has not yet taken the patron off the row, so the period is the same on screen and in the database. An anonymized patron has no account and no page (item 7). Nothing is stored for the page and nothing is logged about a patron reading their own data.

### Where personal data is declared

22. **One declaration (evolution roadmap item W2-09).** `data/elzevir/personal-data.json` names every table that keeps data about a patron. For each it gives the columns that reference the patron (`links`), or what the table follows to reach the patron when no column of its own does (`through`: the lines of an account, the notices, the card number inside a logged command); its **personal** columns, which identify or describe the person (name, document, card number, contact, address, free text in the patron's or staff's words about them); its **other** columns; the keys of the data export (item 9) that carry it; and what anonymizing the patron does to its rows (item 25). `cargo xtask codegen` validates the file and generates `elzevir_data::personal_data::PERSONAL_TABLES`, which the store, the tests and later readers use. Staff accounts are staff data and are not declared here. Data about staff that a patron's row holds (who managed a suggestion, who wrote an account line) is an other column.
23. **Nothing goes undeclared.** A store test opens a migrated database and fails when a table with a foreign key to `patrons` is not declared, when a declared table's links differ from its foreign keys, or when a declared table has a column the declaration does not classify. A new table or column of patron data therefore fails the suite until someone says whether it is personal and how the export and the anonymization treat it.
24. **The export follows the declaration.** The data export carries exactly the keys the declaration names, no more and no fewer, and a declared table that holds a row of the patron shows it under one of its keys. Every declared table has at least one key: a table the export leaves out is refused by `codegen`.
25. **The anonymization follows the declaration.** Each table has one treatment: **deleted** (its rows go), **unlinked** (its rows stay without the patron, the link and the personal columns empty: the history, ended holds and purchase suggestions of item 3), **cleared** (its rows stay with the anonymized record and lose their personal columns: the notices of item 4 and the restrictions, with what the staff wrote on them), **kept** (its rows stay with the anonymized record and hold no personal column: the account and what a notice was about), **refused** (a patron with such a row is not anonymized: loans and holds, item 2), or **custom** (the store does it by hand, for the reason the declaration states: the record itself, the routing lists that are numbered again, and the audit log of item 5). The store runs the statements `codegen` generates for the first three, so a table declared later is anonymized without new code.
26. **A table the anonymization would leave with personal data is refused.** `codegen` refuses a table that is kept or refused while it has personal columns, a custom, kept or refused table without its reason, and a cleared table without personal columns. A store test anonymizes a patron with a row in each table the fixture can fill and fails when a declared table still holds one of the patron's personal values, or when a table lost or kept rows against its treatment.
27. **Personal columns never enter the catalog's search index.** A test indexes the catalog after a patron borrowed, held and suggested, and searches for every personal value the declaration marks for that patron, in the staff and public scopes, without a hit. The same declaration later decides which staff pages may show a patron (the mark per route of item 19) and which report columns need the patrons permission (items 28 to 33).

### Which staff pages may show a patron

28. **The mark per route (evolution roadmap item W2-09).** The registry of staff screens (`data/elzevir/staff-screens.json`) marks with `"patron_data": true` each screen and each support route whose answers may show a patron's name, card number or ID number: the patron's record and its pages (edit, guarantors, History, the account's and the holds' History, receipts), the patron search, the requests to change details, the patron cards, a patron import batch, the desk's return, the holds to pull and waiting, the notices to print, the purchase suggestions' worklist and page, and a subscription's routing list with its guide. `cargo xtask codegen` turns the marks into the list `PATRON_DATA_ROUTES`; the field accepts `true` or nothing.
29. **The mark keeps the answer out of the browser.** A marked route answers `Cache-Control: no-store` even if its handler set a weaker policy. Item 17 already gives `no-store` to the whole staff area; the mark makes sure that no future exception of item 17 reaches a page with a patron.
30. **No unmarked page shows a patron, and a marked page outside Patrons and Circulation names one only to who may see patrons.** A test starts the server on the staff export's 200 records with a fictitious patron who borrowed the first Item, holds a second record, suggested a purchase and keeps a list, and asks for every staff route the web crate declares, with `1` for each parameter, plus the catalog search and the bar with the patron's name. Signed in with every permission, no route without the mark may answer with the patron's surname, card number or ID number. Signed in without the patrons and circulation permissions (the two that let staff see patrons), no marked route outside the Patrons and Circulation hubs may either (doc 05, section 6, rule 3). The first run found the purchase suggestions naming the patron to any staff member with the suggestions permission: the worklist, the suggestion's page and the receipt form now say "Suggested by a patron" without the name to staff without those permissions ([suggestions](../acquisitions/suggestions.md), item 16).

### Which report columns may show a patron

31. **Each report source declares its projection (evolution roadmap item W2-09).** The Report Studio builds reports on projections, not on tables. Each source it offers declares, in one place (`elzevir_app::reports::projections`, `BlockSource::projection`): the **domain that owns it** (catalog for the inventory sources, circulation and patrons for the totals per assigned branch, acquisitions for the fund comparison), the **permissions** it asks for, the **column that restricts it to a unit** (none for the institution-wide catalog, the branch name for the branch totals, the fund code for the fund comparison), and its **personal fields**, each with the personal column of item 22 it comes from. The web and the store read the permissions from the declaration: the circulation totals need the staff interface, the Studio and circulation permissions, and the fund comparison needs the staff interface and Studio permissions plus one of budgets, funds or all funds, as before. A source added to the Studio does not compile until it declares its projection.
32. **A projection that shows a patron asks for a permission that may see patrons.** A projection with a personal field asks for the patrons or the circulation permission (doc 05, section 6, rule 3). No projection has a personal field: every source is either the catalog or an aggregate count. Patrons are read by the reports of blocks, whose fields are declared in the report model (item 33a).
33. **No projection reads a personal column it does not declare.** A store test opens a migrated database, records through SQLite's authorizer every column each projection reads while it runs (the inventory sources, the patron and circulation totals per branch with both groupings, the fund comparison), and fails when one of them is a personal column of item 22 that the projection does not declare as a personal field. A projection may read the column that links a row to a patron to count or to join, never the person's data. The test also fails when a declared personal field's origin is not a personal column of the declaration.

33a. **The report model declares each personal field (evolution roadmap item RS4-02).** A report of blocks reads entities declared in `elzevir_app::reports::model`. A field that comes from a personal column of item 22 is declared personal, with the permission it needs, which must be one that sees patrons: today **see patrons** for all of them. Tests compare the two declarations both ways, and run some thousand reports drawn at random while SQLite's authorizer refuses every personal column to a report that does not say it reads one. An anonymized patron has no value in any of them, whatever is left in the columns. Each page and each file with one writes a line in the History of the staff account that asked for it, with the fields and without the patrons ([reports](../operations/reports.md#patrons-in-a-report)).

### The patron's own copy

34. **The patron downloads their own data (evolution roadmap item W2-26).** On the OPAC account's Privacy page the patron signed in downloads the document of item 9 themselves, after typing their password again, as `meus-dados.json`; it is the same document staff would download, read by the same function ([patron account](../opac/patron-account.md), items 64 to 70). It is not logged, since item 8 records staff taking a copy. The same page says what is kept (one line per section of the document), for how long (sentences generated from items 12 to 15 and the purchase suggestions' period), and how often staff opened the record per month, from `record_access`, without naming them. Item 11 still holds for a patron who asks at the desk.

### Loans and holds in the audit log

Decided by Paulo on 2026-12-21, before the Microsoft Store release: what a patron read must not stay in the staff's log when the patron keeps no reading history or asked to have it forgotten. Until then a returned loan lost its patron at check-in, and `audit_log` still said, with no time limit, who had borrowed the Item, which staff with circulation permission read in the patron's History.

35. **Which lines.** The logged commands of a loan (checkout and its undo, renewal, check-in) and of a hold (placed, cancelled, suspended or resumed, the staff's actions on a hold waiting for pickup, its move in the queue, the patron's request to cancel one, and the check-in or the reading that ended it). They lose the patron once the loan or hold has ended. A loan or hold the patron still has keeps every line of its own, because the library needs to know who has the Item. An earlier loan of the same Item to the same patron has ended, so its lines go. A line logged before the History could name its Item (before migration 216, when the barcode has changed since) counts as ended when the patron has no open loan. A checkout that returned the Item from another patron ([desk exceptions](desk-exceptions.md), item 31) is a line of both: it loses each of them when their own loan has ended, and losing the one who gave the Item back leaves the borrower named.
36. **What is left.** The line leaves the patron's History, and the command keeps everything but the patron: when, which staff account, the Item, the desk and the desk exception with its reason. The Item's History still shows it, as "Lent to a patron". It cannot be undone. Payments, write-offs, suspensions and changes of the record stay: they are the library's financial record and the record itself, not a reading history. So the library keeps what it needs to charge a late, lost or damaged Item, on the patron's account, which names the Item ([fines](fines.md)).
37. **When.**
    - **At once,** when the patron forgets their history ([patron account](../opac/patron-account.md), item 74), for the part they chose, and when the patron is anonymized (item 2).
    - **On the first run of each day** (item 15), for every patron who keeps no reading history, anonymized ones included. It covers everything that had ended by then, so the first run after this version also cleans what older versions left. Until that run the desk still finds the patron of a loan returned the same day, to undo a mistake or when damage is noticed after the return. Koha keeps such a trail without a limit: `action_logs` keeps the borrower of each loan, and `StoreLastBorrower` the last borrower of each item.
    - **On the same run, with `reading_history_days`,** for every patron: a line written before today minus the period, whose loan or hold has ended. Each line counts from its own day, so the checkout may leave some days before the check-in.
38. **The Koha switch.** The switch logs how many loans and holds each write brought, not the rows: they named each loan with its Koha borrower number, whether or not the patron keeps a reading history. The first run of the day replaces the rows an older version logged by their count.
39. **Reported.** `patrons.retention_applied` in the operational log also counts the lines that lost their patron (`log_lines`), and never names one.

### Deleting a record made by mistake

40. **Two ways, one normal (evolution roadmap item W2-27).** Anonymizing (items 1 to 7) is how a patron leaves the library. **Deleting** is only for a record that should never have existed: a person registered twice, a test, a name typed into the wrong form. The record goes completely, with no trace of the person, so it is offered only when nothing ever happened with it.
41. **Movement.** The `patrons.delete` command is refused while the patron has any movement. Movement is anything the library or the person did with the record:

    | Movement | What counts |
    |---|---|
    | loans | an open or returned loan, or a day of latest checkout on the record (which stays when a patron keeps no reading history) |
    | holds | an active hold, or an ended one that still names the patron |
    | account | any line of the account, paid or not |
    | restrictions | a suspension or block, ended or not |
    | notices | any notice generated for the patron |
    | messages | a message on the record ([patron messages](patron-messages.md)) |
    | requests | a purchase suggestion, a request to change details that waits, a request to erase the data, answered or not, a new-issue alert |
    | cards | a replaced card, an entry in a card batch |
    | lists | an OPAC list of theirs, shared with them or with a title they added, a place on a routing list |
    | guarantor | the patron is the guarantor of another patron |
    | donor | the patron is a donor of the library ([gifts](../acquisitions/gifts.md)) |
    | desk | a circulation command in the audit log that still names the patron |

    What only describes the record is not movement and goes with it: additional fields, message preferences, the password and its recovery link, linked Telegram chats, the patron's own guarantors, the note of where an import brought the record from, and the values a batch changed ([changing many patrons](patron-batches.md), item 2).
42. **Declared, not listed in code.** Each table of the declaration (item 22) with a column that references the patron says, in `movement`, which of those columns are movement and of which kind; the others go with the record. `codegen` refuses a table that does not say, so a table declared later blocks the deletion or goes with the record by decision, never by oversight. A table that follows another (`through`) says nothing: its rows exist only with the rows of the other.
43. **In one transaction.** The check and the deletion are one command of the writer, so a loan made a moment before is seen, and a loan sent a moment after finds no patron. An anonymized patron and an unknown number are refused as unknown (item 16).
44. **The audit log.** The logged commands that name the patron lose the personal fields, as in item 5 (card numbers and CPFs, current and former). The command itself logs only the patron's number and who did it.
45. **A number is never used again.** The number of a deleted (or merged) record is not given to a later patron, so the lines of the log about the old number never show in another person's History. A new patron's number comes after every number on file and every number the log names.
46. **On screen.** The edit form, for who may anonymize and delete patrons (Koha: `borrowers.delete_borrowers`), has a "Delete a record made by mistake" section. Without movement it explains what goes and has a checkbox "I understand this cannot be undone"; submission goes to `POST /equipe/leitores/{id}/apagar`. With movement there is no button: the section names each kind of movement found, says that such a record is not deleted (the source: this rule of data protection, which no setting changes), and points to anonymizing, on the same page. An unchecked box returns 422 with the notice. A refusal redisplays the form (422), and the section then names the movement that appeared meanwhile. On success, redirect (303) to patron search with "The record was deleted."
47. **After it.** The record, its History and its edit form answer 404, search and sign-in do not find it, and its card number and CPF are free for another patron. Koha's number of the record leaves `koha_keys` too: if the record is still in Koha, the next run of the switch brings it again, and the verification reports it as missing until then.

### The patron asks for the erasure (evolution roadmap item W2-26)

48. **The request.** A patron asks on the OPAC's Privacy page for their data to be erased (LGPD art. 18, IV and VI; [patron account](../opac/patron-account.md), items 79 to 83), confirming with their password. The request never erases by itself: a member of the staff answers it, because open loans and holds must be settled first and the act cannot be undone.
49. **Carrying it out** is the anonymization of items 1 to 7, with the same refusals, only while the request waits (`patrons.approve_erasure`). The log keeps the patron's ID and that it was at their request. **Declining** needs a reason, which the patron reads.
50. **An open loan.** The request is accepted and waits. Both the patron and the staff see that the loan stands in the way, and carrying it out is refused with `patron-error-has-loans` until it is checked in.

### The service in progress

51. **One pointer, on the server alone (evolution roadmap item W2-05, PR 1).** Opening a patron record makes that patron the session's service in progress ([interaction specification](../../UI_BIBFRAME_INTERACTION_SPEC.md), §24.4, item 5). The pointer is the patron's number, kept in the memory of the staff session and nowhere else: not in the database, an address, a cookie or a page. A restart of the server drops it with the sessions.
52. **The browser learns only that there is one.** The header's "Back to the service" button is the same for every patron. The staff route behind it finds the patron through the session, asks for the record's own permission, and the opening that follows is logged as any other. The question "Lend to …?" inside an Item's checkout box is the one place where the patron's name shows on a catalog screen: the patron side answers it at that moment, to who may open the record, logs it as an opening, and the page drops it when the box closes.
53. **It ends** when the operator ends the service, opens another patron, signs out, or loses the desk permission; when the session ends; when the patron is anonymized, merged or deleted; and after the time without a request of that session that the library chose, 15 minutes until it chooses ([policy choices](../operations/policy-choices.md), item 32). Two sessions of the same account never share it.
54. **An end by a gesture is logged (W2-05, PR 3).** "End service", `Esc` twice, and reading the next patron's card in the checkout field each write one entry, `patrons.end_service`, with the account and the patron whose service ended; it shows in that patron's History as "Service ended". Reading the next card also logs the opening of the next record, so the change leaves two entries. The ends nobody asked for (the time without activity, signing out, an anonymized, merged or deleted patron) are not logged. The entry is not an opening, so it does not count in the openings of item 34.

### The index of names

40. **An anonymized patron leaves the index of names (evolution roadmap item W2-08).** The search by name reads a text index inside the database ([patrons](patrons.md), item 52). Anonymizing, merging away or deleting a patron takes them out of it in the same transaction, and the words leave the index's own pages at once (`secure-delete`), not when a later compaction reaches them: a test looks for the name in the raw pages of the index. The declaration of item 22 covers the tables with a column that references a patron; the index has none, so this item and its test cover it. The index is made only of what the `patrons` and `patron_field_values` tables hold, so it adds nothing to the patron's copy (item 9).

## 2. Origin in Koha

- `members/deletemem.pl` and `Koha::Patron::safe_to_delete` (`reference/koha/Koha/Patron.pm`): refuse to delete a patron with loans, with a debt (`has_debt`), who is a guarantor (`has_guarantees`), or who is the anonymous patron, and ask for confirmation, listing holds and pending suggestions. The rest (returned loans, notices, paid account lines) does not stop Koha, which moves the record to `deletedborrowers`. Items 40 to 47.

- `Koha::Patron::anonymize` (`reference/koha/Koha/Patron.pm`): rejects patrons with loans, clears personal columns, and marks `anonymized`. Koha fills required fields with random text. Here the card number becomes `anon-{id}` and the other fields become empty.
- `C4::Output::output_with_http_headers` (`reference/koha/C4/Output.pm`): every Koha page answers `Cache-Control: no-cache`, and the OPAC pages with the patron's own data add `no-store` (`force_no_caching`, for example `opac-readingrecord.pl`). The staff pages, the patron's record among them, stop at `no-cache`. Elzevir uses `no-store` for the whole staff interface and the whole patron account (item 17): on a shared desk computer, the next person must not read the last patron's record with "back".
- Koha has no patron data copy. The `GDPR_Policy` preference only requests consent to the privacy policy in OPAC.
- `Koha::Old::Checkouts::anonymize` and `misc/cronjobs/batch_anonymise.pl --days`: history remains without the patron (item 13).
- `misc/cronjobs/cleanup_database.pl` with `PatronAnonymizeDelay` (`Koha::Patrons::search_anonymize_candidates`): anonymizes those whose expiry was more days ago than the period (item 14). `LockExpiredDelay` and `PatronRemovalDelay` have no equivalents (item 16 and deviations).

## 3. Parity

`livre`. Evidence: `crates/elzevir-store/tests/personal_data.rs` and `crates/elzevir/tests/personal_data_index.rs` (items 22 to 27), `crates/elzevir/tests/patron_boundary.rs` (items 28 to 30), `crates/elzevir-store/tests/patrons.rs` (changed card number and namesake spared in `audit_log`, second anonymization rejected), `crates/elzevir-store/tests/koha_migration.rs` (rejection with loans, history and account preserved without the patron, migration `audit_log` cleaned only for the patron, another migration run, export with record without hash, loans, holds, account and `record_access`, no other patron's data, copy rejected after anonymization), `patron_privacy` unit test, and `crates/elzevir/tests/patrons.rs` (permission, download with attachment header, confirmation, redirect, record 404, empty search). Audit log (items 35 to 39): `crates/elzevir-store/tests/patron_loan_log.rs` and `crates/elzevir/tests/patron_history/reading_history.rs`. Periods: `crates/elzevir-store/tests/patrons.rs` (old history without the patron and recent history with them, only expired patron without outstanding issues anonymized, debt and loans spare patrons, same date does not repeat and the next day runs), `patron_retention` unit test (day count), and `crates/elzevir/src/config/mod.rs` (`[privacy]` section).

## 4. Edge cases

1. Patron changed card number and kept CPF: original registration with old card number is found by CPF.
2. Patron changed card number and removed CPF in the same edit: the logged edit has the new card number, and the old one is found only if another entry links it to that patron (item 5).
3. Patron with outstanding debt: staff anonymization succeeds and debt stays on the anonymized record's account. Item 14 retention does not anonymize them while they owe.
4. History period of 1 day: a loan returned yesterday retains the patron. One returned the day before yesterday loses the patron.
5. A patron borrows again the Item they returned last week: the lines of the first loan go, and those of the open one stay.
6. A patron forgets only their loans: the lines of their ended holds stay until the period or until they forget those too.

7. A patron who keeps no reading history placed a hold, cancelled it, never borrowed, and the first run of the next day has passed: nothing about the hold names them any longer (item 37), so the record has no movement and may be deleted. A patron who ever borrowed keeps the day of the latest checkout and may not.
8. A patron with a guarantor, and nothing else: the record may be deleted, and the link goes with it. The guarantor's own record may not while it guarantees someone.
9. The box is ticked, and before the form arrives another desk lends to the patron: refused, naming the loan.
10. The deleted record had the highest number: the next patron gets a number after it (item 45).

## 5. Deviations

- Koha anonymizes patron and history in separate steps (`anonymize` and `batch_anonymise.pl`). Here one command does both for the patron.
- Koha leaves `action_logs` untouched. Elzevir cleans `audit_log` (items 5 and 35).
- Koha's `StoreLastBorrower` (off by default) keeps the last borrower of an item even when the patron chose no history. Elzevir has no equivalent today, and the desk has until the next day's run (item 37); whether to offer one is still open in the triage of Koha's preferences.
- In Koha, `batch_anonymise.pl` spares patrons who chose to keep history "forever" (`privacy = 0`). In Elzevir the patron only chooses whether to keep history, and the library's period applies to everyone (item 13).
- Koha anonymizes expired patrons only if they are also blocked (`LockExpiredDelay`) and does not check debt. Elzevir does not block accounts and spares patrons with debt (item 14).
- Koha deletes a patron with history, holds, notices or paid account lines, and keeps the whole record in `deletedborrowers`. Elzevir deletes only a record without movement and keeps nothing of it (items 40 and 41); the others are anonymized.
- Koha refuses to delete one's own record. In Elzevir staff accounts are not patron records, so the case does not exist.
- Koha can delete anonymized patrons (`PatronRemovalDelay`). Elzevir keeps them (item 16).

## 6. Limits

Outside the command's reach: server logs on disk, earlier backups, printed copies of notices and receipts, and the copies of notices in the library's mailbox ([notices](notices.md), item 18d). The library manages them under its retention policy.
