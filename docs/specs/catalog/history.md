# Focused block history (v0)

> Status: v0, task 2.14. Basis: [editing](editing.md), item 18 (`audit_log` records who edited), and the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md). Task criterion: **every edit to a Work, Instance, or item shows the author and time, visible only to catalogers**.

## 1. Behavior

### Record

1. Every command recorded in `audit_log` includes its application time in UTC (`YYYY-MM-DDTHH:MM:SSZ`), supplied by the database in the same transaction, alongside the author (`actor`) already stored.
2. Each catalog command identifies the Works and Instances it touched in a dedicated table (`audit_entities`) written in the same transaction. A pure app-layer function (`history::touched`) supplies the association from the command and its result:
   - family created in the interface or imported: Work and Instance;
   - Work created alone: Work;
   - new Instance of a Work: Work and Instance;
   - imported record or description replaced by import: Instance;
   - edit to Work: Work. Edit to Instance: Instance;
   - item grid saved or item added: Instance (the item appears in Instance history);
   - a slice of a batch of records ([record batches](record-batches.md)): each Work or Instance it changed, with the number of the batch;
   - statements for an entity: that entity.
3. Migration 37 creates the time column and table and derives touched entities from existing edits to Works, Instances, and items. Their times were not stored and appear as "before history." Imports and creations from before the migration do not appear in history.

### Screen

4. The focused Work or Instance block form, visible only to catalogers ([editing](editing.md), item 25), ends with a **History** button that shows and hides the list. On first use the screen reads `GET /equipe/acervo/obra/{id}/historico` or `.../instancia/{id}/historico` (no session: 401. No `cataloguing` permission: 403) and shows up to 100 rows newest first.
5. Each row reports when (UTC from the server, displayed by the script in the viewer's time zone and format), who (account login, or "import or command line" without an account), and what: "Created", "Copied from" with the name of the server ([copy cataloging](copy-cataloging.md), item 30), "Imported from file", "Changed:" with form labels for the edited parts in edit order (BIBFRAME properties by ontology label), "Description replaced", or the number of saved items.
6. The changes for each command come from that command's JSON in `audit_log`. Commands this version cannot describe show "Other change" without error. A record made from photographs of the publication is known by its kind, because its entry keeps only where each part came from, and its line says so.

## 2. Source in Koha

- `C4::Log::logaction` writes to `action_logs` (module `CATALOGUING`, actions `ADD`, `MODIFY`, `DELETE`) when the `CataloguingLog` preference is enabled. The screen is `tools/viewlog.pl`, with a record filter.
- Here recording is independent of preferences. The `audit_log` is already the source of truth for writes (doc 05, §1) and history only reads it.

## 3. Parity

`livre`: interface. History shows which parts changed. Previous values are available in the command JSON.

Tests: `crates/elzevir-app/src/history.rs` (parts and entities for each command), `crates/elzevir-store/tests/editing.rs` (Work and Instance history after import and edit), and `crates/elzevir-web/tests/staff_catalog.rs` (route, permissions, and form).

## 4. Every entity (evolution wave 1, `W1-15`)

The audit log is written for every command and, until this card, read only for Works and Instances. This section extends the link to every entity whose history a later slice shows.

1. **One declaration per command kind.** A pure function of the application, `audit_entities::touched`, says for each command and its result either the entities it touched or why it touches none. It is one `match` per command family with no catch-all arm (`clippy::wildcard_enum_match_arm` is denied in that module, and a test reads the module for `_ =>`), so a new command kind that does not declare does not compile.
2. **Entities.** Hub, Work, Instance and Item keep the numbers of migration 37 (1 to 4). Then: patron (5), placed hold (6), account line (7), agent authority (8), subject authority (9), subscription with its issues and routing list (10), vendor (11), basket (12), order line (13), invoice (14), fund (15), budget (16), staff account (17), staff profile (18), branch (19), patron category (20), circulation policy (21), the institution's circulation rules as one entity (22, id 1), and a row of institution settings (23: catalog settings id 1, appearance id 2), and a server that records are copied from (24). The numbers never change once released.
3. **A loan is not an entity of its own.** An active loan and a returned loan are different rows with different ids, and retention anonymizes returned loans, so a loan id does not last. Checkout, renewal and check-in go into the history of the Item and of the patron; the loan's history is the Item's history over the loan's dates. A hold is an entity while placed, for the same reason: an ended hold becomes a new row.
4. **Names that are not ids.** Circulation commands name the Item by barcode and a few staff commands name the account by login. The store turns them into ids in the command's own transaction. A name that no longer resolves links nothing, and the command's entry keeps what it named.
5. **Declared as touching nothing**, with the reason: periodic runs and batches that do not list what they changed (overdue charges, long overdue, hold expiry, notices, automatic renewal, retention, inventory, cover lookups); bulk imports and the steps of the switch from Koha, which keep their own report; rows of a register, which has one History for all of them (section 13); saved searches and lists of a person, codes; the assistant's and repository's internal settings; and a patron's own lists, because what a patron keeps there is reading interest and staff histories do not show it ([LGPD](../circulation/lgpd.md)).
6. **Where it is written.** The store links every command after applying it, at the one point where commands are applied, in the same transaction, so a refused command links nothing.
7. **The past, from the log (migration 216).** Migration 216 links the commands already in `audit_log` from what each command's JSON names, by the same rules as item 1, in the migration's transaction. It is idempotent: a link that exists stays and is not doubled. Its limits, each because the log does not hold the fact: a creation names its entity only in its result, which is not logged, so the creation of a patron, hold, account line, basket or other record before the migration is not in that record's history (as creations before migration 37 are not in a Work's); a check-in, and a renewal at the desk, name the Item and not the patron, so before the migration they are only in the Item's history; a barcode or login is resolved as it is at migration time, so a barcode later given to another Item, or a deleted Item, links the past command to the current holder or to nothing. A patron's anonymization keeps the patron's id and empties the personal fields of the logged commands, so the commands stay in that patron's history without the personal data; a field the anonymization emptied links nothing. Measured on 1,000,000 logged commands (40% checkouts, 30% check-ins, 10% renewals, 10% patron views, 10% Work edits) against 20,000 Items: 3.1 s in a release build, 1,300,000 links.
8. **A number is never given again.** The link is by number, so an entity with a number that was another's would open with the other's past: the hold of one patron with what was done to the hold of another. The number of a new row is above every one its table has and every one the log names for its kind (`crates/elzevir-store/src/next_id.rs`). Works, Instances, Items and Hubs also count those in the bin ([record-bin](record-bin.md), item 9), and a table that numbers its rows with `AUTOINCREMENT` never gives one twice. A test reads the sources, so that a new insert cannot leave the number to the database. What earlier versions already gave twice stays as it is in the log.

Tests: `crates/elzevir-app/src/audit_entities/tests.rs` (declarations, numbers, desk cases) and `crates/elzevir-store/tests/audit_entities.rs` (in a desk script, every command after the codes is in at least one history, and none holds anything else; migration 216 links from the log a subset of what the store links live, running it again adds nothing; a new hold and a new vendor start an empty History), and the unit tests of `next_id.rs` (every kind of item 8).

## 5. The History of a patron (evolution wave 1, `W1-15`)

The History frame of section 1 reaches the entities of section 4, starting with the patron. The Item, the placed hold and the account line follow in the next slice; the other entities after them.

1. **Where.** The patron's record has a **History** button beside its other tools, which opens `GET /equipe/leitores/{id}/historico`. The page needs the circulation permission, as the record does; without it the answer is the refusal page that names the permission. The page has a way back to the record.
2. **What each line says.** When (UTC, shown in the viewer's time by the script), who (the staff login, or "no staff account" for the OPAC, the API and automatic runs) and what, in the words of the screen: one sentence per command kind, naming the Item by barcode where the command does (lent, returned, renewed, hold placed), and saying on or off for a choice (reading history, automatic renewal). A command kind with no sentence in this build shows "Other change", and a command whose JSON this build cannot read keeps its kind's sentence; neither is an error.
3. **From what to what.** A change of the record lists each part that changed with what it was and what it became, by comparing it with the whole record of the previous enrolment or change in the History (on the page or before it). The ID number is named without its values, as the record masks it; the branch and the category are named without values, because the log holds their ids and not the names they had; each additional field that changed is named, without its values ([patron attributes](../circulation/patron-attributes.md), item 11b); the reading history is named without values too, and its own command says kept or not kept. A change with no earlier record in the History (the enrolment came before migration 216) says only that the record changed.
4. **Reading it is an opening.** Before the page leaves the server it is logged as an opening of the record (`patrons.view`), the same as opening the record itself, so it shows in the History it reads ([LGPD](../circulation/lgpd.md), item 20).
5. **Never for an anonymized patron.** An anonymized or unknown patron's History is not shown: the page answers 404 with a refusal that states the fact, the patron number, the reason (an anonymized patron's History would be a reading history kept without consent) and the next step (search for the patron again). Nothing is logged, because nothing was opened.
6. **What the patron read.** The lines of a loan or a hold that has ended leave this History when the patron keeps no reading history, from the next day's first run on, and at once when the patron forgets their history ([LGPD](../circulation/lgpd.md), items 35 to 39). The total counts the lines that are left.
7. **The list.** 50 lines a page, newest first, with the total, the page and the number of pages above the list, and links to the previous and next pages; no line is cut silently.
8. **Where.** After who, a line names the branch the operation was made at, on every page of this document that has such lines (the patron, the Item, the placed hold, the account line). It comes from the command as the log keeps it, which holds the desk of a checkout, a check-in, a renewal at a staff desk, a transfer (where the Item left from), a payment or a write-off, a void, and an Item set aside for a hold; a SIP2 terminal sends its own desk. A line whose command holds no desk has no branch: a change of the record, a hold placed, an action on the holds waiting, a renewal on the OPAC, by SIP2 or in the API, a periodic run, and a renewal logged before the log held it. The page never fills it in from the patron's branch or the Item's, which would say something the log does not. A line that lost its patron keeps its branch, on the Item's History ([LGPD](../circulation/lgpd.md), item 36). A branch that is gone is named by its number.

Tests: `crates/elzevir-app/src/trail/tests.rs` (sentences, parts from what to what, unreadable commands), `crates/elzevir-store/tests/audit_entities.rs` (pages and the earlier record), and `crates/elzevir/tests/patron_history/mod.rs` (through the server: every command of the patron is a line and the reading adds one; paging and "Other change"; refused without the permission and for an anonymized or unknown patron).

## 6. The History of an Item (evolution wave 1, `W1-15`)

1. **Where.** The Item's page at the desk (`/equipe/circulacao/exemplar?codigo=…`) has a **History** link under the title, which opens `GET /equipe/circulacao/exemplar/{id}/historico`. The page opens for staff who may lend or catalogue (the circulation or the cataloguing permission); any other account gets the refusal page naming both. It has a way back to the Item's page.
2. **What it holds.** Every command linked to the Item: added, changed in the Items grid (each saved row) or by a list of barcodes (each Item that changed), moved to another record, received from an order, lent, renewed, returned, sent to another branch, set aside for a hold, a hold placed on it, and each status change from what to what, with the library's names of the status numbers. A batch change of a selection (`catalog.change_items`) names only how many Items changed, so it stays in the Instance's History and not the Item's. Lines, paging and "Other change" are those of section 5.
3. **A patron, named only where the screen may.** A line about a loan or a hold names the patron only for staff who may see patrons (circulation or patrons permission) and only when the patron keeps a reading history. Otherwise, and for an anonymized patron, it says "a patron". The Item's History would otherwise tell what a patron read who did not consent to it being kept ([LGPD](../circulation/lgpd.md), item 20). Once the log has lost the patron ([LGPD](../circulation/lgpd.md), item 36), the line keeps the barcode and the desk exception and says "a patron" to everyone. Nothing is logged as an opening of a patron's record: the page shows no record.
4. **A deleted Item keeps its History.** The page reads the History of an Item that no longer exists, named by its number.

Tests: `crates/elzevir-app/src/audit_entities/tests.rs` (each saved row is in its Item's History) and `crates/elzevir/tests/item_history/mod.rs` (through the server: the lines of a loan, return and status change; the patron unnamed without consent, named with it, never for the cataloguer; refused to a patrons-only account; a deleted Item's History and "Other change").

## 7. The History of a placed hold and of an account line (evolution wave 1, `W1-15`)

1. **Where.** Each placed hold on the patron's record has a **History** link (`GET /equipe/leitores/{patron}/reservas/{hold}/historico`), and so has each line of the patron's account (`GET /equipe/leitores/{patron}/conta/{line}/historico`). Both need the circulation permission, as the record does, and lead back to it.
2. **They are the patron's data.** Reading either is logged as an opening of the patron's record (`patrons.view`) before the page leaves the server, and an anonymized or unknown patron's are refused as in section 5, item 5.
3. **Only under their patron.** A hold or line whose History shares no command with the patron's answers 404 under that patron's address, so no address shows one patron's hold under another's name and logs the wrong opening. A hold or line with no recorded command shows an empty History.
4. **What they hold.** A hold: placed (with the barcode), suspended or resumed, set aside, cancelled. An ended hold becomes a new row in Koha's way, so its History ends with its ending (section 4, item 3). An account line: each payment, write-off, replacement or compensation that took from it, with the amount; each discount, refund, manual charge and manual credit, and a charge for a request to another library, with the amount and the reason typed; and each credit voided, with how much it was of and the reason when one was given. The patron's own History (section 5) says the same. A charge a periodic run made (overdue fines, lost Items) has no line of its own here, because the run does not record each line (section 4, item 5); the page says so.

Tests: `crates/elzevir/tests/part_history/mod.rs` (through the server: the links on the record; a hold placed and a line paid; each reading an opening; another patron's address answers 404; the cataloguing account is refused).

## 8. The History of an authority and of a vendor (evolution wave 1, `W1-15`)

The entities without a patron's data share one History page, which differs only in what it reads, who may open it and where it leads back. Section 9 adds the acquisitions and serials entities.

1. **Where.** A name authority's and a subject authority's block in the catalog has a **History** link (`GET /equipe/acervo/autoridade/{id}/historico` and `GET /equipe/acervo/assunto/{id}/historico`), for staff with the cataloguing permission, which the block needs too. A vendor's page has a **History** link (`GET /equipe/aquisicao/fornecedores/{id}/historico`) for staff who keep vendors. Any other account gets the refusal page that names the permission. The way back is the vendor's page; for an authority it is the catalog, because the authority's block has no address of its own.
2. **What each holds.** An authority: each change of its heading, from the one an earlier change in the History left to the one it got ("Heading set to" when the History holds no earlier change: the heading an import gave is not in the log), unlinking, merging, marking as not a duplicate, deleting and linking to authority records. A vendor: added, changed, deleted, a contract added, and the baskets, basket groups, invoices and claims opened against it.
3. **From what to what.** A vendor's change compares the whole vendor with the one the previous addition or change in the History holds: name, active (yes or no) and notes with their values; contacts and the address, ordering and invoicing details named without values, because each is a list or a group of values and not one. A change with no earlier record in the History says only that the vendor changed.
4. **No patron.** These Histories name no patron: a claim or a basket line names none, and the page does not look one up.
5. **A deleted entity keeps its History.** A deleted or merged authority, or a deleted vendor, is named by its number, and the way back is the catalog or the list of vendors. Lines, paging and "Other change" are those of section 5.

Tests: `crates/elzevir-app/src/trail/tests.rs` (what a vendor's change and an authority's heading change say) and `crates/elzevir/tests/entity_history/mod.rs` (through the server: a vendor's changes, the link on its page, the refusal to a cataloguer and the History after deletion; an authority's headings over two pages, the link in its block and the refusal to a circulation account).

## 9. The History of the acquisitions and serials entities (evolution wave 1, `W1-15`)

The page of section 8 also serves a subscription, a basket, an order line, an invoice, a fund and a budget.

1. **Where.** Each entity's page has a link to its History, open to the staff who may open that page; any other account gets the refusal page of section 8.
   - A subscription: `GET /equipe/periodicos/assinaturas/{id}/alteracoes`, linked as **History of changes**, for staff with any serials permission. Its `/historico` address is already the form for the subscription's history of issues (the serial holdings statement), so the History of what staff did to it takes another word.
   - A basket: `GET /equipe/aquisicao/cestas/{id}/historico`, an order line: `GET /equipe/aquisicao/linhas/{id}/historico`, for staff who keep baskets.
   - An invoice: `GET /equipe/aquisicao/notas-fiscais/{id}/historico`, for staff who keep invoices.
   - A budget: `GET /equipe/aquisicao/orcamentos/{id}/historico`, linked under the budget's heading, and a fund: `GET /equipe/aquisicao/fundos/{id}/historico`, linked from the fund's row on its budget's page, for staff with the budgets or a funds permission. A fund has no page of its own, so its way back is the list of budgets.
2. **What each holds.** Every command that declares the entity as touched (section 4, `crates/elzevir-app/src/audit_entities/`), for example a subscription's creation, changes, renewal, closing and its issues and routing list; a basket's changes, closing and e-mailed order; an order line's changes, cancellation, transfer and receipt; an invoice's changes, adjustments and closing; a budget's changes, copy and the funds added to it; a fund's changes and deletion.
3. **One sentence per change.** These pages say what was done and by whom, without the values before and after: no change to these entities compares records yet. A later slice may add the comparison where it helps, as section 8 does for a vendor.
   A cash register and each use of it have theirs in [cash register](../circulation/cash-register.md), item 42: `GET /equipe/circulacao/caixa/{register}/historico` and `GET /equipe/circulacao/caixa/sessoes/{session}/historico`.
4. **No patron.** A routing list and a hold placed for it are named without their patrons, and an order line's hold is not looked up: these pages name no patron.
5. **A deleted entity keeps its History**, named by its number, with the way back to the list (subscriptions, baskets, invoices or budgets).

Tests: `crates/elzevir/tests/entity_history/mod.rs` (a budget and its fund through the server: the lines, the links on the budget's page and the refusal to a cataloguer) and `crates/elzevir/tests/subscription_delete.rs` (the subscription's link, its History after deletion and the refusal to a circulation account).

## 10. The History of staff accounts, staff profiles, branches and circulation policies (evolution wave 1, `W1-15`)

The page of section 8 also serves the entities of Administration that people and rows of the registries are.

1. **Where.**
   - A staff account: `GET /equipe/admin/perfis/contas/{id}/historico`, and a staff profile: `GET /equipe/admin/perfis/{id}/historico`, linked from the account's row and the profile's box on the staff profiles page, for staff who manage staff accounts. Both lead back to that page.
   - A branch: `GET /equipe/admin/cadastros/bibliotecas/{id}/historico`, and a circulation policy: `GET /equipe/admin/cadastros/politicas/{id}/historico`, linked from their rows on the branches and policies page, for staff who catalogue, as that page asks. Both lead back to it.
   - Any other account gets the refusal page of section 8.
2. **What each holds.** A staff account: its creation, the profile given to it, a password a manager set, being disabled or enabled ("Account deactivated", "Account reactivated"), refused sign-ins, a saved report, a report that ran, with the personal fields it showed when it had patrons, and the branches whose loan reports it sees. A staff profile: its creation (the store now returns the new profile's number, so the save that created it is in its History), each save and each account given it. A branch: its creation, renaming, deletion, contact details and barcode prefix, its calendar, the circulation rules and overdue notice rules set for it, and the accounts given its loan reports. A circulation policy: its creation, renaming, deletion, transfer limits and the circulation rules set for it.
3. **The registries.** A change of the branches and policies page used to be declared as having no History. It now touches the branch or policy it changes; a shelving place or a collection still has no History. Changes logged before this version were not linked, so those changes are missing from a branch's or policy's History. A branch added by its own command (not through this page) was already linked; branches and policies brought by the switch from Koha are a bulk step with its own report.
4. **Lines.** One sentence per change, with the name a row got when it was added or renamed ("Renamed to …"), and for the loan reports the account and the branch by name ("cir now sees the loan reports of …"; a deleted branch is named by its number). No values before and after, as in section 9, except for a staff profile: its first save in the History says every permission it gives, and each one after it says the name, each permission given or taken away and the second factor, from what to what, so that who reads it knows when a permission came in.
5. **No patron.** These Histories name no patron.

Tests: `crates/elzevir-app/src/audit_entities/tests.rs` (a registry change touches its branch or policy, a shelving place nothing) and `crates/elzevir/tests/entity_history/staff.rs` (an account, a profile, a branch and a policy through the server: their lines, the links on their pages and the refusals).

## 11. The History of patron categories, the circulation rules and the settings (evolution wave 1, `W1-15`)

The page of section 8 also serves the last entities of section 4: a patron category, the institution's circulation rules and its two rows of settings.

1. **Where.**
   - A patron category: `GET /equipe/leitores/categorias/{id}/historico`, linked from its row on the categories page, for staff who keep patrons. It leads back to that page.
   - The circulation rules: `GET /equipe/admin/regras/historico`, the catalog settings: `GET /equipe/admin/catalogo/historico`, and the portal's appearance: `GET /equipe/admin/aparencia/historico`. Each is linked under its page's heading, for the staff who may open that page (administration), and leads back to it.
   - Any other account gets the refusal page of section 8.
2. **One of each.** The rules and each row of settings are one entity with a fixed number (section 4), so their addresses take no number. Their heading names the page, and they are never "deleted": with no change yet, the History says so with no entries.
3. **What each holds.** A patron category: its creation and each save with the name it got, deletion, its guarantor rules, the circulation rules, overdue notice rules and due date notices set for it. The circulation rules: every change of a rule at any scope, whose own branch, category or policy History shows it too. The catalog settings: saves and call number profiles. The appearance: saves, logo and carousel.
4. **Lines.** One sentence per change, without the values before and after, as in section 9. The rules page itself shows the values in force.
5. **No patron.** These Histories name no patron; a category's History does not list its patrons.

Tests: `crates/elzevir/tests/entity_history/settings.rs` (a category and the rules through the server, the settings' empty Histories, the links on each page and the refusals).

## 12. The History of a report (`RS6-01`)

The page of section 8 also serves the reports of the Studio, at `GET /equipe/relatorios/estudio/{id}/alteracoes`, linked from a report's revision history and from the page of a report of the institution. A personal report's History is its owner's. That of a report of the institution, or of a deleted one, is for every account with the Studio permission, and a report written in SQL asks the SQL permission as well while it exists. It holds each save, being given to the institution, being put in a group, and being deleted, with the title at that time, and never the text of the report. Each run stays in the History of the account that ran it (section 10). See [Reports of the institution](../operations/reports.md).

## 13. The History of a register (`T-CONF-01`)

Some of what the staff keep is a list of small rows: the notes of the board, the currencies, the reasons, the texts of the notices, the sheets and designs of labels. A row there is too small for a History of its own, so the whole register has one.

1. **Which.** The registers are declared in one table of the application, `trail::registers::REGISTERS`, each with its name in the address and the kinds of its commands: the noticeboard, contents, library lists, branches and places, stocktaking, currencies, purchase fields, invoice adjustments and their reasons, order cancellation reasons, vendor payment methods, order sheet models, basket groups, vendor contracts, purchase suggestions and their reasons, hold cancellation reasons, payment methods, restriction types, status names, notice texts, print settings, label batches, card batches, missed searches, page problems, patron fields, guarantor relationships, serial frequencies and patterns, cancelled imports, batches of patrons, classes of discharges, the discovery of servers, and deposits. A command that also touches an entity (a new basket group touches its vendor) stays in that entity's History too.
2. **Read by kind.** The History reads `audit_log` by the kind of command, through its index, and not through `audit_entities`. So it needs no migration, and it shows what was done before this version too.
3. **Where.** `GET /equipe/historico/{register}`, linked at the end of every screen that changes the register ("History of changes: …"), by the server, in one place. The register's own screen gives the name and says who may open it; any other account gets the refusal page of section 8. The History leads back to that screen, or to the list above it when its address asks a number. A register of a module that is off answers 404, as its screens do.
4. **Lines.** When, who, and what was done (added, changed, removed, moved in the list, cancelled), with the name of the row where the log has it. A command that names its row only by number says what was done alone. Rows are not compared.
5. **What is left out.** The text of a note of the board: it may be for some people alone, and who keeps notes is not always one of them. Each code read at the shelf: it is a line of the count's own page. What a person keeps for themselves (saved searches, lists and templates).
6. **No patron.** The lines name no patron: a suggestion shows its title and not who asked.

Tests: `crates/elzevir-app/src/trail/registers.rs` (each command exists and is of one register; the act and the name of a line), `crates/elzevir-web/src/register_trail.rs` (each register has a screen and a way back), `crates/elzevir/tests/entity_history/settings.rs` (a register through the server), and `e2e/screen-conformance.mjs`, which saves on each screen and looks for the change in the History the screen leads to.
