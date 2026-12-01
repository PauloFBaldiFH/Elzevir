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
