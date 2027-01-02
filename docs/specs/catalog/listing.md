# Staff listing (v0)

> Status: v1. Task 2.3. The compact list and focus (items 27 through 32), record export (items 33 through 36), and 80/20 focus (items 37 through 41) belong to task 2.4, parts 1 through 3. Previously: v0, task 2.3 (part 1: reading families; part 2: staff screen and search). Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §2, §8, and §11 and the [bibliographic model](bibliographic-model.md). The measurement with 1 million records (part 3) comes later.

## 1. Behavior

### Families

1. The listing shows **families**. A family is a Hub with all its Works or a Work outside any Hub. A Work in a Hub appears only within the Hub's family.
2. Each family includes:
   - the Hub title, when it is a Hub;
   - each Work by ID, with preferred title, primary contributor (main entry, or first contributor if absent), classification, languages, and subjects;
   - the Instances of each Work by ID, with record version, title, edition, publisher, date, first ISBN, and category;
   - the Items of each Instance.
3. The row shows up to 3 subjects per Work and counts the rest ("+N"); the listing still reads every subject and every contributor of the Work, since the open family gives each its authority block (item 45j). The listing reads up to 12 item badges per Instance (available first, then by inventory number) and counts the rest: the canvas shows all 12 with "+N items", the compact card the first 3 with "(+N)" for the others. The canvas shows every Instance of each Work. Each Instance also counts its items by indicator (item 23a).
4. Badge: branch, location, call number, and accession number, with the desk indicator. Order: available first, then by accession number, with ties kept in creation order.

### Desk indicator

5. Each item's indicator comes from `ItemView::signal`, never from the screen. The status numbers give the base (`ItemStatus::signal`):
   - **withdrawn** (red, box with a cross): `withdrawn` differs from 0;
   - otherwise, **lost or damaged** (red, struck circle): `lost` or `damaged` differs from 0;
   - otherwise, **not for loan** (gray, padlock): `not_for_loan` or `restricted` differs from 0;
   - otherwise, **available** (green, filled dot).
6. Loans and movements come on top of the base, in this order:
   - **on loan** (yellow, clock) wins over everything, because the loan keeps the status the Item went out with;
   - withdrawn, lost, and damaged come next: such an Item is not offered even when a hold or transfer still names it;
   - **on hold** (blue, bookmark): a hold waiting for its patron on the hold shelf (`holds.found = 'W'`) names the Item;
   - **in transit** (cyan, two arrows): the Item has an open transfer (`transfers.arrived_at IS NULL`). A waiting hold wins over a transfer, as in `Movement`;
   - then not for loan and available.

   A local-use Item on the hold shelf or in transit says where it is, rather than "not for loan." A record-level hold not yet set aside does not change any Item. Koha: `C4::Reserves::GetReserveStatus` (`Waiting`) and `Koha::Item::get_transfer` decide the same states for the staff detail page.

6a. **A due date that cannot be read.** The row, the record and the OPAC open all the same. The Item is **on loan**, and where the day would be the staff reads "Due (unreadable date)"; the OPAC and the API say that it is on loan, with no day. Nothing is guessed. A record with such a loan used to answer "catalog unavailable", with every other record of the page.

### Order and pages

7. Families are sorted by the **sort key** of the Hub or Work title: lowercase, without accents or punctuation, and with single spaces. This keeps "Ética," "ética," and "[Ética]" together. The initial article does not count ([title-order.md](title-order.md)): "O cortiço" stands under C.
8. Sort key ties put Hubs before Works, then sort by ID. The ordering is total, so a page can start after any family.
9. Pagination uses a **cursor** (key and family), with 30 families per page and no `OFFSET`. The page reads one extra family to find out whether there is a next page, without counting the total.
10. The key is stored in `works.sort_key` and `hubs.sort_key` (migration 8, with partial indexes by key and ID). It is recalculated when creating a Hub, adding a record, replacing the description, or editing the title or the languages of the Work. Older databases are backfilled by the migration, and again by migration 243, which adds the count of characters that do not sort (`nonsort`).
11. Each page is read in a fixed number of queries to the read pool: one for families and one for each part (Hub titles, Works, languages, subjects, Instances, and Items), regardless of page size.

### Search on the same screen

12. Search filters the same list. With text, families come from the Instances found by the index (text, ISBN, DDC, call number, barcode, and accession number searches, as in the OPAC). Without text, it lists by title.
13. Results are grouped by family (the Hub when the Work has one, otherwise the Work), and families appear in order of their best result. Within a family, matched Instances appear first in their Work and are highlighted.
14. The search page reads 60 results and stops before the result that would open the 31st family. The next page starts at that result (`from`), so no result is skipped. A family with results across two pages appears on both.
15. Search uses at most 256 characters. `from` above 10,000 is read as 10,000.

### Screen

16. `GET /equipe/acervo` requires a staff session. The staff home page links to it.
17. Parameters: `q` (search), `after` (listing cursor), and `from` (first search result). A malformed cursor or one longer than 2,048 characters is read as the first page.
18. The last row of a page loads the next one with HTMX when it becomes visible (`hx-trigger="intersect once"`), and the server returns only the rows. Without JavaScript, the same row is a link to the next page.
19. The search form replaces the entire list with HTMX and changes the URL. Without JavaScript, it is a regular GET.
20. Each indicator has its own icon shape (items 5 and 6) besides its color, so color is never the only cue. The badge does not repeat the indicator as visible text: it is spoken to screen readers ("Lost or damaged:" in a visually hidden span) and shown as the badge's tooltip. Offscreen rows are not rendered (`content-visibility: auto`).
21. The screen follows the v9 sketch: a fixed bar with search and column buttons and a dotted background. Each family is a grid with five tracks (Authorities, Hub, Work, Instance, Items), each with its own heading. The Hub track disappears when the family has no Hub. Instance and Items share rows (`subgrid`), so items sit beside their Instance.
21a. The "Authorities" and "Hub" buttons hide and show those columns across all families (`aria-pressed`). The choice is per user and stays in the browser (`localStorage`). Without JavaScript, the buttons are hidden and all columns stay visible. Hiding a column also hides its connectors.
22. Each block is a card with a badge and color for its type ("Agent," "Work • por," "Instance • 2nd ed.") and labeled fields: authorized name on Agent; uniform title on Hub; work title, agents, classification, and subjects on Work; cover, title, imprint, ISBN, and material on Instance. An Instance found by search has a highlighted outline. The Authorities column is read-only for now and shows each Work's primary contributor, once per family. The cover is still a colored placeholder with title and ISBN (real covers: §6.4).
23. Items are strips stacked next to their Instance, one per item, with a background and border in the indicator's color. Each strip starts with the Instance's material type icon (book, serial, map, score, sound, video, digital, visual material, mixed), in the indicator's color, followed by its name in full, so the bar has no legend. Icons come from `/static/elzevir-icons.svg`. A final "+N items — view all" item leads to the record.
23a. Above its strips, each Instance with items shows a **summary**: the total ("4 items") and, for each indicator that at least one of its items shows, the count with the indicator's icon and color ("2 available, 1 on loan, 1 on hold"), in the order of items 5 and 6 (`ShelfSignal::ALL`). The counts cover every item of the Instance, including the ones the strips leave out, and come from the pure function `listing::tally` in the app layer. The summary is hidden while the Instance column is a glance or a strip (item 38) and while the item grid is open.
23b. **An account may see only the Items of the branch where its session is** (evolution roadmap item `W4-08`). No title is left out: each Instance counts and shows the Items of that branch, and says how many it has in the others ("+3 in other branches"), also where the branch has none ("None in your branch"). The canvas links that to the record, which always shows every Item. A search, its facets, its total and its order do not change. **A barcode or an ISBN that is read shows every Item**, so the Item in the hand is always there. What is done to a selection of families (labels, changes of Items) still takes them whole. The switch is a button over the listing, in a library with more than one branch. It keeps the choice in the account ([account preferences](../interface/account-preferences.md), item 31), so it holds at the next search and on another computer, and it goes back to the same page. An account with no branch to work at sees every Item. Koha's `FilterSearchResultsByLoggedInBranch` offers the same switch, off at first and kept by the browser. Here every library with more than one branch has the switch, and what comes from Koha is whether accounts start with it on: a library that turned the preference on there did it to look at its own shelves first.
24. Each card and strip declares its parents (`data-node`, `data-parent` with space-separated parents) and the label for each connection in the same order and separated by `|`, written by the server from Fluent ("written by," "work," "edition," "items"). The `elzevir-catalog.js` module draws a Bézier curve from each parent's right edge to each child in an overlaid `<svg>` that does not intercept clicks. The curve is dashed and purple for authority parents, solid elsewhere. A connector never goes behind a block. Between adjacent columns it stays in the gap, and when it skips a column (authority directly to Work, skipping Hub), it crosses that column through an open band above, between, or below blocks, closest to the destination. The label appears once per parent over a background, in the middle of the curve or in the section that crosses the column, when space permits. Curves are redrawn by `ResizeObserver` and for rows HTMX adds, and all positions are read before any writes.
25. On narrow screens, columns stack, the heading disappears, and curves are not drawn. There is no inline `<script>` or `style` because CSP forbids it. The 80/20 focus and breadcrumb belong to task 2.4, authority creation and linking to 2.9, and covers (§6.4), "+ New" (2.6), and circulation states come later.

### Performance

26. Measured with `cargo bench -p elzevir --bench opac`, which builds 1 million records (repeating the staff export) and goes through the full router, with session and rendering. On a 4-core machine on 2026-11-14, with 2,000 pages each:
    - listing from cursors spread across the catalog: p50 1.56 ms, p95 2.41 ms, p99 2.85 ms;
    - search: p50 2.37 ms, p95 6.42 ms, p99 8.61 ms.

    The task criterion is p95 below 50 ms on the server. On 2026-11-19, with the facet strip, saved lists, and page selection already in place, browsing gave p95 18.4 ms and search 21.7 ms ([facets](facets.md), performance).

### Compact list and focus (task 2.4, part 1)

27. Each family appears as a **compact card** (UI spec §20 item 2, catalog review sketch of 2026-12-04), laid out as the sketch: **one card** with a blue border, the Work pane on the left (about 23 rem) and the Instances pane on the right, split by a vertical rule.
    - **Work pane:** a top line with the batch checkbox, the first Instance's material icon, badge "Work · languages" ("Hub" for a Hub) and, on the right, the whole call number of the first item that has one (the first Work's classification when no item has one); then the title (Hub or Work); the number of Works and Instances only for a Hub or a family with more than one Work; "Other title: …" with the first Work's first variant title (`bf:title` of class `VariantTitle`); a line "Form: … · Audience: … · Coverage: …" with the first Work's genres and forms (`bf:genreForm` labels, joined with " / "), intended audience (its own field, else the labels of its `bf:intendedAudience` statements) and geographic coverage (`bf:geographicCoverage`), each only when filled; its summary, clamped to three lines with the whole text in the tooltip; then agents and subjects as chips with the authorities' purple outline, as in the canvas (each once).
    - **Instances pane** (a faintly shaded background): the first 2 Instances of the family, each a row of three columns with a green border and a gold ring: the cover placeholder (with the ISBN); the Instance details ("Instance" badge with the material icon, title, edition; the responsibility statement (`bf:responsibilityStatement`); then "Imprint: place : publisher, date" and "Physical: …" with the physical description as ISBD writes it (extent, details, dimensions); then "ISBN: …" and "Carrier: content (carrier)"; then "Series: …" with the series statement; each only when its value exists); and the items column, with the summary of item 23a on top and the first 3 item badges below (item 3). Each badge shows the item's text, its due date and, at its right end, its barcode as "#barcode". After the third badge, a "(+N)" chip counts the Instance's other items. Below the last Instance, a "(+N)" counts the Instances not shown. Each "(+N)" has a tooltip and an accessible name ("4 more items"). With no items, the Instance says so.
    - The card does not repeat the availability count of the Instances. Inside `<summary>`, every part is a phrasing element laid out by CSS grid.
    - While the family is open (item 28), the card shrinks to its first line and title: the canvas below shows the rest. Up to 60 rem wide, the panes stack (the Work rule becomes a bottom rule) and each Instance puts its items under its details.
28. The card is the `<summary>` of a `<details>`, and the blocks with connectors (items 21 to 25) are its content. Opening the row **focuses the family**. Without JavaScript, the browser opens and closes it with a click, `Enter`, or space, and more than one may be open.
29. With the `elzevir-catalog.js` module, only one family is focused: opening one closes the previous one at once, so a key pressed right after acts on the one just opened. The URL keeps focus in the fragment (`#f-w40`, `#f-h3`, the same token as the cursor without the key), so reloading or sending the link reopens the family if it is on the page. The breadcrumb at the top shows "Catalog › family title" while a family is focused.
30. Keyboard outside text fields: `↑` and `↓` move between rows, `Enter` opens or closes, `Esc` closes the focused family and returns the cursor to its row, and `/` goes to search.
31. Connectors are drawn when the family opens and redrawn when it changes size. A closed family has none.
32. Search automatically opens the first family with a matched Instance.

### Exporting the record (task 2.4, part 2)

33. The Instance card has "Export," a menu (`<details>`, no JavaScript) with MARC21, MARCXML, UNIMARC, UNIMARC XML, BIBFRAME (Turtle and RDF/XML), and citation formats RIS, BibTeX, MODS, and Dublin Core (UI spec §20 item 11; [citation and interchange](citation-and-interchange.md)).
34. `GET /equipe/acervo/instancia/{id}/marc?format=marc21|marcxml|unimarc|unimarcxml` requires a staff session and returns the record as an attachment: `elzevir-{id}.mrc` (`application/marc`) or `elzevir-{id}.xml` (`application/marcxml+xml`), and for UNIMARC `elzevir-{id}-unimarc.mrc` or `.xml` ([UNIMARC](unimarc.md), item 16). Without `format`, it is MARC21. An unknown format gives 400 and an unknown Instance 404.
35. Records are exported by the same rule as batch export (`docs/specs/catalog/command-line.md`). An unedited record is exported with the stored bytes, and an edited record goes through `bibframe_to_marc` starting from its original. MARCXML is that same record written as a MARCXML document, as in Koha (`MARC::File::XML::record`).
36. A record that does not fit in ISO 2709 even with its long notes divided ([MARC writing](../marc/writing.md), item 8), or whose stored source is damaged, gets a page (422) that says why: which field or how long the record is, the limit, and the format of the same menu that takes the whole record. The four MARC links have no `download` attribute, so that the browser shows this page; a file still downloads, because the server sends it as an attachment.

### 80/20 focus within the family (task 2.4, part 3)

37. Within the open family, each card can receive focus (`tabindex="0"`) and declares its level (`data-level`: `auth`, `hub`, `work`, `instance`). Clicking a card, or pressing `Enter` with the cursor on it, **focuses the level**. Its column takes most of the width (about 80% of the column space), and the others stay visible and connected (UI spec §3). Clicking the same card again restores the normal split. `Enter` on a button or link inside the card presses that control, as anywhere else; it does not focus the level.
38. Other columns change shape according to distance. A **neighboring** column of the focused level becomes an 8.5 rem **glance**: the badge and first field of the card (title or name) in up to three lines, or the icon and indicator for items. **Distant** columns become 2.5 rem **strips** with a vertical badge and, for items, just the icon. With an Instance focused, items are always a glance because they belong to it. Clicking a glance or a strip focuses that column. Its links work only after it gets focus. Columns hidden by the buttons do not count. The gap between columns drops from 56 px to 40 px. The change is animated (`grid-template-columns`, 0.3 s, none with `prefers-reduced-motion`), and the connectors follow it. On narrow screens (up to 60 rem), the columns are already stacked, and focus does not change width.
39. When an Instance is focused, other Instances in the family and their items are dimmed (opacity 0.35) and `inert`, to prevent users from acting on the wrong item.
40. The breadcrumb adds the focused level ("Catalog › title › Work"). `←` and `→` move the cursor to the first card of the preceding or following column. `Esc` goes straight back to the overview: it closes the family and clears level focus (UI spec §3, "layered `Esc`").
41. Level focus lives only on the page. It does not change the URL, and reloading opens the family in its normal split.

### All fields of the focused block (task 2.4, part 3)

42. On focus, a Work or Instance card loads **all populated fields** of the record, read-only, through `GET /equipe/acervo/instancia/{id}/campos?level=work|instance` (HTML fragment, staff session only, a Work uses its first Instance). It loads once and stays on the card. The short listing fields other than the title disappear while the card is focused. For users who can catalog, the fragment is the edit form ([editing](editing.md), items 25 through 32).
43. Work: preferred title, content, contributions (name, agent type, role, and "main entry"), classification with scheme, subjects with type and thesaurus, languages, summary, audience, and related Works with relationship type. Instance: title, edition, place, publisher, date, extent, series, carrier, identifiers with type and qualifier, and notes by type (general, contents, local).
44. The Instance also shows the **items table**: status (same indicator as the badge), barcode, accession number, call number, library (with holding library when different), location, collection, item type, copy, and acquisition date. Price is left to acquisitions.
45. Empty fields are hidden. A value type unknown to this version (a code stored by another version) rejects the read with 503, as in the rest of the catalog. An unknown Instance returns 404 and an unknown `level` returns 400. Editing these fields in the same block is task 2.5.

### Block content in the overview (catalog review, part 4)

45a. Every Work and Instance block in an open family shows its **filled fields, read-only**, before any focus, so the canvas reads like the record. The block first renders the short listing fields (title, agents, classification, subjects; title, imprint, ISBN), which stay when JavaScript is off. When the block first comes into view, the page fetches `GET /equipe/acervo/instancia/{id}/resumo?level=work|instance` (HTML fragment, staff session only, a Work uses its first Instance) and replaces the short fields after the title with it. The title stays as rendered (the Instance title links to the record). It loads once per block, and the cords are redrawn after it arrives. Closed families fetch nothing.
45b. Fields follow the order a cataloger reads the record in, by ontology class. **Work:** preferred title; other titles (`bf:title` variant titles) and origin date (`bf:originDate`); related Works with their relationship; contributions (name, role, main entry); content (`bf:content`), intended audience and language; classification with scheme, and genre or form (`bf:genreForm`); geographic and temporal coverage (`bf:geographicCoverage`, `bf:temporalCoverage`); subjects; summary. **Instance:** title and responsibility statement (`bf:responsibilityStatement`); provision (place : publisher, date) and edition with copyright date (`bf:copyrightDate`); identifiers by type; media (`bf:media`), carrier (`bf:carrier`) and extent as ISBD writes it; illustrative and color content (`bf:illustrativeContent`, `bf:colorContent`) and acquisition terms (`bf:acquisitionTerms`); series statement; notes by type; table of contents (`bf:tableOfContents`, an Instance property in BIBFRAME 3.0.1, so it sits on the Instance block, not the Work).
45c. **Nothing filled is hidden** (ADR 0003): any other statement of the entity follows the ordered fields, in stored order, under its ontology label. Values of one property join with " · ". A concept shows its vocabulary label, a resource described in place its label (else its own statements), an outside IRI its known label (else its last path segment, such as `n-us`). The record's administrative metadata (`bf:adminMetadata`, shown by the History) and the dimensions (already in the physical description) are left out, and of the provision activities only production, distribution and manufacture are statements, since the publication has its own fields. Classification statements (edition, source) join the classification row. Links to other catalog entities are shown by the cords, not repeated as text. Empty fields are not shown.
45d. Layout: two short fields share a line; titles, contributions, subjects and identifiers take the full width, contributions and subjects as chips; summary, notes and table of contents take the full width, clamped to four lines with the whole text in the tooltip. Beside a focused column (glance) the block shows its first field only, as before (item 38). When a block takes the focus and its fields or form load (item 42), the overview fields other than the title hide.
45e. Errors as in item 45: an unknown `level` returns 400, an unknown Instance 404, an unreadable store 503; a failed fetch leaves the short fields and is retried the next time the family opens.

### Record toolbar, column headers and Edit (catalog review, part 3)

45f. An open family shows a **record toolbar** between its card and its blocks, as in the review sketch: a collapse button (closes the family, as `Esc` does), the family title and the BIBFRAME node it opens on (`bf:Hub/{id}` or `bf:Work/{id}` of the first Work), then the actions, each a button with an inline SVG icon and its label:
    - **Catalog with AI** and **Catalog card / References**: shown disabled with "coming soon" until their own parts land (the AI draft source and the printed catalog card), as the staff bar did for future entries. Under the [interaction specification](../../UI_BIBFRAME_INTERACTION_SPEC.md), §22 item 13, they leave the menu when item `W1-5c` of the evolution roadmap closes, and return when their parts land.
    - **Import** (cataloguers): a link to `/equipe/acervo/importar`.
    - **Export ▾**: MARC21 and MARCXML of every Instance of the family, through the batch export (`/equipe/acervo/lote/marc?format=…&head={head}`, [batch](batch.md) items 5 to 8). Each Instance keeps its own export menu for the other formats.
    - **+ List**: selects the family and moves the focus to the selection bar's list chooser, which adds it to a saved list ([batch](batch.md)).
    - **History** (cataloguers): the Work's history ([history](history.md)), read on first open, in a panel under the toolbar.
45g. **Column headers** carry the column's add action, in the column's colour with a dashed outline: "+ Authority" (unchanged), "+ Work" in the Work header ([record creation](record-creation.md), items 23 to 28), "+ Instance" in the Instance header (a new Instance, [record creation](record-creation.md) item 6), and "+ Item" in the Items header (an item grid). Each header action starts from the Instance in focus, else the first Instance of the Work in focus, else the family's first Instance: "+ Instance" and "+ Work" use that Instance's Work, and "+ Item" opens that Instance's grid. `N` follows the same rule. The Work card no longer carries "+ Instance".
45h. **Edit is separate from focus.** For cataloguers, each Authority, Hub, Work and Instance block has an "Edit" button (pencil icon) at the top right. Clicking the block, or `Enter`, focuses it and widens its column as before (items 37 to 41), showing the overview fields of items 45a to 45e; only "Edit" (or `F2` on the focused block) loads the edit form (items 42 to 45 and [editing](editing.md)). Readers without the cataloguing permission have no Edit button, and focusing a Work or Instance still loads its read-only fields and items table (items 42 to 45).
45i. Every toolbar and header control is keyboard reachable, has an accessible name, and never sits inside the `<summary>`, so it does not toggle the family. On narrow screens (up to 60 rem) the toolbar wraps and its buttons keep their labels.
45j. **One block per authority.** Every contributor and every subject of the family's Works has a block in the Authorities column (the main entry with a `written by` cord, other contributors with `contribution`, subjects with `about`; on the staff canvas each says its role instead, [list of cords](cord-list.md), items 15 and 16), and each appears once in the Authorities column of a family, whatever number of Works name it, and a cord leaves that one block for every Work, Hub or other block it is linked to. A Work created beside a stored Work ([record creation](record-creation.md), item 25) names the same authority when kind and heading match, so its family shows no second block.
45k. **Cords and labels.** A cord whose straight path would cross a block runs through a free lane in the skipped column. Its label (the relationship: `written by`, `about`, `work`, `edition`, `items`) is placed at the first spot along the cord, middle first, where it covers no block and no other label; with no such spot it is left out, since the cord beside it carries the same label. Cords from several authorities that meet a Work on one trunk share one label that names every kind of link on it, such as `written by · about`; on the staff canvas each authority's cord has its own label, its role ([list of cords](cord-list.md), item 16). Labels are drawn over the cords and under nothing.
45l. **Highlight and density.** Pointing at a block (or focusing it) lights its chain: the block, its ancestors and descendants, and the cords and labels between them; the rest fades. The highlight is instant: blocks, cords and family columns have no transition or hover motion. Blocks size their fields to their own width (container queries): a narrow block keeps its top line on one row (Edit shows its icon only) and its paired fields stack; an Instance block keeps its pill and Edit on the first line and its other actions (Edit items, + Like this, Export) on one line below, joined on one line once the block is wide. Pills truncate with an ellipsis instead of wrapping, and the Hub title uses a smaller size so it fits its column.

### What the other modules hold of a record (evolution item W3-08, S-BLK-09)

45m. An Instance block says, in **counts**, what the other modules hold of the record: "2 on loan" (its Items on loan), "3 holds" (every hold on the record or on one of its Items, those waiting at the desk included), its subscriptions ([history and alerts](../serials/history-and-alerts.md), item 9) and its order lines ([orders](../acquisitions/orders.md), item 24). A count of zero is not drawn.
45n. **The patron boundary holds.** The count of loans and holds is all the catalog reads of Circulation: no name, card number, date or place of pickup, for no account, whatever its permissions. Every staff account that sees the catalog sees both counts, since the state of each Item already shows there. The holds open the [queue of the title](../circulation/holds.md) (item 53 there) for the accounts that may see it; for the others the count is text. The link is not fetched ahead, because opening a queue is logged (item 59 there).
45o. The counts are read with the page, one indexed read per record on it, and never stored in the record: BIBFRAME describes, and the module that owns a transaction keeps it. When they cannot be read, the blocks draw without them.

### Full mode (pending from Phase 3, interface §24.5)

46. The listing has the **Zoom** button from interface §24.1 (magnifying glass, `Alt+Z`, `aria-pressed`), to the right of the column buttons. The mode stays in the `elzevir_zoom_catalog` cookie (path `/equipe`), read by the server only to open the page in the correct mode. An unknown value uses the initial mode, **compact**. Without JavaScript, the page stays in the cookie's mode.
47. **Compact** is the unchanged family row from items 27 to 32. **Full** opens all families on the page with blocks and connectors, read-only. The server sends each `<details>` already open, including rows fetched by the next-page loader. Page size stays the same.
48. In full mode, focus still works by family and level (items 37 to 45). Clicking or pressing `Enter` on a block focuses that level, and only that block loads the fields and edit form. Opening a family does not close the others, and the URL does not change on opening. `Esc` clears level focus and returns the cursor to the first block of the family without closing anything. A pending edit prompts first, as in item 40.
49. Returning to compact closes all families except the one with a focused level, which becomes the focused family (item 29). Connectors are drawn only in visible families and redrawn when others enter view (item 31).
50. Both modes retain batch selection checkboxes, the per-Instance indicator summary, the item grid, "Check out" on the available badge, and export.

### From one result to the next

51. **The choice (evolution roadmap item `W2-10`).** With `staff.interface.browse_results` ([policy choices](../operations/policy-choices.md), item 150; Koha: `BrowseResultSelection`, off), the toolbar of an open record (item 45f) has "Previous result" and "Next result", after its title. Off, neither the buttons nor their script are on the page.
52. **What they do.** They open the family before or after this one in the listing, in its order, whatever it lists: the whole catalog, a search with its filters, or a work list. At the end of the rows of the page, "Next result" brings the next rows, as reading to the end does, and opens the first of them. A button that leads nowhere is disabled. The focus stays on the same button of the record just opened, so `Enter` again goes on. In the full view, where every family is open, they move the focus.
53. **Through the marked records alone.** The selection bar has "Go through the marked records": it opens the first one marked, and from then on the two buttons go through the marked ones, in the order they were marked and wherever they were found, with the place said beside them ("2 of 5 marked"). A marked record that is not on the page opens in the listing of the whole catalog. "Back to the results" returns to the address the walk started from and ends it. A record that was not marked, opened meanwhile, keeps the order of its own listing.
54. **Where it is kept.** In the tab (`sessionStorage`), as the selection is, never on the server.
55. **What it shows** is the listing itself, so it opens only what the account's listing shows; a marked record deleted since leaves the page on the record that takes its place in the order.

## 2. Origin in Koha

Items 51 to 55: `BrowseResultSelection`, `koha-tmpl/intranet-tmpl/js/browser.js` and `browse_selection` in `js/pages/results.js`, which walk through the results or the selected records from the page of a record.

For the rest, there is no direct equivalent. Koha's staff results list (`catalogue/search.pl`) is per record (`biblio`), rather than per family, and has no listing without a search.

## 3. Parity

`livre`: this is interface.

Tests:
- `crates/elzevir-app/src/listing.rs`: sort key, indicator, badges, and pages;
- `crates/elzevir-store/tests/listing.rs`: 200 oracle records in order, Hub and Work with the same key, families by head, renaming a Work, migration 8;
- `crates/elzevir/tests/entries/going_back.rs` and `e2e/results-walk.mjs`: the previous and the next result (items 51 to 55);
- `crates/elzevir-web/tests/staff_catalog.rs`: session, pages, HTMX rows, search, malformed cursor, compact row, and focus.

## 4. Outside this part

- Other sort orders in this listing without text. Sorting by call number, ascending and descending, exists in search (`Sort::CallNumber` and `Sort::CallNumberDesc` in `crates/elzevir-app/src/search.rs`, offered by `crates/elzevir-web/src/advanced_panel.rs`; [advanced search](advanced-search.md)).
- Barcode scanning that opens the grid for that item: task 2.7.
- Leading articles ("O," "A," "The") still count in sorting. MARC specifies how many characters to skip (second indicator of 245), but the model does not yet store it.
