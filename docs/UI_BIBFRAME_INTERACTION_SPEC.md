# BIBFRAME interface: listing, cataloging, and items (conceptual specification)

> **Notice (2026-11-14):** the complete BIBFRAME directive ([ADR 0003](adr/0003-complete-bibframe.md), [spec](specs/catalog/complete-bibframe.md)) supersedes 80/20 focus inside the editing block (§3), category profiles (§4.2), and "All fields" (§20 item 10). The form shows every official property without an expand action, and material type comes from LC lists. [ADR 0050](adr/0050-record-templates.md) (2026-12-31) lets a library choose what its form shows, in [record templates](specs/catalog/record-templates.md) of its own, with "Show all fields" always on the screen.
>
> Status: v1. v0 (2026-11-13) started from the interactive sketch `bibframe-E.html` ("Theoretical Sketch v4"). v1 incorporates `elzevir-esboco-v9.html` (Authorities column, in-block capture stations, Catalog ↔ Patrons boundary, `Esc` directly to overview), with adjustments approved by Paulo on 2026-11-13 (§16 through §19). **This document contains no production code.** It is the interaction contract for frontend Waves 1 and 2 ([architecture vision](ARCHITECTURE_VISION.md), A.3 and B.6) and for the routes and commands that serve them.
>
> Implementation prerequisite (vision, A.4 item 4): the BIBFRAME core and MARC21 round-trip tests are green (tasks 1.5 and 1.6).

## Contents

1. [Principles](#1-principles)
2. [Anatomy of the family row](#2-anatomy-of-the-family-row)
3. [States, 80/20 focus, and trail](#3-states-8020-focus-and-trail)
4. [In-place editing and category profiles](#4-in-place-editing-and-category-profiles)
5. [Item grid](#5-item-grid)
6. [Quick creation and copy cataloging](#6-quick-creation-and-copy-cataloging)
7. [Merging and orphans](#7-merging-and-orphans)
8. [Search and listing share one screen](#8-search-and-listing-share-one-screen)
9. [Screen action → command → tables → MARC](#9-screen-action--command--tables--marc)
10. [Model gaps](#10-model-gaps)
11. [Rendering and performance](#11-rendering-and-performance)
12. [Accessibility, language, and privacy](#12-accessibility-language-and-privacy)
13. [Keyboard shortcuts](#13-keyboard-shortcuts)
14. [Waves and acceptance criteria](#14-waves-and-acceptance-criteria)
15. [Changes from the sketch](#15-changes-from-the-sketch)
16. [Authorities column and linking by role](#16-authorities-column-and-linking-by-role)
17. [In-block capture stations: Z39.50/SRU and AI](#17-in-block-capture-stations-z3950sru-and-ai)
18. [Catalog ↔ Patrons boundary and checkout](#18-catalog--patrons-boundary-and-checkout)
19. [Decisions from sketch v9](#19-decisions-from-sketch-v9)
20. [Interactions from the cataloger's perspective](#20-interactions-from-the-catalogers-perspective)
21. [Universal import in the staff interface](#21-universal-import-in-the-staff-interface)
22. [Staff header and theme](#22-staff-header-and-theme)
23. [OPAC home page](#23-opac-home-page)
24. [Zoom: compact and full modes](#24-zoom-compact-and-full-modes)

## 1. Principles

1. **One screen** for catalog, search results, cataloging, and items. Separate "search," "record," and "items" screens give way to changing **focus** in the same list.
2. **The graph is the record.** Users view and edit BIBFRAME entities (Agent, Hub, Work, Instance, Item) joined by connecting lines. MARC tags appear only in a read-only inspection tab and on export.
3. **Focus preserves context** (80/20): enlarging a block never hides where it comes from.
4. **Keyboard first, mouse welcome.** Every mouse action has a shortcut. Every drag action has a keyboard alternative (§12).
5. **Destructive actions require confirmation and are reversible.** Merging and deletion require an explicit decision. Quarantine is the default in place of deletion (§7).
6. **The server renders and the browser animates.** HTML comes from Axum (Askama + HTMX). JavaScript handles only connecting lines, focus, the grid, and shortcuts (§11).
7. **One rule, one place** (`CLAUDE.md`): the interface makes no business decisions. Barcode, merge, and profile validation live in writer commands. The screen only displays refusals.

## 2. Anatomy of the family row

Each listing row is a **family**, the smallest connected set that makes sense to show together.

- **Family unit**: use the Hub if the Work belongs to one, otherwise the Work. A family with a Hub shows all works in the Hub (translations side by side, such as "Work • Portuguese" and "Work • English" in the sketch).
- **Columns**, left to right, in a CSS grid with 5 tracks:

| Column | Contents in overview mode | Database source |
|---|---|---|
| Authorities | Agents (authorized name, dates, role) and subjects linked to the family, plus "+ Authority" with search (§16) | `agents` via `contributions` (Work) and Instance contributions (§10), and `subjects` via `work_subjects` |
| Hub | Uniform title and creator | `hubs` |
| Work | Title, agents, CDD, tags, up to 3 subjects, and "+N" | `works`, `work_languages`, `work_subjects` |
| Instance | Cover (§6.4), title, imprint, ISBN, edition, category icon | `instances`, `instance_identifiers` |
| Items | Up to 4 pills per Instance and "+N items" | `items` |

- **No Hub**: the Hub track has width `0` and the lines connect Entities directly to the Work, with no empty space.
- **Item pill**: `unidade | localização | nº de chamada | tombo`, with the **desk status indicator**:

| Color | Status | Rule (always in the domain) |
|---|---|---|
| Green | Available | no open loan and all statuses = 0 |
| Yellow | On loan | open loan (Phase 3, hidden until then) |
| Blue | In transit or held on the shelf | Phase 3 |
| Red | Out of circulation | `withdrawn`, `lost` or `damaged` ≠ 0 |
| Gray | Not for loan | `not_for_loan` ≠ 0 |

  Color is never the sole cue. Each state has an icon and screen-reader text (§12). Blue and gray are additions to the sketch.
- **Pill order**: available items first, then by inventory number. "+N" opens the grid (§5).
- **Connecting lines**: a Bézier curve per connection, with a short relationship label ("written by," "translation of," "edition," "items") from Fluent. The drawing has a text form: the [list of cords](specs/catalog/cord-list.md) ("Relationships") of each block, opened with `C` or from the block's link, with a line per relation, its role, and the way to the block at the other end, on the page or not. A contributor's cord says its role, a missing role is shown as missing, and the list gives or changes it.

## 3. States, 80/20 focus, and trail

The screen is a small state machine stored in the URL (for going back, reloading, and sharing a link with a colleague):

| State | URL | Widths of the 5 tracks | Enter | Exit |
|---|---|---|---|---|
| Overview | `/equipe/acervo?q=…` | ~16/16/22/23/23 % (Hub 0 if absent) | — | — |
| Hub focus | `…#hub-12` | 10/74/16/0/0 | click or press `Enter` on the Hub | `Esc` |
| Work focus | `…#work-40` | 0/11/75/14/0 | click or press `Enter` on the Work | `Esc` |
| Instance focus | `…#instance-77` | 0/0/11/76/13 | click or press `Enter` on the Instance | `Esc` |
| Item grid | `…#items-77/3` | 0/0/0/21/79 | click a pill (row 3) or "+N" | `Esc` |
| Merge decision | (URL stays the same) | unchanged | drop a connecting line (§7) | choose or press `Esc` |

- The percentages come from the sketch and are **adjustable by theme**. The contract is ~80 % focus / ~20 % context, with immediate neighbors visible and connected.
- **Only one family is in focus at a time.** The other rows stay in the list at a reduced opacity and do not respond to editing keys.
- **Selective dimming**: in Instance focus and the grid, sibling Instances and their items have opacity 0.35 and are `inert`, so nobody assigns an inventory number to the wrong item.
- **Vertical expansion**: the focused block grows downward into a form (§4). The family row grows with it and lower rows move down without overlap.
- **Top trail**: `Autoridades › Matriz › Obra › Instância › Exemplares`, with the current level highlighted and absent levels (no Hub) omitted. Each item links to its corresponding state. The trail handles intermediate jumps.
- **Layered `Esc`** (v1, sketch v9): `Esc` closes transient elements first, in this order: the grid cell being edited, the small checkout form (§18), the capture station (§17), and the merge dialog. With none open, `Esc` returns **straight to the overview**, without stepping up level by level. On the patron side (§18), `Esc` crosses the boundary back to the catalog. "Done" and clicking the row background have the same effect as that final `Esc`.
- **Pending edits**: leaving a block with unsaved changes (via `Esc`, "Done," or by clicking the background or trail) saves automatically if the form is valid. Otherwise, exit is blocked and the invalid field highlighted, without a browser dialog. Pending edits are never discarded silently.

## 4. In-place editing and category profiles

### 4.1 Mechanics

1. On focus, the block's values become editable fields **in place**, in the same order.
2. Below them, a collapsible "Fields not yet filled" section shows the rest of the **category profile** (`material_type`), in profile order.
3. Read mode shows only populated fields (vision, A.3 Wave 1 item 2).
4. **Done** (`Ctrl+Enter`) sends **one** command with all changes to the block and the `row_version` that was read. A refusal (validation or concurrent edit) appears by the field, and the form stays open.
5. Repeatable fields (agents, subjects, identifiers, languages, tags) are chip lists with keyboard reordering (`Alt+↑/↓`) and autocomplete from existing vocabularies (agents, subjects, `terms`).
6. Agents and subjects are **entities**. Typing a name suggests existing entities, selecting one links to it, and creating a new one is explicit ("Create agent 'Baldi, Paulo'"). This prevents duplicates at the source, before a merge is needed.

For an Instance [ISBN](specs/catalog/editing.md#isbn-review-ia8a) or
[ISSN](specs/catalog/editing.md#issn-review-ia8b), show a check digit
discrepancy in the row alert. Keep the operator's value editable. Discard the
alert and any pending answer for that row when its value or kind changes.

### 4.2 Profiles

Profiles are **typed data**, one file per category, loaded on startup and checked against the model in tests. Each profile field points exclusively to a model property. The "MARC" column below is only for catalogers who think in MARC and for contextual help.

**Common to all categories** (Work): title, uniform title/Hub, agents with roles, languages, classification (CDD), subjects, summary, audience, and tags.

**Book** (`book`), 18 fields:

| Block | Field | Model | MARC (reference) |
|---|---|---|---|
| Work | Work title | `works.title` | 240/245 |
| Work | Agents and roles | `contributions` | 100/700 |
| Work | Classification (CDD) | `works.classification` + `ddc` scheme | 082 |
| Work | Languages | `work_languages` | 041/008 |
| Work | Subjects | `work_subjects` | 6XX |
| Work | Summary | `works.summary` | 520 |
| Work | Audience | `works.extra.audience` (§10) | 521 |
| Work | Tags | §10 | — |
| Instance | Title on publication | `instances.title` | 245 |
| Instance | Edition contributors (illustrator, translator, preface author) | §10 | 700 with `$4` |
| Instance | Edition | `instances.edition` | 250 |
| Instance | Place, publisher, date | `instances.place/publisher/date` | 260/264 |
| Instance | Physical description | `instances.extent` | 300 |
| Instance | Series | `instances.series` | 490 |
| Instance | ISBN | `instance_identifiers` | 020 |
| Instance | Notes | `instances.extra.notes` (§10) | 500 |
| Instance | Category | `instances.material_type` | leader/007 |
| Instance | Cover | §6.4 | — |

**Serial** (`periodical`): replace ISBN with ISSN and add frequency (310), numbering (362), and "earlier/later title" (Work relationships `continuation_of`).
**Map** (`map`): scale (255), projection, and coordinates. Edition and series are optional.
**Score** (`score`): medium of performance (382), musical form, and ISMN.
**Sound recording** and **video**: duration (306), carrier format (338/007), and performers as edition contributors.
**Digital** (`digital`): URL and access conditions (856), file format, and DOI.
**Visual** and **mixed material**: title, agents, physical description, notes, and subjects. The rest is available on demand.

Each profile has 12 to 20 fields (vision, A.1). Fields the model still lacks are in §10 with the migration that creates them. **A field enters a profile only after it exists in the model and MARC mapping** (task 1.6), so the round trip stays intact.

## 5. Item grid

When focused, the items column becomes a spreadsheet grid anchored to its owning Instance (~20 % on the left, with the connecting line).

- **Columns**: status (status indicator), inventory number, barcode, call number, home branch, current branch, location, collection, item type, copy number, price, and notes. Visible columns and widths are saved per user.
- **Keyboard**: arrow keys move between cells, `Tab`/`Shift+Tab` move along the row, `Enter` confirms and moves down, `F2` or typing edits, `Esc` cancels the cell (a second `Esc` leaves the grid), `Ctrl+D` copies the cell above (sequential inventory entry), and `Ctrl+Enter` saves the batch.
- **Barcode scanner**: acts like a keyboard. In the "barcode" column, a rapid sequence ending in `Enter` fills the cell and moves down to the next row. At the last row, it creates a row inheriting branch, location, type, and call number from the previous one ("+ New item (scan)" in the sketch).
- **Batch inventory numbering**: "+N rows" with starting number and increment (`2026/0001…0020`). Barcodes come from scans or a sequence.
- **Values for the whole batch** ([items](specs/catalog/items.md), items 30 to 32): above the grid, home branch, current branch, location, collection, and circulation policy are chosen once, and every new row starts with them. A library with one branch and one policy is never asked.
- **Save**: altered rows go in a single atomic batch command (`catalog.save_items`). All rows are accepted or none are. Each refusal (duplicate barcode, unknown branch) comes back marked on the cell, and says why in text: "Row 3, Home branch: This column cannot be empty." in the message, and the refused cell's own line when it has the focus ([items](specs/catalog/items.md), items 33 and 34). Save at batch level to avoid a write per keystroke.
- **Filter and sort** in the grid (by status, branch, location) without leaving focus.
- **Quick circulation** (Phase 3): on the item row, desk actions (check out to…, check in, renew) and history **only for users with circulation permission**. The patron never appears in the grid by default (§12).

With [call number profiles](specs/catalog/call-number.md), the call number column offers Generate for the current row or empty cells. Preview and apply stay in the grid. Escape returns to the cell. Scanner rows inherit the branch and location but never a composed copy number.

### 5.1 Digital files card

An Instance's digital deposit is shown as a card in the Items column, under the item pills, joined to the Instance by a connecting line labelled "digital copy" (Paulo, 2026-12-06). An Instance without a deposit has no card, only a "+ Digital files" action in its block. BIBFRAME exports the deposit as an electronic `bf:Item`, so it sits beside the physical items and stays out of the Instance block's description. Focusing the card makes it grow like the grid and shows a PDF or an image inside it. `Esc` closes the viewer, and a second `Esc` leaves the focus. The card's contents, routes and permissions are in the [deposit specification](specs/repository/deposit.md), stage 5, item 16.

## 6. Quick creation and copy cataloging

### 6.1 "+ New" by column

| Where | Creates | Inherits | Link |
|---|---|---|---|
| Work column | New Work in the same Hub (e.g., another translation) | Hub, main agents, CDD, subjects | `hub_id` and, for a translation, `translation_of` with the source Work |
| Instance column | New Instance of the focused Work | title, category, language | `instances.work_id` |
| Grid | Item row | branch, location, type, call number | `items.instance_id` |
| No focus (`Ctrl+N`) | New empty family | — | — |

The new block opens in edit mode, with the cursor in the first empty profile field.

### 6.2 Continuous cataloging (repeated `Ctrl+N`)

After **Done**, `Ctrl+N` opens another new family with the session's fixed values (category, branch, location, item type), so a stack of books can be cataloged without leaving the keyboard.

The library may also keep **default values**, one set for each content type, saved from this same form ("Keep as default values"). They fill a new family, and in continuous cataloging what the previous record leaves empty. Each one is marked "default value" until confirmed or changed, as an inherited value is ([creating from the screen](specs/catalog/record-creation.md), items 37 to 46).

### 6.3 Copy cataloging (ISBN, Z39.50, SRU)

This is the "draft sources" extension point from doc 04. In v1, external search and AI happen **inside the focused block** as capture stations (§17). The steps below still apply to the first field of the new family.

1. In the new family, the first field accepts a **scanned ISBN** or text.
2. The server queries configured sources (the local database first to detect duplicates, then SRU/Z39.50 in Phase 4).
3. Results appear as dashed **draft blocks** alongside, with their source ("Biblioteca Nacional," "LC").
4. Selecting a draft fills the Work and Instance blocks by passing received MARC through `marc_to_bibframe` (the same path as import). The MARC becomes the Instance's source record.
5. **Duplicate**: if the ISBN already exists in the database, the first suggestion is "Add an item to the existing Instance," which opens its grid directly.

### 6.4 Cover

Optional by configuration. The **server** fetches by ISBN from a configurable source, caches locally per Instance, and serves it through Elzevir. The desk browser makes no calls to external services (privacy and offline operation).

## 7. Merging and orphans

### 7.1 Gesture

- Each block has a **handle** on its right edge. Dragging and dropping it onto a block **at the same level** opens the decision. An incompatible drop has no effect (the line animates back).
- **Keyboard alternative** (accessibility): `M` in the focused block does what dragging does. The arrow keys go through the blocks on screen that may receive it, in order; `Enter` or `M` opens the decision, and `Esc` leaves the mode with nothing changed. A line under the search says what each choice does, and says so when no block on screen can receive it. On an authority it chooses another of the same class to merge into. On a Hub, a Work or an Instance it chooses another of its level to merge into; on an Instance the Works come next, to move it; on an Item it chooses the Instance it moves to. With no other Hub, Work or Instance on screen, `M` opens the merge dialog, which looks for one ([record merge](specs/catalog/record-merge.md), items 33 and 34).
- **In this stage** the handle is the block's top bar, on Hubs, Works and Instances, and the whole pill of an Item. An authority is merged from its button or with `M`.

### 7.2 Decision (the screen's only dialog)

Shows source → destination, the two **side by side**, and **what will move** (counts: "3 Instances, 12 Items"). The person decides each value the two disagree on, and nothing is decided beforehand ([record merge](specs/catalog/record-merge.md), section 8). Then:

1. **Merge**: what the source has goes to the destination, and the source goes to the bin (§7.4), from where undoing the merge brings it back.
2. **Cancel** (`Esc`), where the focus starts.

This replaces the choice between deleting the source and keeping it in quarantine: with the bin, every merge can be undone ([ADR 0026](adr/0026-undoing-catalog-changes-and-merging-records.md)).

### 7.3 What moves, by level

| Source → destination | Children transferred | Also |
|---|---|---|
| Agent → Agent | contributions (Work and Instance) and agent subjects | source heading becomes a variant form of the destination (§10) |
| Hub → Hub | Works | — |
| Work → Work | Instances, Work relationships, contributions, languages, and subjects the destination lacks | relationships pointing to the source are redirected to the destination |
| Instance → Instance | items and identifiers the destination lacks | the destination keeps its source record. The original goes to the bin with the source |

### 7.4 Quarantine

- Quarantine is the **bin** of [ADR 0026](adr/0026-undoing-catalog-changes-and-merging-records.md) and of the [record bin](specs/catalog/record-bin.md). A block that is deleted, or absorbed by a merge, leaves the live tables. Its whole image goes to the deleted tables, so no listing, search, export or protocol can show it by mistake. It appears under "Deleted", in the Catalog hub.
- From the bin: **restore** (the same number, the same place in the family, with its Items and authorities; what no longer fits is listed), **delete permanently**, or **merge** again.
- The bin's period is a choice of the library. A block past it is listed for review. It is never purged by itself unless the library turns that on (Paulo, 2026-12-21).
- **Undo**: "Undo" is available in the notice bar until the next action, and afterward in the block's History, to whoever may do what is undone. It is a new command: the History shows the change and its undoing (roadmap items `W3-03`, [undo](specs/catalog/undo.md), and `W3-04`).

## 8. Search and listing share one screen

- The search box filters and reorders **families in the same list**. There is no separate results screen.
- **Inputs**: free text (Tantivy), CDD (`823`, `82*`), ISBN, **barcode scan** (goes straight to that item in the focused grid), click an agent, subject, or tag chip (becomes a filter), and inventory number.
- **Index response**: Tantivy returns scored Instance IDs. The server groups by family (Hub or Work), orders families by their best Instance, and renders rows. Within a family, the matched Instance appears first and highlighted, while the others collapse ("+2 editions").
- **Listing without a query**: configurable order (title, CDD/call number, most recent), paginated by cursor.
- **A useful first row for the desk** (vision, A.2): title, primary author, call number, category, location, and available/on-loan counts come from the index and one SQLite query per page. The entire family loads only when the row enters the viewport.

- Focus (§3), editing (§4), the grid (§5), and merging (§7) all behave the same in a filtered list.

## 9. Screen action → command → tables → MARC

Every write is a typed writer command (`WriteCommand::Catalog`) recorded in `audit_log`. Screens never write SQL. Edited MARC is never stored. Export generates it from the model and original record (`bibframe_to_marc`, task 1.6, spec `docs/specs/catalog/marc21-mapping.md` §1.5). `source_records` serves the role the vision called `raw_marc_extra` (B.2, approved).

| Action | Command | Tables | Effect on exported MARC |
|---|---|---|---|
| Edit a Work field | `catalog.update_work { id, row_version, mudanças }` | `works`, `work_languages`, `contributions`, `work_subjects`, `terms`, `agents`, `subjects` | only fields in that part (130/240, 082, 041, 1XX/7XX, 6XX, 520) in **all** Instances of the Work |
| Edit an Instance field | `catalog.update_instance { id, row_version, mudanças }` | `instances`, `instance_identifiers` | 245, 250, 26X, 300, 490, 020/022/024/035 of that Instance |
| New Work in a Hub | `catalog.add_record` with `hub` and `relations` | `works`, `work_relations` | new record, no source record. Hub and relationships do not enter MARC yet (mapping spec, §6) |
| New Instance of a Work | `catalog.add_instance { work, … }` (new) | `instances`, `instance_identifiers` | new record generated from scratch |
| Edit grid cells | `catalog.save_items { instance, linhas }` (new, batched) | `items` | `952` of that Instance: altered rows keep Koha subfields (`$9`, `$6`), and new rows become new `952` fields |
| Merge Works | `catalog.merge_works` ([record merge](specs/catalog/record-merge.md)); two Hubs, `catalog.merge_hubs` | `instances.work_id`, `work_relations`, `work_languages`, `work_subjects`; the source's image goes to `deleted_works` | moved Instances export Work fields from the destination |
| Merge Instances | `catalog.merge_instances` | `items.instance_id`, `instance_identifiers`. The source's `source_records` stay with its image | moved items' `952` appears in the destination record |
| Delete a block | `catalog.delete_block { block, read, with_items, emptied }`, after its preview; Items alone, `catalog.delete_items` | the image goes to `deleted_hubs`, `deleted_works`, `deleted_instances` or `deleted_items`, and the row goes out | out of export and of the index while in the bin |
| Change a property in many records | `catalog.open_batch` and `catalog.change_batch`, in slices, after the preview ([record batches](specs/catalog/record-batches.md)) | what the edit of that field writes, `record_batches`, `record_batch_rows` | that of the edit of the field, in each record |
| Undo a change of many records | `catalog.undo_batch`, in slices, by the number of the batch ([record batches](specs/catalog/record-batches.md#undoing-pr-3)) | what the edit of that field writes, `record_batches`, `record_batch_rows` | that of the change |
| Undo an import | `catalog.undo_import`, in slices, by the number of the import ([undoing an import](specs/catalog/undoing-an-import.md#undoing)) | the bin, and what the import wrote over; `import_batches`, `import_batch_rows` | that of each record deleted or changed |
| Keep a change of many records as a template | `catalog.change_template` ([record batches](specs/catalog/record-batches.md#templates-pr-4)) | `change_templates` | none |
| Restore from the bin | `catalog.restore { entity, items }` | the row is written back from its image, with everything linked to it | eligible for export again, as it was |

Integrity rules all run in the command:

- Refuse if `row_version` differs from the one read (`CatalogRefusal::Stale`), displayed as "changed by someone else, reload."
- Merging requires the same level and institution. A Work cannot merge with itself or with a Work that references it in `work_relations` without handling the cycle.
- Moved items retain their ID, barcode, and circulation history (circulation links only to the Item, vision A.2).
- Every write generates an `effect_outbox` event for the indexer (task 1.8) to reindex affected families.

## 10. Model gaps

The sketch shows things the current schema (migration 4) does not yet store. Each becomes a migration, command, and MARC mapping **before** it appears on the screen:

| Gap | Proposal | MARC |
|---|---|---|
| Edition contributors (illustrator, translator) | **done**; in MARC, the publisher, the printer and the distributor only ([authorities](specs/catalog/authorities.md), items 90 to 103): `instance_contributions` (like `contributions`, linked to the Instance) | 700/710 with `$4`, separated from Work contributions by role rule in 1.6 |
| Tags ("adult," "fiction") | `Tag` vocabulary in `terms` + `work_tags` | local 690 or Elzevir only (decide with Paulo) |
| Audience | **done** (task 2.1): `works.audience`, in the OPAC | 521 |
| Notes | **done** (task 2.1): `instance_notes` (general, contents, local), in the index and OPAC | 500, 505, 590 |
| Quarantine | **done** (`W3-02`): the image of the entity in the deleted tables ([record bin](specs/catalog/record-bin.md)), in place of a `quarantined_at` column | excluded from export |
| Agent variant forms (after merge) | `agent_variants (agent_id, heading)` | 400 in authority records (authorities phase) |
| Cover | cached file per Instance, outside SQLite | — |
| On loan (yellow) | `loans` (Phase 3) | 952 `$q` in Koha, calculated |
| Profile-specific fields (scale, ISMN, duration…) | columns or typed `extra`, one at a time, with round-trip testing | 255, 024, 306… |
| External authority identifier (VIAF, LCNAF, BN) | `agent_identifiers (agent_id, source, value)` and the equivalent for `subjects`, unique per source | `$0`/`$1` in 1XX/6XX/7XX, and 024 in authority records |
| Place of publication as authority | `instance_places` link (Place), keeping imprint text | 751 `$a` with `$0` and `$4 pup` (264 has no `$0`) |
| Origin of an approved draft | `source_records.origin` (`marc_file`, `z3950:<servidor>`, `sru:<servidor>`, `ai:<modelo>`), plus the per-field mark in `audit_log` for AI | — |
| Patron record | `patrons` (Phase 3), with CPF stored in full and shown masked. No "reading profile" field, and history only with consent | — |

## 11. Rendering and performance

Target: 60 FPS in transitions and perceptible response < 100 ms on a basic circulation desk computer, without an SPA framework.

**Server** (Axum + Askama + HTMX):

- Each family row is an HTML fragment keyed by `família:row_version` (fragment cache by version, doc 05 §3).
- Paginate the list by **cursor** (without `OFFSET`), 30 families per page. HTMX loads the next page when the last row appears (`hx-trigger="revealed"`), and pages far outside the viewport are unloaded.
- Focus and editing swap only the block fragment (`hx-swap` on the block).

**Browser** (modern CSS and small dependency-free JS modules):

- Rows use `content-visibility: auto`, `contain-intrinsic-size`, and `contain: layout paint`. The browser neither paints nor lays out offscreen rows.
- **80/20 focus**: the row uses `display: grid`, with `grid-template-columns` from a variable per state (`data-focus="work"`). Animate `grid-template-columns` (as in the sketch) **only on the focused row**. With `prefers-reduced-motion`, the change is immediate.
- **Focus changes between families** and entering the grid: use `document.startViewTransition` where supported, with `view-transition-name` only on the affected blocks. Without support, apply the same change without animation.
- **Connecting lines**: one `<svg>` per row in an absolute layer with `pointer-events: none` (except on handles). Recalculate paths from each block's `getBoundingClientRect`:
  - with a `ResizeObserver` on the row (covers vertical expansion, window changes, and font changes);
  - during the focus transition, at each `requestAnimationFrame` **only for the focused row**, for at most the transition duration (the sketch's `animateCords`);
  - read all positions before writing to the SVG to avoid repeated layout.
  - Curve: `M x1 y1 C x1+d y1, x2-d y2, x2 y2` with `d` proportional to horizontal distance.
- **Item grid**: a vanilla JS Web Component (`<elz-item-grid>`) with roving `tabindex`. Render visible rows and virtualize the rest above ~200 items.
- **Budget**: catalog screen JS < 30 KB compressed, with no dependencies beyond vendored HTMX. CSS < 25 KB. Measure in CI (like Askama rebuild time, doc 04).

**Data**: the overview row makes one SQLite query per page for availability. The rest of the family comes from the index and fragment cache. Focus loads the entire family in one read from the pool.

**Sketch v9** (approved decisions):

- The `grid-template-columns` animation runs only on the focused family. Other rows keep their layout.
- Authority autocomplete queries the index (prefix by class) and never loads a list in the browser.
- Connecting lines stay within the family. An authority linked to many records shows the count ("+2,998 works") in place of one line per record.
- Keep inline `onclick` and `<script>` out (CSP forbids them). Delegated listeners in a screen JS module provide behavior.

## 12. Accessibility, language, and privacy

- Listing as a `role="feed"` of `article`s. Each block is focusable with an accessible name ("Work: A Study in Scarlet, Doyle"). Connecting lines are decorative (`aria-hidden`), and the list of cords says each relation in text (§2; [cord-list.md](specs/catalog/cord-list.md)), so nothing the drawing shows is only in the drawing.
- Status indicator uses icons and text in addition to color. Both themes meet AA contrast.
- Every drag action has a keyboard alternative (§7.1). The item grid follows the WAI-ARIA grid pattern.
- All text comes from Fluent (English first, then pt-BR), including connecting line labels and profile field names.
- **LGPD** (vision, A.2): rows, pills, and connecting lines contain no patron data. It exists only on the other side of the boundary (§18). An item on loan in the grid only shows "on loan until 20/11." The borrower appears only with circulation permission and an explicit action. OPAC uses the same family anatomy **without** editing, a grid, quarantine, or circulation data beyond available/unavailable.

## 13. Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `/` | Go to search. In a record form, outside a text field, go to a field by its name; `Ctrl+/` does it from a text field ([editing](specs/catalog/editing.md), item 67) |
| `↑` / `↓` | On the family row, previous / next family. In a block, the block above / below in the same column (another authority, Instance or Item), stopping at the column's ends |
| `→` on the family row | Opens the family if it is closed and focuses its first block, so no `Tab` crosses the record toolbar |
| `←` / `→` | Block to the left / right in the family (Entities ↔ Hub ↔ Work ↔ Instance ↔ Items). The block linked to this one is chosen: a Work's first Instance, an Instance's first Item, an Item's Instance, a Work's authority or Hub |
| `Enter` | Focus the block (80/20) / open the grid from an item, on that item's row |
| `Esc` | Close a transient element (cell, small form, station, dialog). With none open, return to overview. On the patron side, return to catalog (§3) |
| `E` or `F2` | Edit the focused block. On an Item, open the grid on its row |
| `Ctrl+Enter` | Done (save) the block or grid batch |
| `Ctrl+N` | New block in the focused column. With no focus, new family (continuous cataloging) |
| `G` then `A`/`H`/`W`/`I`/`X` | Go to the family's Authorities / Hub / Work / Instance / Items (the Items of the Instance in focus first). From a closed family's row, it opens the family. With no such column (no Hub), the focus stays |
| `C` | On a block, Items included, open its relationships ([list of cords](specs/catalog/cord-list.md)): `↑`, `↓`, `Home` and `End` go through the lines, `Enter` goes to the block at the other end, `F2` or `E` gives or changes the role of a contribution, `Esc` returns to the block |
| `M` | Merge or move mode, the alternative to dragging (§7.1) |
| `Ctrl+D` | In the grid, copy the cell above |
| `Alt+↑` / `Alt+↓` | Reorder the selected chip or row. In a record form, outside a row, previous / next group |
| `Alt+PgUp` / `Alt+PgDn` | In a record form, previous / next group of fields |
| `Alt+Z` | Toggle compact and full modes (§24) |
| `?` | Show shortcuts: the staff keyboard help of §22 item 6, with this screen's keys under the header's, both from the screen registry |

Letter shortcuts apply only outside text fields, and on the item grid's cells the letters edit the cell. Item pills are blocks for the arrows but not `Tab` stops, so the toolbar and the pills never stand between the row and the blocks. Shortcuts avoid conflicts with the most common browser shortcuts (`Ctrl+N` is captured only when focus is in the list).

The keyboard grammar shared by every staff module, and the twelve interaction patterns, are in [interaction patterns](specs/interface/interaction-patterns.md). The shortcuts above are the catalog's own and agree with it.

## 14. Waves and acceptance criteria

| Stage | Includes | Depends on | Acceptance |
|---|---|---|---|
| Wave 1a: list and search | Read-only family row, status indicator (green/red/gray), unified search, 80/20 focus with lines and trail | 1.8 (Tantivy), 1.9 | 1 million records: server p95 < 50 ms per search page. Focus transition with no dropped frames in Chrome and Firefox on a reference desk PC, with full keyboard navigation |
| Wave 1b: editing | In-place editing, book and serial profiles, `update_work`/`update_instance` with `row_version`, continuous cataloging | 1.6, the §10 gaps used by the profile | Edit and export changes only edited MARC fields (round-trip test) |
| Wave 1c: grid | `<elz-item-grid>`, scanning, batching, `save_items` | 1.5 | 50 items scanned in a row without a dropped scan, refusal per cell |
| Wave 1d: copy cataloging | ISBN drafts from the local database, Z39.50/SRU station (§17) in Phase 4 | 1.7, 1.10 (matching), Phase 4 | Scanning an existing book's ISBN opens its grid |
| Wave 1e: authorities | Authorities column, "+ Authority" with autocomplete, link by role (§16), scope warning on rename | `agent_identifiers`, `update_agent` | Agent rename appears in all record pages and in MARC export |
| AI station | AI station (§17.2), enabled by configuration when the draft source port exists | `DraftSource` port, Wave 1d | Every field requires approval to save. ISBN with invalid digit is refused, and each field shows the origin mark |
| Circulation across the boundary | Small checkout form, patron side, orange connecting lines (§18) | Phase 3 (circulation, CalcDateDue) | Due date matches Koha, refusals appear in the small form, and catalog HTML contains no patron data |
| Wave 2: graph and merge | Drag lines, decision, quarantine, undo, full horizontal canvas | Wave 1, `merge` | Merge and undo restore database and MARC export to their previous state |

## 15. Changes from the sketch

Preserved: continuous vertical listing, left-to-right BIBFRAME family with Bézier connections, collapsible Hub, status pills and "+N," 80/20 focus with connected context, vertical expansion with profile fields, item grid anchored to the Instance, dimmed siblings, top trail, "+ New" by column, and drag-to-merge with both outcomes.

Refined or added:

1. **State in the URL** (back, reload, sharing a link with a colleague).
2. **Quarantine as the merge default**, with a count of what moves and **undo**.
3. **Keyboard alternative** to dragging and shortcuts for all navigation.
4. **Status indicator with two more states** (in transit/on hold, not for loan) and cues beyond color.
5. **Save by block and batch** rather than by keystroke, with refusals on the relevant field.
6. **Copy cataloging and duplicates** in the new family's first field.
7. **Server-side covers** with a cache, so the browser does not call third parties.
8. **OPAC** reuses the layout without editing or internal data.
9. The sketch shows edition contributors and tags that the model still lacks. They stay in §10 and require migration and mapping before the screen.

## 16. Authorities column and linking by role

The family's first column becomes editable (sketch v9). It is the **Authorities** column, with shared entities the core already stores in separate tables (`agents`, `subjects`).

### 16.1 Create and search

- **"+ Authority"** button at the top of the column with class selector and instant search:

| Class on screen | BIBFRAME | Model |
|---|---|---|
| Person | `bf:Person` | `agents`, `AgentKind::Person` |
| Family | `bf:Family` | `agents`, `AgentKind::Family` |
| Organization | `bf:Organization` | `agents`, `AgentKind::Organization` |
| Event | `bf:Meeting` | `agents`, `AgentKind::Meeting` |
| Subject (topic, genre/form, period) | `bf:Topic`, `bf:GenreForm`, `bf:Temporal` | `subjects`, corresponding `SubjectKind` |
| Place | `bf:Place` | `subjects`, `SubjectKind::Place` |

- Autocomplete queries the index by prefix in the selected class. The final item is always an explicit "Create … 'typed text'," as in §4.1 item 6.
- **Series are managed in the Work column**: a series ("Coleção Vaga-Lume") is a Work or Hub that the Work links to through `work_relations` (`PartOf`), created in the Work column. A **local collection** ("Acervo Histórico de Palotina") is an item attribute (`Collection` vocabulary, 952 `$8` in Koha) and is applied in the grid (§5) without a connecting line.

### 16.2 Link by role

Validate where a line can be dropped by the **role of the link**. The same Person can be the author of one Work and the subject of another (a book about Doyle), an Event can author proceedings, and a Place can be a subject or place of publication.

| Role | Accepted authorities | Valid destinations | Model |
|---|---|---|---|
| Contribution (author, illustrator, translator…) | Person, Family, Organization, Event | Work, Instance (edition contributor), Hub (creator) | `contributions` with `relator`, `instance_contributions` (§10) |
| Subject | all | Work | `work_subjects` (agent as subject: `SubjectKind::Person`, `Family`, `Organization`, or `Meeting`) |
| Place of publication | Place | Instance | `instances.place_id` (§10) |

- On drag start, the class supplies the default role (agents: contribution, subjects and places: subject). Only valid destinations for **any** role highlight. Dropping on a destination that accepts several roles shows a short choice list (arrow keys, `Enter` to confirm) with the default selected. Contribution asks for the relator term (autocomplete in `terms`, `Relator` vocabulary).
- The rule lives in the command (`catalog.link_authority { authority, target, role, relator }`). The screen only highlights what the server says is valid for that class and displays the refusal if the command disagrees.

### 16.3 Edit and rename

- Editing an authority changes **all** linked records. The focused block shows the scope before saving ("affects 3,012 records"), and the command (`catalog.update_agent`, `catalog.update_subject`) refuses stale `row_version` values as elsewhere.
- In the same transaction, the command **increments the `row_version` of all linked Instances** and records a reindexing effect for each. Otherwise, the OPAC page cache by record version (spec `docs/specs/opac/search-and-record.md`, item 9) would display the old name. The indexer reindexes in batches (task 1.8) without blocking the writer.
- Merging authorities follows §7 (Agent → Agent), and the source heading becomes a variant form.
- External identifiers (VIAF, LCNAF, BN) live in `agent_identifiers` (§10) and appear as chips linking to their source in the focused block.

## 17. In-block capture stations: Z39.50/SRU and AI

A focused Authority, Work, or Instance block can replace its body with a **capture station**. Usual fields hide while it is open to keep the screen clear, then return when it closes ("← Back" or `Esc`). The station stays in the block without a modal or detached block.

### 17.1 Common port: draft sources

- Z39.50, SRU, and AI are doc 04's **draft sources** behind a single application-layer port (`DraftSource`). They take a query (text, title/author/ISBN, photos) and return drafts with provenance. They run **only on the server**. The browser never contacts external servers (CSP, privacy, offline operation at the desk).
- Each source has its own timeout. Query configured sources in parallel, returning results to the station as ready (HTMX with short polling or SSE). A slow or offline source shows "no response" without holding up other sources.
- Each institution keeps its list of servers in the database, with host, port, database, syntax, and encoding in priority order. The "⚙️ Servers" button shows and toggles the institution's servers. Editing the list is an administrative task, with its own screen from card `CC2-02`. The servers of `elzevir.toml` enter the list once ([ADR 0032](adr/0032-copying-records-from-other-catalogs.md), [copy cataloging](specs/catalog/copy-cataloging.md)); ports and certificates stay in the file.
- **Approve** (`✓ Aprovar`) never saves directly:
  - authority: fill the Authority block with the authorized name, dates, and source identifier (`agent_identifiers`);
  - bibliographic record: received MARC goes through `marc_to_bibframe` (same import path) and task 1.10 **matching**, which proposes linking the Instance to an existing Work (another edition) in place of creating a Work. A duplicate ISBN opens the existing Instance's grid (§6.3 item 5). Received MARC becomes the source record, with `origin = z3950:<servidor>` or `sru:<servidor>` (§10).
- Context per block: in Authority, search authority databases (BN, VIAF, LCNAF). In Work and Instance, search bibliographic sources by title, author, and ISBN.

### 17.2 AI station (multimodal)

Specified now to be enabled as soon as the draft source port exists (Paulo's decision, 2026-11-13). Disabled by default.

1. **Inputs**: photos (cover, title page, cataloging-in-publication record) and an optional prompt for that item.
2. **Pipeline order** to reduce invention:
   1. read the cataloging-in-publication record (CIP) and title page;
   2. extract the ISBN and validate the check digit. Mark and discard an invalid ISBN;
   3. search by ISBN in the local database (duplicates) and configured Z39.50/SRU sources;
   4. only then ask the model to fill **gaps** that the CIP and sources did not cover.
3. **Fixed-schema output**: the model returns JSON validated against an Elzevir schema (Work and Instance fields from the category profile), which becomes a draft like the others. The library's instruction text supplements the request while retaining the format. Out-of-schema output is discarded with a warning.
4. **Source mark per field**: each draft value shows **"read from photo"**, **"from source <server>"**, or **"suggested"**. Suggested CDD, Cutter, and subjects appear only as suggestions. The mark goes to `audit_log` when the draft is approved. The source record carries `origin = ai:<modelo>`.
5. **Every write requires human approval** and each field is editable before approval.
6. **Configuration**, per institution, in `elzevir.toml` or, from stage E3 of [ADR 0028](adr/0028-one-assistant-with-typed-tools.md), in the AI Center of Administration ([assistant](specs/interface/assistant.md#2-configuration-the-ai-center)):
   - provider and model as **free text** (a fixed list in code would age);
   - API key on the server only (environment variable or referenced secret file), never sent to the browser or written to the database. An administration screen may write that secret file (Paulo, 2026-12-21, ADR 0028): the key is typed once and never returned, the environment variable keeps precedence, and a setting in the server file turns the screen off. Until stage E3 is on `main`, only the file and the environment variables configure it;
   - API providers only. A local model is too heavy for the library server (Paulo, 2026-11-16);
   - description and classification standards (RDA or AACR2, CDD edition, the library's Cutter table such as PHA) and the library's permanent instruction.
7. **Photos**: use and discard them in the request, except the cover, which may become the Instance cover (§6.4) if the cataloger approves.

For the initial [photographic intake](specs/catalog/ai-proposals.md#staff-photographic-intake),
a cataloger opens the photo station inside a new family and reviews the
transcribed title, contributors and ISBNs. Back returns focus to the opener.
When catalog lookup is enabled, each printed ISBN has a check button.
Explain that configured sources receive the selected ISBN. Show the local
matches first and distinguish exact, different and unverified source ISBNs.
Move focus to the results. A new check replaces them. Offer comparison
for a local edition or a mapped exact match. Show the title, contributors
and ISBNs side by side with a text verdict for each field. Returning from
comparison focuses the chosen candidate. Discard releases the reading.
Comparison never fills the form or grants approval.

When preview is enabled, require an explicit choice for each property.
Offer available sources, manual entry and omission of optional lists.
Preserve entered values on validation errors. Show final ISBN matches
before offering to review a distinct edition. Open the existing approval
page in a new tab from an explicit link so the manual form keeps its edits.
Ask before leaving changed choices, including when discarding the
transcription. Cancel keeps the comparison intact. While a confirmed
discard is pending, prevent further edits and keep Back and Escape
available. Keep horizontal scrolling inside the comparison table on
narrow screens. Back and Escape never grant approval.

Where the institution enables suggestions, show an explicit request button
only for properties absent from both descriptions. Explain what the provider
will receive. Mark each returned value as an unverified suggestion, keep the
current choices and edits, and let the cataloger select it explicitly. Keyboard
users can leave the comparison while waiting. An empty answer or provider
failure leaves the ordinary field controls usable. If the server denies
access, clear the photo review, announce the stale review and focus Back.
Keep the separate manual family draft intact.

## 18. Catalog ↔ Patrons boundary and checkout

Catalog and patron sit on opposite sides of a visual **boundary** on the catalog's right edge. The boundary is enforced **on the server** as well as in CSS.

### 18.1 Boundary rules

- **Catalog side**: the same screen as before (§2 through §8), free of patron data in HTML.
- **Patron side**: dedicated route `/equipe/leitores/{id}`, loaded only on crossing the boundary, with **circulation permission**. Opening the record goes into `audit_log` (who viewed which patron and when). On return, the patron side is removed from the DOM so no patron data remains hidden offscreen.
- Sliding between sides is only a transition (View Transitions). The actual change is the route and loaded fragment.
- **Nothing of the patron side stays in the browser.** Every answer of the staff interface carries `Cache-Control: no-store`, decided by the kind of route in one place, and signing out sends `Clear-Site-Data: "cache"` ([LGPD](specs/circulation/lgpd.md), items 17 and 18). After signing out, "back" shows the sign-in page, never the patron record.

### 18.2 Flow 1: checkout from the item

1. A green (available) pill shows **"⇄ Check out"** for users with circulation permission.
2. The button opens a **small form** in the pill with the `cardnumber` field (barcode scanner or typing). `Enter` submits.
3. The server applies **circulation rules** (Phase 3): due date calculated with Koha parity (CalcDateDue), blocks, debt above the limit, another patron's hold. The due date comes from the response.
4. Success: the pill turns yellow with **"Due DD/MM"** and an arrow **→** against the boundary. Refusal: the reason appears inside the small form (for example "Debt of R$ 12.00 above the limit") and the pill stays green.
5. The → arrow only appears with circulation permission and crosses the boundary to that patron's record. The catalog success notice shows the patron only to users with that permission.

### 18.3 Flow 2: checkout from the patron record

1. On the other side of the boundary, the **patron record** is on the right, with the barcode checkout form **inside the patron block itself**.
2. On the left are only the items **on loan to that patron**, joined to the record by orange connecting lines.
3. Each scan submits a checkout under the same rules as flow 1. On success, the item joins the list and the new line animates into view. On refusal, the reason appears in the form.
4. Renew and check in appear on each listed item and also use circulation commands.
5. Cards, connecting lines, compact and full modes, and the animated crossing back to the catalog: §24.

### 18.4 Patron record and LGPD

- Display CPF **masked** (`***.419.829-**`). Revealing it in full requires an explicit action recorded in `audit_log`.
- **No reading profile field** (nothing like "checks out crime novels every two weeks"). Reading habits are sensitive data.
- Keep loan history only with the patron's **consent**, as in Koha's privacy preference (`privacy`).
- Fixtures and sketches use fictional patrons (`CLAUDE.md`).

## 19. Decisions from sketch v9

Approved by Paulo on 2026-11-13, from the review of sketch `elzevir-esboco-v9.html`:

1. **Authorities column** on the left, with "+ Authority," a class selector, and index-backed autocomplete (§16.1).
2. **Validation by role** rather than class: contribution, subject, and place of publication, each with its own destinations (§16.2).
3. **Series** is a relationship between Works (`PartOf`). **Local collection** is an item attribute applied in the grid (§16.1).
4. **External authority identifier** in `agent_identifiers` alongside variant forms (§10).
5. **Authority renaming** warns about scope and increments the version of every linked Instance because OPAC caches by version (§16.3).
6. **In-block capture stations** (Z39.50/SRU and AI) on the server, behind the draft source port, with per-source timeouts and approval through matching in 1.10 (§17.1).
7. **AI** with a hybrid pipeline (CIP, validated ISBN, sources, then gaps), fixed schema, "read from photo" / "from source" / "suggested" marks, approval required before saving, free-text key and model in `elzevir.toml`, and API only. Specify the station alongside copy cataloging so it can be enabled when the port exists (§17.2). Where the key is entered was amended on 2026-12-21 (§17.2, item 6).
8. **Server-side boundary**: dedicated patron route, circulation permission, `audit_log` for every access, and no patron data in the catalog DOM (§18.1).
9. **Inline checkout** under the server's circulation rules, with refusals in the small form and the → arrow only with permission (§18.2).
10. **Patron record**: masked CPF, no reading profile, and history only with consent (§18.4).
11. **Layered `Esc`**: close transient elements first, then return straight to overview. Pending edits are never discarded silently (§3).
12. **Performance**: animate only the focused family, query the index for autocomplete, draw lines only inside a family and show counts for heavily linked authorities, and keep JS out of inline markup (§11).

## 20. Interactions from the cataloger's perspective

Approved by Paulo on 2026-11-14, with draft `elzevir-rascunho-v10.html` as the visual reference. These decisions take precedence wherever they conflict with earlier sections. The criterion is day-to-day work, ordered by frequency: add an item to an existing Instance, catalog a new edition of an existing Work, and finally create a new record.

1. **One field for everything.** The search bar accepts a scanned ISBN, barcode, or text and decides what to do. A known barcode opens that item's grid. A known ISBN opens the Instance's grid. An unknown ISBN opens "+ New" with the draft already loaded (§6.3). Other input is a search. One server function owns the rule.
2. **Compact list, blocks in focus.** Outside focus, each family is a compact row (title, main contributor, classification, editions, and items with status indicator), so about 15 fit on screen. The focused family opens the blocks with connecting lines (§2, §3). The five-track grid and connecting lines only apply to the focused family.
3. **Lines show relationships and the keyboard creates them.** Link an agent, subject, Hub, or series by typing in the autocomplete field (§4.1 item 6). Dragging is reserved for moving items and merging (§7), always with "Undo."
4. **The block is the unit of saving.** There is no "save record" action. Each block saves on its own with `row_version` (§9). A notice with "Undo" appears after saving. Undo writes the previous values as a new version. A confirmation dialog is used only for merging (§7.2).
5. **Hub suggested when applicable.** Cataloging never requires creating a Hub. When a second Work receives the same uniform title as another, the block suggests "Group in a Hub." Accepting creates the Hub and both links in one command.
6. **Authorities are chips outside focus.** In a compact row, author and subjects appear as chips inside the Work. Authority cards and dashed connecting lines appear only in the focused family.
7. **Continuous cataloging inherits the previous record.** With `Ctrl+N` (§6.2), publisher, place, year, language, and subjects come from the previous record and are marked "inherited" until confirmed or changed.
8. **Work lists and facets in a horizontal strip.** Immediately below search, a compact strip shows saved filters ("whole catalog," "my recent," "incomplete for profile," "imported today," "quarantined") as segmented buttons, facets (material, branch, language, year) as menus with counts, active filters as removable chips, and sort order. The blocks have the entire width, without a sidebar. The cataloger works in batches.
12. **Column widths.** Work and Instance are the widest columns because they hold the fields a cataloger reads. Authorities and Hub are the narrowest (reference ratio 0.8 : 0.7 : 1.55 : 1.7 : 1.35). Hiding a column returns its width to the others.
9. **Validate without blocking unnecessarily.** A blank optional field never prevents saving. A missing required profile field marks the record "incomplete" and sends it to the work list. Only fields essential for the record to exist (Work title, Instance title, material type) trigger a command refusal.
10. **All BIBFRAME fields.** The focused block has "All fields," which shows every property the model stores for the entity in addition to the category profile (§4.2). Properties are grouped (variant titles, identifiers, notes, relationships, roles, dates, audience) and still appear without MARC tags. BIBFRAME properties the model lacks enter through the gap list (§10), with migration and mapping before they reach the screen.
11. **Export the record.** The focused Instance block exports the record in MARC21 (ISO 2709) and MARCXML through the same `bibframe_to_marc` as batch export, and in BIBFRAME 2.0 RDF/XML using the Library of Congress vocabulary. It also exports RIS, BibTeX, MODS, and Dublin Core for citation and interchange ([citation and interchange](specs/catalog/citation-and-interchange.md)). Selecting multiple families exports a batch in the same format.

| Interaction | Task |
|---|---|
| 2, 6 (compact list, chips) | 2.4, with 80/20 focus |
| 3, 4, 9, 10 (link by typing, save by block with undo, incomplete, all fields) | 2.5 |
| 5, 7 (Hub suggestion, inheritance with `Ctrl+N`) | 2.6 |
| 1 (one field for everything) | 2.7 (barcode) and 2.8 (ISBN) |
| 8 (work lists and facets in a horizontal strip) | 2.10 (new) |
| 12 (column widths) | 2.3 (done) |
| 11 (export the record) | MARC21 and MARCXML in 2.4, BIBFRAME RDF/XML in 2.11 (new), citation and interchange in Phase 4 |

### Review selected identifiers (IA9a)

The selection bar lets cataloguers [check ISBNs and ISSNs](specs/catalog/batch.md#identifier-review-ia9a). It also opens the [change of a property in the records selected](specs/catalog/record-batches.md#the-screen-pr-2), a page of its own.
Open a keyboard-accessible dialog with counts, the edition, identifier position
and evidence for each finding. Open a family in a separate tab to preserve
selection and edits. Closing or pressing Escape discards the review without
changing records. The review itself cannot apply a candidate.

### Verified identifier correction (IA9b)

For one flagged checksum mismatch, offer an empty input for the number
verified on the publication. Show the exact stored value and proposed
normalized value together, alongside the edition and position. Require
a separate approval or rejection. Never prefill a candidate. Recheck the
selection after saving before approving another change. Closing or Escape
discards a pending preview. Once sent, an approval may already have committed.

### Selected corrections (IA9c)

Allow up to five blank transcriptions at once, one per edition. Explain
the limit and allow individual removal before comparison. Show only the
chosen rows together for the decision, with count, source, edition,
revision, identifier position, scheme and old and new numbers. Default
focus to discard. Approve the entire comparison explicitly or discard it
and start again. Preserve the family selection for a fresh check.

## 21. Universal import in the staff interface

Proposal I0. Screen implementation belongs to I7 of the
[universal import specification](specs/catalog/universal-import.md).
It has a dedicated staff route accessible with cataloging permission, outside
the TUI. It uses Askama + HTMX and Fluent (en before pt-BR).

### 21.1 Steps and visible results

1. **Upload file:** show limits before upload, show progress, and allow
   going back without creating catalog records.
2. **Check format:** show the detected format and evidence, with a manual
   override. Ambiguity requires review, and an override repeats validation in full.
3. **Prepare and map:** analyze the entire file. For a spreadsheet, check the
   mapping of columns to BIBFRAME properties and item fields. Uncertain suggestions
   require a decision. Choose registry entries by name, without local abbreviations.
4. **Preview and edit:** show three initial records, with access to the rest,
   in Work / Instance / Item blocks. MARC sources show side-by-side inspection,
   before/after comparison, and individual edits or batch rules.
   Edit spreadsheets directly in BIBFRAME. Applying a rule shows its scope.
   Rules, exclusions, and matching are forms with lists. Recipe JSON stays
   collapsed in **Advanced**.
5. **Review problems and matching:** show errors and warnings from the entire
   file and allow navigating to the record/field. Missing or duplicate barcodes
   go to review. Use the same rules and actions as the CLI. Changing a choice
   invalidates the previous preview and signals that preparation is required again.
6. **Confirm:** a separate action with counts, warnings, and replacements.
   Pending errors block confirmation. Warnings stay visible. Saving an edit
   never confirms the batch. The server validates the submitted revision.
7. **Report:** show what the writer actually confirmed, including item refusals
   and partial interruption. Refreshing the page does not import again. Explain
   that the batch is removed on completion and offer the report without raw source data.

### 21.2 Keyboard and preserving review

- `Tab`/`Shift+Tab` move through controls in visual order. Lists and the grid
  support keyboard navigation, with label, position, and associated error.
- `Enter` activates the focused control. In a field it does not confirm the batch.
  `Ctrl+Enter` applies the edit to the prepared batch without writing to the catalog.
  Only the explicit confirmation button starts import.
- `Esc` first closes menus, help, and temporary comparison, then goes straight to
  the batch overview. Prepared choices and edits remain. Unsaved local edits
  offer explicit save or discard. A save error leaves the content and focus
  on the problem.
- Leaving the route preserves the private batch. **Cancel batch** is a separate
  action with confirmation explaining that it removes the original and edits.
  `Esc`, session expiry, and switching steps never discard work without warning.
- Columns, repeated fields, excluded records, rules, invalid values, warnings,
  and partial results are never silently lost.

### 21.3 Scope of exceptions and boundaries

The preparation route is an exception to the single-screen flow in §1.1.
Editing MARC before import is a batch-only exception at the boundary. Read-only
inspection of cataloged MARC remains as in §1.2 and §9.
Here saving by block (§20.4) means saving preparation outside the database.
All official properties and lists follow ADR 0003 without profiles.

The server requires a session, permission, and CSRF for changes and confirmation.
It validates institution, operator, and opaque batch ID. Uploaded content is
displayed escaped. The web calls `elzevir-app` ports. It never reads MARC or
SQLite directly, starts the CLI, or decides matches in the browser.

## 22. Staff header and theme

Basis: Paulo's home screen draft (`elzevir-home-v11`, 2026-11-20), adapted to the server.

1. **A header on every staff screen** except login, in two rows as in the draft. The first has the Elzevir mark (the crab with a book, `elzevir_tray_icon` from Paulo's assets in `assets/assets/elzevir_assets_rust`), area label, orange "New" button, theme button, and operator with a menu including "Privacy policy" ([privacy policy](specs/operations/privacy-policy.md)) and "Sign out." The second has the search box, with the active scope inside it, and icon-only scope buttons on the right (tooltip with name and shortcut). Operations such as Check-in follow a divider and use orange.
2. **The bar has scopes.** Each scope defines what the field searches or does: Patrons (name, CPF, or card), Catalog (title, author, ISBN, or subject), Repository (the catalog's Instances with a digital deposit), Check-in (item barcode), and Renewal (item barcode, [renewal](specs/circulation/renewal.md), items 10 to 14). A scope searches or operates:
    - **Search scopes** (Patrons, Catalog, Repository). Submitting sends to `/equipe/busca?escopo=…&q=…`, which goes to the scope's screen (`/equipe/leitores?q=`, `/equipe/acervo?q=`, `/equipe/acervo?q=&f=deposit:any`). The Repository scope is the catalog search with a filter, never a screen with its own search box ([deposit](specs/repository/deposit.md), stage 5).
    - **Operation scopes** (Check-in, Renewal). **The first reading executes** (Paulo, 2026-12-19, decision F-07 of the v7.5 audit). The bar sends the barcode with `POST` and the operation runs where the operator is: the answer is a line in a **result strip** just below the bar, the field is empty and focused for the next reading, and the screen the operator was on stays, so whoever is cataloging a record and takes a book back does not leave the record. The strip keeps the readings of the current sequence, the newest on top, with their count, and goes away when the operator changes scope, presses `Esc` with the bar empty, or after a time without a reading. A success line names the barcode, the title, and what follows (the new due date, the Item's destination, an amount charged). A refusal line states the fact, the value, and the source of the rule that decided, and offers its actions, such as confirming an exception, for an operator allowed to override and with a reason; the next reading never confirms it ([barcode scan](specs/catalog/barcode-scan.md), items 12 to 14).
    - **The strip never shows the patron.** The bar is on every staff screen, the catalog's included (§18). No strip line carries a name, card number, or ID number. When the operation calls for the patron (a hold to set aside, a debt to receive), the line offers to open the service, which goes to the patron record's own route, with its permission and its `audit_log` entry.
    - **Without scripts** the bar's form sends the same `POST`, and the server answers with the scope's desk (`/equipe/circulacao/devolucao` or `/equipe/circulacao/renovacao`) showing the result, so the first reading executes there too. The desks stay screens of their own, for staff who prefer to work in them and for the modes that need more room (a stated return date and the book drop, roadmap item `W2-14`).
    - **The return date.** With Check-in chosen, a line under the field says what date the readings take: now, the return box's day, or a date given (`F6` goes to the next). Off "now" the line is a band in a color of its own, as wide as the header, that stays until the operator goes back; changing the scope, leaving the screen, and midnight go back to "now" by themselves ([check-in](specs/circulation/check-in.md), items 22 to 27; roadmap item `W2-14`).
    - **The branch is the session's active branch.** A staff session has one active branch, shown in the header at all times, and every operation of the bar and of the desks uses it; no desk screen asks for the branch again. Changing it is an explicit gesture in the header, offered when the installation has more than one branch, and the change is recorded in `audit_log`. The audit entry of each operation keeps the branch where it was done. The pending counts of the home and of the hub pages follow the active branch. This also serves a single library with more than one desk, and it is the first step toward branch networks.
    - **Narrow screens.** The header fits every width from 320 px up, so no staff page scrolls sideways because of it. Labels give way before tools: first the area label and the operator's name, then the words beside the icons, which keep their accessible names. On a phone the brand and the tools wrap into further lines in reading order, a menu opens across the header, and the active branch takes the width its line has left; its name is shortened with an ellipsis when it must be and is never hidden. `e2e/staff-entries.mjs` checks the widths in the browser.
    - **Koha reference.** The Check in and Renew tabs of Koha's header (`home-search.inc`) are `POST` forms to `circ/returns.pl` and `circ/renew.pl`, so the first reading executes there as well. Koha then changes page at every operation and shows the patron on the check-in page; Elzevir stays on the screen and keeps the patron out of the strip.
    - **In force.** The active branch is in the header since the first part of roadmap item `W2-02`: where a session starts, how it changes, and what is kept are items 50 to 55 of [staff profiles](specs/operations/staff-profiles.md), and the desks' branch lists start at it. Since the first part of roadmap item `W2-01` the bar's form is a `POST` with the session's token, the first reading of Check-in and Renewal executes at the active branch, and the answer is the scope's desk with the result, which is the behavior without scripts ([barcode scan](specs/catalog/barcode-scan.md), item 15); a search scope's `POST` goes where `GET /equipe/busca` goes. Since the second part of `W2-01`, with scripts, the answer is one line of the result strip under the header and the operator stays on the screen they were on ([barcode scan](specs/catalog/barcode-scan.md), item 20); the line never names the patron. Renewals record the active branch as check-ins do ([renewal](specs/circulation/renewal.md), item 15), and the whole nine-step acceptance script of Pass 3 runs in `e2e/operate-by-code.mjs`, steps 1 to 6 also with scripts off; `W2-01` is complete. Since the second part of `W2-02` no desk asks for the branch: the check-in desk and the patron record name the active branch and send it, and the pending counts follow it (item 14).
3. **Permission.** A scope or "New" item appears only for staff with access to its screen. `/equipe/busca` refuses scopes without permission (403) and unknown scopes as invalid requests (400). Patrons requires circulation or patron permission (boundary, §18). Check-in and Renewal require circulation. Catalog applies to all staff. Repository requires cataloging permission.
4. **"New"** opens a menu of what the operator can create, and **starts with the work of the hub they are in** (item 18; roadmap item `W2-10`): record in Catalog, patron in Patrons, digital deposit in Repository, subscription in Serials, basket, purchase suggestion and vendor in Acquisitions, news item and page in Portal. A line separates them from the rest, which follows in the registry's order, so the menu is the same everywhere and only its order changes. The home and a hub that creates nothing show the registry's order.
    - Each entry belongs to the hub of its screen, unless the registry names another (`hub`): the deposit opens the catalog, and its work is Repository's.
    - Two entries open the list where the first choice is made, because what they create needs it: the digital deposit opens the catalog in the Repository scope to choose the Instance, and the basket opens the vendors to choose the vendor.
    - An Item has no entry: it is added to an Instance, in the Instance's Item grid, and an entry without an Instance would lead to no form (item 13).
5. **One registry (W1-5a).** Every staff screen is declared once, in `data/elzevir/staff-screens.json`: its route, its home hub (item 18), its kind (operation, worklist, record, register of shared records, policy, print, or hub page), the access test the server applies, and the Fluent key of its name. A route that is not a screen of its own (a fragment, a dialog, a file, or a field check) is declared under `support`, with the screen it serves, whose home and access it shares. The header's scopes, "New" items, modules, and tools name a screen by its route, with their own name, icon, tone, and shortcut; a view of a screen, such as the Repository module's listing of the catalog, adds a query and may offer the entry to fewer people than the screen admits. `cargo xtask codegen` writes the registry into the web crate, and `cargo xtask check-entries`, part of `cargo xtask ci`, refuses:
    - a staff route that answers `GET` without an entry (a screen may also be one value of a route's parameter, such as `/equipe/importar/leitores`);
    - an entry whose route the router does not have;
    - a shortcut taken twice, or one of the letters reserved by item 6, the zoom (§24.1), or the browsers' own menus;
    - an entry whose text is missing in either language;
    - an entry without a destination that does not name the roadmap item that gives it one (item 13).

    Whether the registry's access test is the one the route applies is a question for a running server: the entries tests check that what the header hides from an operator, the server refuses. A new screen, from any front, is declared in the registry in the pull request that adds it. Every staff route that answers `GET` has an entry: a screen, or a support route that names its screen. A route with a parameter is declared by an entry with the same address, or by a screen that fills the parameter in when the router has no route of its own for that address: the screen `/equipe/leitores/novo` does not declare the record `/equipe/leitores/{id}`.
6. **Shortcuts** (also apply outside text fields because they use `Alt`): `Alt+U` Patrons, `Alt+C` Catalog, `Alt+P` Repository, `Alt+D` Check-in, `Alt+R` Renewal (item `W1-6`), `Alt+A` Authorities (item `W1-7`), `F6` the return date of the Check-in scope (item 2), `Alt+N` opens "New," and `Alt+K` opens and closes the advanced search ([advanced search](specs/catalog/advanced-search.md), item 13). `/` focuses the bar. A shortcut is announced only once its feature exists, so that no announced shortcut is without effect ([barcode scan](specs/catalog/barcode-scan.md), item 19). `Alt+L` opens the library's lists, for staff who keep them (item 17). `Alt+I` opens the help. `?`, outside a text field, opens the keyboard help: the letters of the scopes the operator may use and the header's own keys whose access test passes, both drawn from the registry (item 5), which declares the header's keys next to the scopes and refuses a key taken twice. The user menu also opens it. Keys that belong to one screen (the zoom, the item grid) stay with that screen: the registry declares them in `screen_keys`, and the help lists them on that screen only, under the header's keys. A screen key is never `/`, `?` or a header key, and takes `Alt` only with a reserved letter.
7. **Each screen chooses its initial scope** (catalog opens in Catalog, or in Repository when its `deposit` filter is on, an Instance's deposit screen in Repository, patron record in Patrons, desk in Check-in). A screen that names none takes the scope of **its hub** (roadmap item `W2-10`), which the registry declares once per hub: Patrons for Circulation and Patrons, Catalog for Catalog, Authorities for Authorities, Repository for Repository, Subscriptions for Serials, Orders for Acquisitions, News and pages for Portal. Home, a hub without a search of its own (Reports, Administration), or a scope the operator lacks starts with the first allowed scope. Home has no field of its own, so its initial focus is the header's field: a reading made right after signing in is not lost ([barcode scan](specs/catalog/barcode-scan.md), item 16).
    - **Scopes of one hub.** Subscriptions (title, ISSN or call number), Orders (title of the ordered work) and News and pages are in the bar only on the screens of their hub, before the fixed scopes, which keep their places. The row of icons does not grow with each module, and a module gets the quick entry the catalog has. They have no `Alt` letter: a letter that works on some screens only would be announced without effect on the others (item 6). They send the text to the module's own list, with its permission.
    - **No hub starts in an operation.** Check-in and Renewal act on the first reading (item 2), so only a desk or the operator chooses them: a barcode read on the page of the Circulation hub searches, and never returns an Item by surprise. `cargo xtask codegen` refuses a registry in which a hub starts in an operation, in a scope that is not on its screens, or has a scope of its own and does not start in it.
8. **Colors by domain**, as CSS variables in both light and dark themes: orange for circulation, teal for catalog (the Repository scope and module included, since the repository is part of the catalog), blue for patrons, and slate for management.
9. **Theme.** By default, follow the system (`prefers-color-scheme`). The button toggles light and dark and saves the choice in this browser only. It also applies to OPAC.
10. **Works without scripts.** The bar is a form with scopes as options. JavaScript only changes help text and handles shortcuts and theme. Fonts and icons are local because the security policy blocks external resources.
11. **Home screen as in the draft.** On the left, the noticeboard with the welcome note. On the right, the hubs, each one once, in a fixed order and without group headings. The hamburger menu in the upper left lists the same hubs. The draft had nine modules: Circulation, Users, Cataloging, Authorities, Repositories, Serials and Acquisitions, Reports, Tools, and Administration, with the screens that already exist listed below them in the menu. Item 18 replaces that list with the ten hubs, and stays the source for their names, order, and colors.
13. **Nothing without a destination (Paulo, 2026-12-19, decision F-06 of the v7.5 audit).** This replaces the placeholder rule of 2026-11-20, which showed what the draft foresaw as disabled and labeled "coming soon." That rule said each marker would become a real entry when its screen existed; a month later, markers were still in place over screens that were ready, and other entries led nowhere. The rule is now the opposite one, and a machine checks it:
    - **No entry without a destination.** The screen registry (item 5) accepts an entry only when its address answers. What is planned stays in the roadmap, not on the screen. No module, scope, "New" item, button, or shortcut is shown disabled, labeled "coming soon," or announced without effect.
    - **No destination without an entry.** Every staff page has an entry in the registry, with its home hub (item 18).
    - **What had a marker.** Administration, "New subscription," and Lists already have their destination (item 17). Authorities and Serials get a hub page. The Authorities and Renewal scopes get a destination, and their reserved shortcuts (item 6) are announced from then on. "Show all" opens the system map (item 18). Chat, the personal calendar, notifications, AI outside the capture station (§17), and "Customize" leave the screen until the feature exists; each returns as a registry entry in the item that delivers it.
    - **"New authority" leaves the "New" menu (`W1-5c`).** The audit took it that a screen creating an authority already existed; there is none. An authority is created where it is used, from the Work it describes: the "+ Authority" panel of the Authorities column finds the name or creates it and links it in the same command ([authorities](specs/catalog/authorities.md), items 6 to 9), and an authority file comes in through the authority import of the Authorities hub. An entry that opened a blank authority form would make authorities that no Work names, which the unused authorities list then asks to delete. The entry returns as a registry entry if an item delivers a screen that creates an authority on its own.
    - **In force.** The rule binds every new entry from now on. The markers that remain from the old rule are the ones listed in item 17; they were removed by the navigation items of the evolution roadmap (`W1-5a` to `W1-7`), and the last one, the Authorities scope, got its screen with `W1-7`. `cargo xtask check-entries`, created by `W1-5a`, then fails on an entry without a destination.
12. **Dotted background.** All staff and OPAC screens use the draft's light dotted background, with dark-theme colors. OPAC uses the same mark with the label "Online Catalog · OPAC."
14. **Pending tasks in modules.** For staff with circulation permission, the home Circulation card shows three counts:
    - overdue loans, excluding lost items;
    - holds waiting on the shelf;
    - notices in the print queue.

    Only counts are shown, from one read on the pool (`PendingReader`), with no patron names. Hide zero counts. If the read fails, the card has no counts and the page opens normally. Overdue status is calculated on request by comparing the stored due date with the current instant.
    - **On the Patrons card** (item `W2-24`). For staff who may open the list of entries waiting for staff, the Patrons card shows how many registrations from the public catalog and how many requests to change details wait, each opening the list (docs/specs/opac/patron-account.md, item 40b), under the same rules: zero is hidden and a count that cannot be read is left out. They are the library's, not the active branch's, because the list is.
    - **At the active branch** (item `W2-02`, second part). The counts of the home and of the Circulation hub are read at the session's active branch (item 2): overdue loans made there, holds waiting for pickup there, and titles with Items on its shelves to pull for holds. A count that opens a list opens it at that branch (`?biblioteca=`), so the list shows what was counted; the overdue loans open their own list, which is always the active branch's ([overdue list](specs/circulation/overdue-list.md)); changing the branch in the header changes the counts at the next page. The notices to print stay the library's, because their queue lists every branch. An installation without branches counts everything, as before.
15. **The header arrives with the page.** A staff page leaves the server with the operator's full header already in it, so no part of the header changes a moment after the page shows, on a full load or when the page is changed in place (`prefetch.js`). The templates still write the short header of item 10 with the header's address (`/equipe/barra?escopo=…`, plus the catalog's search); the server replaces it with the full header for the signed-in operator, drawn from that address's parameters, before the page goes out. Without a session the short header goes out as written, and it still asks for the full one by itself. `/equipe/barra` keeps answering the header alone.
16. **Refused and not found, inside the frame (W1-2).** No staff address answers a signed-in person with an empty page. An address their permissions do not cover gets the refusal page ([staff profiles](specs/operations/staff-profiles.md), items 27 to 30): which permission the screen asks for, which profiles have it, and what to do next. An address that nothing answers gets the not-found page, with status 404: it repeats the address asked, says that nothing is there, and leaves the focus in the header's field, so the next thing typed or read is a search. Both pages carry the full header of item 15 and a link to the home. The not-found page is also what a signed-in person gets for a feature this installation does not have connected.
17. **No entry without a destination, no false "coming soon" (W1-2).** Every entry of the home, the drawer, the "New" menu and the header's first row that has an address leads to a screen that answers, for every staff member it is shown to; an entry is marked "coming soon" only while no screen does its work. Three corrections follow from this rule. The **Administration** module leads to `/equipe/admin`, a page with the registry's screens whose address is under `/equipe/admin/` and that the operator may use, in registry order; the module is shown to whoever may use at least one of them, and the page refuses the others (item 16). **New subscription**, in the "New" menu, leads to the new subscription screen for staff who may create subscriptions. **Lists**, in the header's first row, is a link to the library's lists (`/equipe/listas`, `Alt+L`) for staff who keep them, and is absent for the others. Since `W1-7` no placeholder remains: the Authorities scope leads to the list of authorities ([authorities](specs/catalog/authorities.md), items 33 to 41), and the registry accepts no entry without a screen (`cargo xtask codegen` refuses a scope, a "New" entry or a hub without one), and a test checks that the home and the header show no "coming soon" marker and no disabled button.
18. **The ten hubs (Paulo, 2026-12-19, decision F-04 of the v7.5 audit).** Staff navigation has ten hubs and the home. The order is by how often the work is done: the desk first, then technical services, then management.

    | # | Hub | pt-BR | The work it names | Domain color (item 8) |
    |---|---|---|---|---|
    | 1 | Circulation | `Circulação` | Check out, check in, renew, pull holds, transfer | Orange |
    | 2 | Patrons | `Leitores` | Find, register, and serve the patron | Blue |
    | 3 | Catalog | `Catálogo` | Describe the collection in blocks and look after the physical items | Teal |
    | 4 | Authorities | `Autoridades` | Keep names, subjects, and places, and their links | Teal |
    | 5 | Repository | `Repositório` | Deposit and serve digital files | Teal |
    | 6 | Serials | `Periódicos` | Subscribe, receive, claim, and route issues | Teal |
    | 7 | Acquisitions | `Aquisições` | Suggest, order, receive, pay, and follow the budget | Slate |
    | 8 | Reports | `Relatórios` | Consult, build, and keep reports | Slate |
    | 9 | Portal | `Portal` | Look after what the public sees: news, pages, appearance, and public lists | Blue |
    | 10 | Administration | `Administração` | Policy, records shared by the modules, staff and access, and the system | Slate |

    - **Every screen has one home.** Each staff page belongs to one hub and to one section of it. A screen may have further entries in other hubs; the home is one, and it decides the way back, the domain color, and the bar's initial scope (item 7).
    - **The name of a hub says the work.** No hub is named after a category of software. The "Tools" hub no longer exists: each of its screens has its home in the hub of the thing it changes, so a new screen cannot be added without deciding whose work it is.
    - **Operations before records.** A hub page opens with what is done every day. Records and policy come last, with a link to Administration, which is their home.
    - **What served more than one module.** The label studio has its home in Catalog and the card studio in Patrons; sheets, printer adjustments, images, and designs are shared records under Administration. Each import class has its home in the hub of what it brings: records in Catalog, authorities in Authorities, patrons in Patrons. News, pages, their versions and preview, and appearance have their home in Portal. No screen changes its address; what changes is where it is reached from.
    - **Serials and Acquisitions are two hubs** (decision D4), and neither uses the desk's orange. The four colors of item 8 stay the only ones: orange for the desk, teal for technical services, blue for the public, slate for management.
    - **Names.** The interface says Patrons where the draft said Users, Catalog where it said Cataloging, and Repository in the singular; the pt-BR names are those of the table. Shortcut letters do not follow a renaming: Patrons keeps `Alt+U`.
    - **Permission.** A hub is shown to an account that may use at least one of its screens, and is absent for the others. A hub whose module is not connected in the installation is absent too (item 16).
    - **Home and menu.** The home shows the ten hubs on the right (item 11), and each opens its hub page. The menu lists the ten hubs and does not repeat their screens.
    - **System map and "Go to" as built (`W1-5c`).** The system map is `/equipe/mapa`, a screen of the home: the home's own screens, then the ten hubs in order, each a section whose heading links to the hub's page, listing what that hub's page lists (screens with no parameter that answer alone) and only what the account may open; a hub with nothing left is absent. A line above the sections states how many screens the map shows. Its field (initial focus) filters by `q`: each typed word must start a word of the screen's name, in the interface language, or one of its search words, which the registry declares per screen in both languages (`words`), without regard to case or accents; "feriado" finds the library calendar, "multa" the circulation rules and the institutional choices. A filter that leaves exactly one screen opens it; one that leaves none says so with the words typed and keeps the field. The bar's "Go to" scope (`escopo=ir`, after the operations) sends its text to the map, so `Enter` with a precise word opens the screen and `Enter` with the field empty opens the whole map. The scope has no `Alt` letter until the check below; the registry allows a scope without one, and the keyboard help lists only the letters that work. Recent and pinned screens in the empty field, and a choice found by its words, wait for the items that bring them (`W2-10` and the choice registry's own search).
    - **System map and "Go to."** "Show all" opens the system map: the ten hubs with every screen the account may open, drawn from the registry, with a filter field. The bar's "Go to" scope searches the same registry by name, description, and search words. `Alt+M` focuses the bar in that scope, and `Enter` with the field empty opens the system map; `Alt+H` goes to the hub page of the current screen. Both letters are fixed only after the check against browsers and screen readers that is part of the acceptance of `W1-5c`, following the keyboard grammar of the [interaction patterns](specs/interface/interaction-patterns.md).
    - **In force.** Item `W1-5c` of the evolution roadmap puts the ten hubs in the interface, after the registry (`W1-5a`) and the hub pages (`W1-5b`, which adds their anatomy to this section). The registry's `hubs` list draws both the home and the menu: each hub is shown with its icon and tone to whoever may open its page, and the menu's former "Available screens" list is gone, since every one of its screens is on its hub's page. "Show all", the system map and "Go to" are in place since the last part of `W1-5c` (next bullet).

19. **Hub pages (W1-5b).** Each hub of item 18 has a page with the same anatomy, drawn from the registry (item 5) and not written by hand. The registry lists the hubs, each with the address of its page, its name, and its tone; the page is a screen of kind `hub` of its own hub, and `check-entries` refuses a hub without exactly one. Administration's page stays at `/equipe/admin` (item 17); the others are at `/equipe/modulo/{hub}`, with the hub's pt-BR name in the address (`circulacao`, `leitores`, `catalogo`, `autoridades`, `repositorio`, `periodicos`, `aquisicoes`, `relatorios`, `portal`).
    - **Sections, in this order.** "Do now": the hub's operations, each with its scope letter when a scope of the bar leads to it. "Lists": its worklists. "Records". "Print". "Records and policy": its shared records and policies, then a link to Administration, their home, on every hub page but Administration's. A section shows the screens of the hub whose address has no parameter and whose access test passes for the operator, in registry order; a section with none is absent, never shown empty. A screen with a parameter (one record) is reached from a screen the page lists, and so is a screen that answers nothing useful alone, such as the print of a selection: the registry names, under `from`, the screen that sends it what it needs.
    - **Pending.** After "Do now", a "Pending" section has one line per work list of the hub with work waiting: the count in a sentence ("12 titles with holds to pull") that opens the list. The registry declares each line under `pending`: the work list (a screen of kind `worklist` that the page lists), the line's text, and the count that gives its size. The line takes the list's hub and access test, so it shows only to staff who may open the list. Each count is read through the reading port of the domain that owns the list (doc 05, section 6, rule 1) and reads the rows the list reads as it opens, with no filter chosen (every branch; for holds to pull, the list's opening days), so the count and the list agree. A count names no patron (item 14). A count of zero is not shown, a section with no line is absent, and a count that cannot be read leaves its line out: the page opens without it and never shows a zero it did not read. The counts of a hub are read at the same time. Those of Authorities compare every heading of the catalog, so each is kept in memory until a command that may change it, as its list is (`docs/performance/w1-5b-authority-lists.md`). Lines today: holds to pull, loans overdue, holds waiting for pickup, and notices to print in Circulation; registrations from the public catalog and requests to change details in Patrons (two lines, one list); subscriptions ending within 30 days or already ended in Serials (the home's count, opening the worklist with that period filled in, since the worklist opens empty until a date is chosen); purchase suggestions on the pending tab and late order lines in Acquisitions; the operator's own patron registration batches to review in Patrons; the operator's own authority batches to review, the groups of authorities with the same identifier (opening the duplicates list in that view), the headings without an authority record in a library that keeps such records, the headings that repeat a form of one record and wait to be linked to it, and the authorities no Work names in Authorities; for staff who may merge records, the groups of records that share a number in Catalog ([record-merge.md](specs/catalog/record-merge.md), item 51); for who catalogs, the incomplete records (the staff search with that filter on) and the titles received that wait for cataloging, both in Catalog ([quality rules](specs/catalog/quality-rules.md), items 23 to 29); and, for staff who may see every operator's batches, the batches staged by every operator in Catalog. Some counts stay off the page, each for a reason: transfers to receive are listed per receiving branch, so their count waits for the active branch of `W2-02`; serial issues to claim are listed per vendor, so their count waits like the transfers; and the groups of duplicate authorities found by their headings are suggestions to look at, not work that is waiting.
    - **Recent.** After "Pending", a "Recent" section lists the records of the hub that this account changed last, at most five, the latest first, each with when: read from the account's own commands in the audit trail (at most its latest thousand), through the trail's reading port, so the page keeps no list of its own. A record leads to its own page, or to its History when its page is a list, and only for an operator who may open it; a record that no longer exists is left out. The records are those with a History page (`docs/specs/catalog/history.md`, section 8) in their hub: authorities in Authorities, subscriptions in Serials, vendors, baskets, order lines, invoices, funds and budgets in Acquisitions, patron categories in Patrons, staff accounts and profiles, branches, policies, the circulation rules and the settings in Administration, and Items in Circulation, by barcode and title, leading to the Item's page. A patron is never named: the patrons the account served make one line, "Desk service", with no link (§18). The catalog's descriptions (Hub, Work, Instance) have their History in the catalog block and no record page to lead to, so Catalog, Repository, Reports and Portal have no "Recent" section yet. The audit trail records what an account changed, not every page it opened: a screen only read leaves no line.
    - **Other hubs.** Under the sections, a line of links to the other hubs the operator may use, so every hub page is one step from every other.
    - **Permission.** The page answers an operator who may use at least one screen of the hub (item 18), and is the refusal page of item 16 for the others.
    - **Reached from the home.** Each hub of the home and of the menu leads to its page (item 18, since `W1-5c`; before it the nine modules of the draft led to the nearest page).

20. **Each account's own navigation (W2-10).** On top of the hubs, which stay the same for everyone, each staff account may pin up to eight screens, give some of them a letter, and order the ten hubs ([personal navigation](specs/interface/personal-navigation.md)). The pinned screens come first on the home, in the menu, in the keyboard help, and on the system map; the hubs follow the account's order on the home and in the menu. The letters are the ones the registry lists under `personal_shortcuts`, which `check-entries` keeps apart from the scopes' letters, the header's keys, and the browsers' menus. "Customize", beside "Show all" on the home, and the user menu open the page.

## 23. OPAC home page

Starts from OPAC draft v2 (Paulo, 2026-11-20) with three changes he requested: a narrower carousel, a staff-style noticeboard on the left, and shortcuts between the two interfaces.

1. **OPAC header.** Same two rows as the staff header. The first has the mark, label "Online Catalog · OPAC," an icon leading to staff (`/equipe`), and theme button. The second has search: the active scope marker, field, advanced search filter (enabled with the OPAC panel of task 9.10b), search button, and the scope buttons of §22 with two scopes, Catalog (`escopo=acervo`, the default) and Repository (`escopo=repositorios`, only when the repository is enabled). Both scopes submit to `/search`. The OPAC draws no other search box: the repository's separate search page was removed in task 9.11 ([deposit](specs/repository/deposit.md), stage 5). Search works on all OPAC pages and on the staff login screen.
2. **Shortcut back.** The staff header gains an icon leading to OPAC (`/`) before the theme button.
3. **Three columns.** Noticeboard on the left with a yellow welcome note in the staff note's style. The "Recently cataloged" box is centered, with a maximum width of 820 px. "Patron account" is on the right. On medium screens the carousel spans the entire first row. On phones the three parts stack in that order.
4. **Recently cataloged.** Show the 12 newest Instances visible in OPAC, newest to oldest. Each appears as a book card with call number, title, first contributor, and date, linking to `/record/{id}`. Use the call number from the first item that has one. With no item, use the Work's classification. The data comes from one query (`CatalogReader::recent_instances`) without patron data. If the read fails, the page opens with an empty box because search still works.
5. **Scrolling.** Without scripts, the strip scrolls horizontally. The `elzevir-opac.js` script shows "previous" and "next" buttons that move one screen at a time.
6. **Patron account.** A placeholder for now. Fields and button are disabled with a notice that patron sign-in comes later (task 3.10). Sign-in uses the card number exclusively.
7. **Noticeboard.** Notices are stored on the server ([noticeboard](specs/interface/noticeboard.md)). OPAC shows public notices only, with a fixed welcome note when there are none.

## 24. Zoom: compact and full modes

Paulo's proposal, 2026-11-20. Loans appear as cards to the left of the patron record, linked by connecting lines. Clicking a card crosses into the catalog with animation. Patrons and bibliographic records have a compact and full mode, toggled by a Zoom button or `Alt+Z`. This section supplements §18.3 and §20 item 2 and overrides conflicts with them.

### 24.1 Two modes, one button

1. **Compact mode.** For scanning many records: identification, status, and desk actions only.
2. **Full mode.** Shows all the details of the patron record and library use, or the bibliographic record.
3. **Zoom button.** At the right of the screen bar: magnifier icon with "+" in compact mode and "−" in full mode, with the tooltip "Show full view (Alt+Z)" or "Show compact view (Alt+Z)" and `aria-pressed`.
4. **`Alt+Z` shortcut.** Same as the button. It also works inside text fields because it uses `Alt`, like scopes (§22 item 6). `Alt+Z` was unreserved.
5. **Where it applies.** Patron record (`/equipe/leitores/{id}`), patron list (`/equipe/leitores?q=`), and catalog listing (`/equipe/acervo`). Each of the three screens has its own mode.
6. **Initial mode.** Lists open in compact. The patron record opens in full because someone opening a record wants to serve that patron.
7. **Store the mode in this browser only**, per screen in a dedicated cookie (`elzevir_zoom_patron` for the patron record, path `/equipe`). It is a visual convenience:
   - the server reads the cookie only to open the page in the correct mode without flashing the other. Unknown values use initial mode;
   - the HTML has everything in both modes. Mode is only the container's `data-zoom` attribute;
   - changing mode requires no server request or URL change. The script changes the attribute and rewrites the cookie.
8. **Without JavaScript.** Each screen stays in initial mode, and every record links to its details.
9. **Both modes retain functionality.** Identification, status, circulation actions, and the path to details are available in both. Compact turns actions into icon-only buttons with a tooltip and accessible name. Anything hidden in compact is one `Alt+Z` or click away.

### 24.2 Patron record

1. **Layout.** Loan cards on the left, connecting lines in the middle, record on the right (§18.3). The record keeps the patron blue (§22 item 8) and the lines keep circulation orange.
2. **Same header in both modes.** It shows:
   - a circle with the patron's initials;
   - name;
   - category, card, and branch labels;
   - status labels, each with icon and text in addition to color: "in good standing," "N overdue," "suspended until DD/MM," "owes R$ X," and "expired registration";
   - compact buttons with tooltips: Edit, Hold, Receipt, Quick Receipt, and Zoom.
3. **Same checkout box in both modes.** Just below the header: focused barcode field, "Check out" button, and desk branch. Refusals appear there.
4. **Compact.** Header and checkout box plus a row of counts serving as links:
   - holds, leading to the holds section;
   - fines and payments, leading to the account section;
   - enrollment expiry.

   Following one of these links switches to full and scrolls to the section. The suspension shows the "Lift" button as it does today.
5. **Full.** Compact plus three data columns (one column on narrow screens, where the tools of the record wrap and a table wider than the screen scrolls inside its own box, so the page never scrolls sideways):
   - **Contact:** email, mobile number, address, and birth date;
   - **Library use:** enrolled on, valid until, and reading history (kept or not by patron choice);
   - **Identification:** card, masked CPF (`***.482.917-**`), and staff note. "Show ID number" reveals the full CPF on explicit action and logs the access in `audit_log` (§18.4).

   Below are the existing sections: holds (with "Hold" and "Cancel"), and fines and payments (with "Pay" and "Write off").
6. **Only fields stored by the model.** Koha flags that Elzevir lacks (protected patron, questionable address, lost card) do not appear. If added to the model, they go into Identification. No reading profile field (§18.4).
7. **Three zones (roadmap item `W2-03`).** The record reads top to bottom in three zones: who the patron is and how they stand (the header and the **situation**, one list of everything that stops or conditions a checkout, a renewal or a hold, each line with "Why?" and its action); operate (the checkout box and its results); and everything else (counts, data columns, and the rare and irreversible actions last). The situation is calculated by the operations' own checks, so it never disagrees with them ([patrons](specs/circulation/patrons.md), items 37 to 46). It replaces the separate notices of item 3 and of the suspension in item 4.

8. **Sections of the third zone (roadmap item `W2-04`).** "Everything else" is a strip of sections that open inside the record, without a page of their own: **Loans** (the list to mark and renew, below), **Holds**, **Account**, **Notices** (the latest notices sent, alert requests, and routing lists), **History** (the links to the trails and the earlier messages, `W2-24`), and **Registration** (the data columns of item 5, then enrolment, card and merge). They replace the row of counts of item 4 and the stacked sections of item 5: the strip carries the counts, and one section shows at a time.
   - **A section with nothing to show or do is left out**, not shown empty. Loans needs a loan. Holds stays for who may place one; History and Registration are always there. Registration is open by default.
   - **Each section has an address**, `?secao=emprestimos`, `reservas`, `conta`, `avisos`, `historico` or `cadastro`. Without scripts it is a link; with them the section opens in place, the address follows, and Back returns to the section before. An address with a section the record lacks opens the record as usual.
   - **Compact and full.** The strip shows in both. The sections show in full only, so choosing one, or arriving by its address, opens the full view.
   - **After an action** of a section, the answer opens that section, with its result in the operate zone.
   - **Loans** lists every open loan in the order of the cards (§24.3), one line each: a box to mark it, title and barcode, due date with its urgency, renewals left with the moment it renews from while it is too soon ([renewal](specs/circulation/renewal.md), item 20), "Renew" and "Return". Below, "Renew marked" and "Renew all" act on several at once ([renewal](specs/circulation/renewal.md), items 16 to 19). The cards and their lines stay on the left in both modes.
9. **Keys of the record.** The focus lives in the barcode field, so the record's keys are ones that a barcode reader does not send and that type nothing: `Ctrl+←` and `Ctrl+→` for the previous and next section (from an empty field; with text in it they move by word), `Ctrl+↑` and `Ctrl+↓` to choose a loan in the Loans section, which they open, `Ctrl+Space` to mark or unmark the chosen loan, `F4` to renew the marked loans, or without marks the chosen one, or without either all of them, `F7` for the date in "Return by another date", from which `Enter` goes back to the barcode field ([checkout](specs/circulation/checkout.md), items 33 to 37), `F2` to edit the patron, `F8` for the checkout slip, and `F9` for the amount to pay, in the Account section, when something is owed. The focus stays in the barcode field when the section changes, and a quiet status names the section, or the chosen loan and whether it is marked. A second `F4` before the answer does nothing, so a loan is not renewed twice by a repeated press. Each control shows its key, and the keyboard help lists the keys on this screen only, each for who may use it. They are **provisional until the validation session `T-N4-2`**.
10. **Lent in this service (roadmap item `W2-34`).** The operate zone ends with the list of what the service in progress lent, while there is any, each line with “Undo checkout” ([checkout](specs/circulation/checkout.md), items 38 to 45). It shows in both modes. Undoing asks for a reason in the same place and shape as a desk exception, and the barcode field has the focus again after it.

### 24.3 Loan cards and connecting lines

1. **One card per open loan.** Overdue first, then earliest due first within each group.
2. **Urgency comes from the server.** One application-layer function decides it, outside the template:
   - **overdue:** the due date has passed;
   - **due soon:** due today or in the next 2 calendar days;
   - **on time:** the remainder.

   Urgency determines the date label color: red, orange, or green, each with an icon and text.
3. **Compact.** One-line title (the rest becomes "…", with the full title in a tooltip), inventory number, and due date. "Renew" and "Check in" are icon-only buttons with tooltips.
4. **Full.** Also shows call number, item branch, and remaining renewals, with "Renew" and "Check in" text buttons.
5. **Connecting lines.** A curve connects each card to the record port at header height:
   - the line shows the loan's state, which the card always says in words too: a color alone informs nobody (roadmap item `W2-04`):

     | State | Line | On the card |
     |---|---|---|
     | On time | continuous, circulation orange | due date |
     | Due soon | continuous, amber | "Due today", "Due tomorrow" or "Due soon", with the date |
     | Overdue | continuous, red, thicker | "Overdue" with the date, and the whole days overdue |
     | Held for another patron | dashed | "Held for another patron: not renewed" (never who) |
     | Renewed automatically | with a knot in the middle | the automatic renewal, and why the last one failed |
     | On-site loan | dotted | "On site: due today, not renewed" |

     A held or on-site line keeps the color of its due date. Whether a loan is held is what the renewal itself would answer ([renewal](specs/circulation/renewal.md), item 2);
   - dots at the ends in the label's color;
   - decorative (`aria-hidden`), with text status on the card.

   The script draws the lines as in the catalog (§2) and redraws on mode change, screen resize, or addition/removal of a loan. A new loan animates its line (§18.3 item 3).
6. **Many loans.** The column shows the 12 most urgent loans as cards, and the one just lent wherever it falls, and then one "N more loans" card with a single line. It opens the Loans section (§24.2, item 8), which lists them all.
7. **Phone** (width below 720 px): stack cards below the record without connecting lines.

### 24.4 Crossing to the catalog

1. **The link.** Card title links to `GET /equipe/acervo?q={tombo}`. Under the single-field rule (§20 item 1), a known inventory number opens that item's grid. The URL carries only the inventory number.
2. **The boundary stays on the server.** The catalog has no knowledge of where the operator came from:
   - no parameter, cookie, or state sent to the browser carries the patron;
   - the server ignores `Referer`;
   - the page is the same as for someone arriving through search, apart from the "Back to the service" button of item 5, which carries nothing of the patron.

   The one state about the patron being served that the server keeps is the **service pointer** of item 5 (Paulo, 2026-12-19, decision F-05 of the v7.5 audit). It replaces the earlier rule that no state of the service lives on the server, and it never reaches the catalog's HTML.
3. **Outbound animation.** A browser page transition (cross-document View Transitions, `@view-transition { navigation: auto; }`):
   - card and item row in the grid have the same transition name, `item-{id do exemplar}`, so the card slides into the row;
   - the rest of the screen slides right because the catalog is on the left side of the boundary (§18).

   The transition name uses the item ID already in the catalog HTML. A browser without this feature navigates normally. Only the staff pages opt in, through a stylesheet of their own, and only the crossing animates: the OPAC changes pages without animation.
4. **Return.** Use browser Back or the → arrow from the item on loan (§18.2 item 5). The arrow reopens the patron record through the server and records the access in `audit_log`. The animation runs in reverse.
5. **Service in progress (roadmap item `W2-05`).** An operator who leaves the patron record to look at the catalog returns to the same patron with one gesture, without depending on the browser's Back, which a second search in between defeats.
   - **One pointer per session, kept on the server.** Opening a patron record makes that patron the session's service in progress; opening another patron's record replaces it. The pointer belongs to the staff session, not to the account: two browsers of the same account do not share it.
   - **The browser learns only that there is one.** While a service is in progress the header shows a "Back to the service" button, beside the active branch (§22 item 2). The button and the page carry no name, card number, ID number, or patron identifier; the return route finds the patron through the session.
   - **It ends.** "End service" on the patron record (or `Esc` twice there), signing out, the end of the session, and a time without activity that the library chooses in its privacy policy each delete the pointer; the button then goes away. Ending leaves nothing behind: the next page contains nothing of that patron.
   - **Permission and audit.** The button exists only for an account with circulation or patron permission. The return route applies the patron record's own permission and records the opening in `audit_log`, as any opening of the record does.
   - **`Alt+U`.** With a service in progress, `Alt+U` returns to the patron record; without one, it focuses the bar in the Patrons scope (§22 item 6).
   - **Checkout from the catalog** (§18.2) may lend to the patron being served, after an explicit confirmation ("Lend to the patron being served?"). The confirmation shows the name in a fragment the server answers at that moment, through the patron side's route, outside the catalog's HTML.
   - **Five privacy conditions.** Each is an acceptance criterion of `W2-05`, with its own test:
     1. With a service in progress, the HTML of every catalog page contains no name, ID number, card number, or identifier of the patron (the boundary probe, extended).
     2. `Alt+U` with a service in progress returns to the patron record; without one, it focuses the bar in the Patrons scope.
     3. After the time without activity, the button is gone and `Alt+U` behaves as without a service (tested with an injected clock).
     4. Each return records an opening of the patron record in `audit_log`, with the account and the instant.
     5. Two browsers of the same account do not share the pointer.
   - **What counts as opening.** Every answer that shows the record makes that patron the one being served, just as it logs an opening. Passing the mouse over a link to a record does neither: the pages do not fetch those links ahead.
   - **The end, in detail.** The button "End service" stands above the record and leads to the patron search, ready for the next card, which says that the service ended. The first `Esc` with nothing open says "Press Esc again to end the service"; any other key or a click takes it back. While a field of the record has something typed and not saved, neither the button nor `Esc` ends the service: the page says so and puts the focus in that field. When the pointer is gone (the time went by, or the patron was anonymized or merged), a button still on an open page leads to the patron search, which says that no service is in progress.
   - **On the record itself** the header has no button and `Alt+U` keeps focusing the bar in the Patrons scope, since there is nowhere to go back to.
   - **In force** since item `W2-05`, PR 1. The time without any request of the session is the library's choice since PR 4: 5, 10, 15, 30 or 60 minutes, **15** until it chooses ([policy choices](specs/operations/policy-choices.md), item 32).
   - **Checkout from the catalog, in detail** (`W2-05`, PR 2). With a service in progress, the checkout box of an available Item (§18.2) has "Lend to the patron being served" under the card number. It asks the patron side's route, which answers inside the box with the name and the card number: "Lend to …?", "Lend" with the focus, and "Cancel". That answer is an opening of the record and is logged as one. Confirming sends the card number that was shown, so the checkout goes to the patron the operator read, even if another tab changed the service meanwhile, under the same rules and refusals as a typed card number. Closing the box, by "Cancel" or `Esc`, takes the name out of the page. The answer to the checkout is the pill, which shows the due date and no patron.
   - **The next card changes the service** (`W2-05`, PR 3). A code read in the checkout field of the record that no Item has, and that is exactly another patron's card number, ends this service and opens that patron's record, with the line "Previous service ended.", ready for their first Item. An Item always comes first when both have the same code. The card of the patron being served, read once more, says so and changes nothing. Only the plain reading does this: a confirmation or an exception keeps the code it was asked about.

### 24.5 Catalog

1. **Compact** is the current family row (§20 item 2), unchanged.
2. **Full** opens all families on the page with blocks and lines (§2), read-only.
   - 80/20 focus and editing (§3, §4) remain per family. Click or press `Enter` on a block to focus its family, and `Esc` returns to the mode the screen was in.
   - Page size stays the same (§11).
   - Draw lines only for families visible on screen.
3. **Both modes retain:** batch checkbox, availability indicator, item grid, "Check out" on an available pill (§18.2), and export.

### 24.6 Patron list

1. **Compact.** One row per patron with column headers: initials, name (link to record), card, category, branch, loan count, hold count, debt, status labels, and expiry. Labels are the same as in the record (§24.2 item 2) and calculated by the same function. Phones show name, card, and status.
2. **Full.** One wide card per patron in a single column, with the record header (initials, name, card/category/branch labels, status, "Open record" link) and a data strip: loans, next due date, holds (and number waiting for pickup), debt, enrolled on, enrolled until, and reading history.
3. **Dedicated Zoom.** Store mode in `elzevir_zoom_patrons`. The list opens in compact mode.
4. **Personal data only in the patron record.** The list in either mode hides contacts, address, CPF, and titles on loan. Showing them would expose personal data for many patrons at once without the access entry the record writes to `audit_log`.

### 24.7 Animation and accessibility

1. **Change mode.** Use the page's own transition (`document.startViewTransition`) when supported, or a CSS transition of height and opacity lasting 200 to 250 ms. The connecting lines follow and redraw at the end.
2. **Reduced motion.** With `prefers-reduced-motion: reduce`, mode changes instantly and crossing does not slide.
3. **Keyboard.** Focus stays on the same element after switching. The Zoom button announces the mode ("Full mode" or "Compact mode") through `aria-pressed` and a quiet `aria-live` region.
4. **Text.** All through Fluent, English first then pt-BR, including tooltips and shortcut.
5. **Code.** All scripts live in local files. The security policy (`default-src 'self'`) stays the same.

### 24.8 Out of scope for this stage

- Zoom in OPAC.
- Dragging loan cards.
- Choosing the initial mode in `elzevir.toml`.

With automatic selection enabled, show the resolved profile for each draft row in the call number preview. Selecting a named profile overrides automatic selection for that preview.

Generated call numbers show advisory conflicts per draft row. Keep the row editable and offer the same apply and cancel actions even when sharing a number is intentional.

In the call number preview, keep optional filing adjustments collapsed. Show the chosen entry separately from the table row. Changing an adjustment cancels the pending preview. Only the resulting call number enters the Item draft.

For an XLSX author table, let administrators choose the sheet by position
and confirm its name in the result. Explain numeric formatting loss and
formula refusal. Cancel clears the comparison without installing anything.
