# Focused block history (v0)

> Status: v0, task 2.14. Basis: [editing](editing.md), item 18 (`audit_log` records who edited), and the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md). Task criterion: **every edit to a Work, Instance, or item shows the author and time, visible only to catalogers**.

## 1. Behavior

### Record

1. Every command recorded in `audit_log` includes its application time in UTC (`YYYY-MM-DDTHH:MM:SSZ`), supplied by the database in the same transaction, alongside the author (`actor`) already stored.
2. Each catalog command identifies the Works and Instances it touched in a dedicated table (`audit_entities`) written in the same transaction. A pure app-layer function (`history::touched`) supplies the association from the command and its result:
   - family created in the interface or imported: Work and Instance;
   - new Instance of a Work: Work and Instance;
   - imported record or description replaced by import: Instance;
   - edit to Work: Work. Edit to Instance: Instance;
   - item grid saved or item added: Instance (the item appears in Instance history);
   - statements for an entity: that entity.
3. Migration 37 creates the time column and table and derives touched entities from existing edits to Works, Instances, and items. Their times were not stored and appear as "before history." Imports and creations from before the migration do not appear in history.

### Screen

4. The focused Work or Instance block form, visible only to catalogers ([editing](editing.md), item 25), ends with a **History** button that shows and hides the list. On first use the screen reads `GET /equipe/acervo/obra/{id}/historico` or `.../instancia/{id}/historico` (no session: 401. No `cataloguing` permission: 403) and shows up to 100 rows newest first.
5. Each row reports when (UTC from the server, displayed by the script in the viewer's time zone and format), who (account login, or "import or command line" without an account), and what: "Created", "Imported from file", "Changed:" with form labels for the edited parts in edit order (BIBFRAME properties by ontology label), "Description replaced", or the number of saved items.
6. The changes for each command come from that command's JSON in `audit_log`. Commands this version cannot describe show "Other change" without error.

## 2. Source in Koha

- `C4::Log::logaction` writes to `action_logs` (module `CATALOGUING`, actions `ADD`, `MODIFY`, `DELETE`) when the `CataloguingLog` preference is enabled. The screen is `tools/viewlog.pl`, with a record filter.
- Here recording is independent of preferences. The `audit_log` is already the source of truth for writes (doc 05, §1) and history only reads it.

## 3. Parity

`livre`: interface. History shows which parts changed. Previous values are available in the command JSON.

Tests: `crates/elzevir-app/src/history.rs` (parts and entities for each command), `crates/elzevir-store/tests/editing.rs` (Work and Instance history after import and edit), and `crates/elzevir-web/tests/staff_catalog.rs` (route, permissions, and form).

## 4. Every entity (evolution wave 1, `W1-15`)

The audit log is written for every command and, until this card, read only for Works and Instances. This section extends the link to every entity whose history a later slice shows.

1. **One declaration per command kind.** A pure function of the application, `audit_entities::touched`, says for each command and its result either the entities it touched or why it touches none. It is one `match` per command family with no catch-all arm (`clippy::wildcard_enum_match_arm` is denied in that module, and a test reads the module for `_ =>`), so a new command kind that does not declare does not compile.
2. **Entities.** Hub, Work, Instance and Item keep the numbers of migration 37 (1 to 4). Then: patron (5), placed hold (6), account line (7), agent authority (8), subject authority (9), subscription with its issues and routing list (10), vendor (11), basket (12), order line (13), invoice (14), fund (15), budget (16), staff account (17), staff profile (18), branch (19), patron category (20), circulation policy (21), the institution's circulation rules as one entity (22, id 1), and a row of institution settings (23: catalog settings id 1, appearance id 2). The numbers never change once released.
3. **A loan is not an entity of its own.** An active loan and a returned loan are different rows with different ids, and retention anonymizes returned loans, so a loan id does not last. Checkout, renewal and check-in go into the history of the Item and of the patron; the loan's history is the Item's history over the loan's dates. A hold is an entity while placed, for the same reason: an ended hold becomes a new row.
4. **Names that are not ids.** Circulation commands name the Item by barcode and a few staff commands name the account by login. The store turns them into ids in the command's own transaction. A name that no longer resolves links nothing, and the command's entry keeps what it named.
5. **Declared as touching nothing**, with the reason: periodic runs and batches that do not list what they changed (overdue charges, long overdue, hold expiry, notices, automatic renewal, retention, inventory, cover lookups); bulk imports and the steps of the switch from Koha, which keep their own report; records with no history reader in this version (noticeboard, content, print settings, label and card batches, library lists, saved searches and lists, codes, currencies, purchase suggestions, serial frequencies and patterns, notice texts, reasons and status names, contracts, adjustments and payment methods); the assistant's and repository's internal settings; and a patron's own lists, because what a patron keeps there is reading interest and staff histories do not show it ([LGPD](../circulation/lgpd.md)).
6. **Where it is written.** The store links every command after applying it, at the one point where commands are applied, in the same transaction, so a refused command links nothing.
7. **The past, from the log (migration 216).** Migration 216 links the commands already in `audit_log` from what each command's JSON names, by the same rules as item 1, in the migration's transaction. It is idempotent: a link that exists stays and is not doubled. Its limits, each because the log does not hold the fact: a creation names its entity only in its result, which is not logged, so the creation of a patron, hold, account line, basket or other record before the migration is not in that record's history (as creations before migration 37 are not in a Work's); a check-in, and a renewal at the desk, name the Item and not the patron, so before the migration they are only in the Item's history; a barcode or login is resolved as it is at migration time, so a barcode later given to another Item, or a deleted Item, links the past command to the current holder or to nothing. A patron's anonymization keeps the patron's id and empties the personal fields of the logged commands, so the commands stay in that patron's history without the personal data; a field the anonymization emptied links nothing. Measured on 1,000,000 logged commands (40% checkouts, 30% check-ins, 10% renewals, 10% patron views, 10% Work edits) against 20,000 Items: 3.1 s in a release build, 1,300,000 links.

Tests: `crates/elzevir-app/src/audit_entities/tests.rs` (declarations, numbers, desk cases) and `crates/elzevir-store/tests/audit_entities.rs` (in a desk script, every command after the codes is in at least one history, and none holds anything else; migration 216 links from the log a subset of what the store links live, and running it again adds nothing).
