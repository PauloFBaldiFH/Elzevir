# Labels and patron cards: study and proposal

> Status: proposal for Paulo's approval (2026-12-11). Nothing here is built yet. On approval, the plan becomes task 9.14 in [doc 03](03-reconstruction-strategy.md), replacing "advanced label designer" in the list after Phase 12, and each part starts with its specification in [labels](../specs/catalog/labels.md) and [patron cards](../specs/circulation/patron-cards.md). Labels and cards are outside the required parity areas (CLAUDE.md, "Koha parity"), so Koha is the reference for scope and the oracle for what the switch must bring and for where things land on the sheet, not for the screens.

## 1. Goal

Elzevir prints spine labels and patron cards today, but each is one fixed design in a Typst file: to change a margin, a font or the fields on a label, someone edits code and restarts the server. Koha's label creator and patron card creator let staff describe sheets, designs, printers and batches in the staff interface. This study proposes a label and card system with Koha's reach, expressed as Elzevir records, printed by the Typst engine Elzevir already embeds, and with a preview that shows the result before printing.

## 2. What exists today

### Elzevir (main at `0aa04894`)

| Piece | State | Where |
|---|---|---|
| Spine labels | One PDF per catalog selection, one label per Item with a call number, at most 5,000; Dewey split ported from Koha | [labels](../specs/catalog/labels.md), `crates/elzevir-web/src/batch.rs` (`GET /equipe/acervo/lote/etiquetas`), `crates/elzevir-app/src/printing.rs` |
| Patron cards | One PDF for up to 50 patrons, from patron search or the patron record; name, card number, category, branch, expiry, Code 39 | [patron cards](../specs/circulation/patron-cards.md), `crates/elzevir-web/src/patron_cards.rs` (`GET /equipe/leitores/carteirinhas`) |
| Design | One built-in `.typ` file per document; a library may point `[printing]` in `elzevir.toml` at its own copy (read at start-up, at most 1 MiB) | `crates/elzevir-print/templates/`, `crates/elzevir/src/config.rs` |
| Engine | Typst 0.15.1 embedded, no file, package or clock access, three embedded fonts (Libertinus Serif, New Computer Modern, DejaVu Sans Mono) | `crates/elzevir-print/src/lib.rs` |
| Barcodes | Code 39 only, as bar widths computed in the domain | `crates/elzevir-domain/src/labels.rs` (`code39`) |
| Stored data | None: no table for sheets, designs, printers, images or batches; nothing comes from Koha's `creator_*` tables | — |
| Reusable pieces | Item list reader by barcode or Item number with a found/not found report (task 9.6), next free barcode (`elzevir-domain/src/barcode.rs`), catalog selection, patron search | [item batches](../specs/catalog/item-batches.md) |

What staff cannot do today: choose fields or their order, choose a sheet at print time, start on a partly used sheet, keep a list of Items waiting for labels, print cards for more than 50 patrons, put a logo on a card, print a card's back, use another barcode type, or correct a printer that prints a few millimetres off.

### Koha (26.05.05: `labels/`, `patroncards/`, `C4::Labels`, `C4::Patroncards`, `C4::Creators`)

Koha has two creators that share the same four kinds of record (`creator` column: `Labels` or `Patroncards`):

1. **Template** (`creator_templates`, the "Edit label template" screen): the sheet. Code, description, units (PostScript points, Adobe agates, inches, millimetres, centimetres), page width and height, label width and height, top and left page margins, top and left text margins (padding inside each label), columns, rows, column gap, row gap, and an optional printer profile.
2. **Printer profile** (`printers_profile`): name, paper bin, horizontal and vertical offset (moves the whole sheet) and horizontal and vertical creep (grows or shrinks each label), applied by `C4::Creators::Template` to the template's margins and label size.
3. **Label layout** (`creator_layouts`, the "Edit label layout" screen): name, barcode type, layout type, the fields to print, guide boxes, call number split, text justification (left, centre, right), font (12 PDF core fonts: Times, Courier and Helvetica in four styles), font size, barcode width and height as fractions of the label, and italic title.
   - Barcode types (`C4::Creators::Lib`): Code 39, Code 39 with modulo 43 check, Code 39 with modulo 10 check (which also hides the human-readable text), COOP 2 of 5, EAN-13 and Industrial 2 of 5.
   - Layout types: bibliographic data only (`BIB`), barcode only (`BAR`), barcode before data (`BARBIB`), data before barcode (`BIBBAR`), and alternating labels (`ALT`: one label with the barcode, the next with the data).
   - Fields: either a fixed table of eleven fields with an order number each (branch name, title, `100a`, call number, `490a`, `490v`, author, ISBN, ISSN, item type, barcode), or a free list (`format_string`) that mixes database column names, MARC tag and subfield codes (`245a`, `260b`), and quoted literal text. `C4::Labels::Label::_get_barcode_data` resolves each one. The title takes at most two lines and every other field one line; the rest is cut (`draw_label_text`). The call number is split by the Item's classification source (Dewey, LCC, regular expression) when "split call numbers" is on.
4. **Patron card layout** (`creator_layouts.layout_xml`): page side (front or back), guide box and guide grid, up to three text fields (text with `<column>` placeholders read from `borrowers`, font, size, alignment, x and y), the card number as a barcode (type, x, y, width and height scale, number printed below), and up to two images, each either the patron's photo or a library image, with position and size.
5. **Images** (`creator_images`): named library images for cards, limited in count by `ImageLimit`.
6. **Batches** (`creator_batches`): numbered lists of Items (labels) or patrons (cards) with an optional description. Items are added by barcode or Item number (one per line, unknown ones dropped silently) or through an Item search; patrons through patron search or a patron list. A batch can remove selected entries, remove duplicates, export selected entries or the whole batch, and be deleted.
7. **Printing** (`label-print.pl`, `patroncards/print.pl`): choose template, layout and the starting label number on the sheet; for cards also a back layout (printed on alternate pages, with columns swapped for duplex) and an order (card number, first name, surname). Output is PDF, or CSV of the label data. Two more doors: **print barcode range** (numbers from–to as barcode-only labels, for Items not yet created) and the **quick spine label** (one Item by barcode, as an HTML page shaped by `SpineLabelFormat`).
8. **Permission:** `tools.label_creator` for everything in both creators.

### The oracle copy (read only, aggregate counts, 2026-12-11)

- **6 label templates**, all on a page of about 21.1 × 29.8 cm in centimetres: five of 5 columns × 13 rows with labels of about 3.8 × 2.1 cm, and one of 3 × 11 with labels of 6.68 × 2.6 cm. **1 card template**, also 5 × 13, with "cards" of 3.21 × 2.13 cm (an adhesive label used as a card).
- **6 label layouts**, all Code 39 and Times-Roman: three "barcode before data", one data only (the spine label, call number split, 10 pt), one data before barcode, one barcode only; font sizes 4 to 10 pt; two split the call number. Format strings use `branchname`, `title`, `author`, `itemcallnumber`, `isbn`, `issn`, `itemtype`, `barcode`, `location_description`, `booksellerid`, MARC codes (`100a`, `100d`, `245a`, `245b`, `260a`–`c`, `300a`–`c`, `490a`, `490v`, `650a`) and one quoted literal (the library's name).
- **1 card layout**: two text lines (name, and the card number with a caption), the card number as Code 39, guide grid on, no image.
- **0 printer profiles. 2 library images** (PNG, 136 KB and 37 KB, used by no layout). `ImageLimit` 5; patron photos off (`patronimages` 0, no rows in `patronimage`).
- **412 label batches with 18,282 entries** (16,902 distinct Items, 56% of the copy's 30,034), the last on 2026-11-13. Most hold 32, 33 or 65 entries: half a sheet or a full 65-label sheet, which is why the starting label matters. Only one batch has a description.
- **14 card batches with 264 entries**; only 3 entries point at a patron present in the copy (the copy keeps one sample patron).
- Rendered on the oracle: a "barcode before data" label prints the bars with the number below, then the branch, the title in italics, author, call number and series, each on its own line and cut at the label's edge; the spine layout prints the split call number only.

## 3. Proposal

### 3.1 Four kinds of record, as Koha, with Elzevir's rules

| Elzevir record | Koha | Holds |
|---|---|---|
| **Sheet** | template | Kind (labels or cards), name, description, page size, label size, page margins, label padding, columns, rows, gaps, corner radius for the guide, display unit (mm, cm, in, pt). A sheet of one label per page is how a thermal roll printer or a PVC card printer is described. |
| **Printer adjustment** | printer profile | Name, offset and creep, horizontal and vertical. Chosen at print time; a sheet may name a default. |
| **Label design** | label layout | Arrangement (data, barcode, barcode then data, data then barcode, alternating), symbology, barcode size, font, size, alignment, guide boxes, and an ordered list of **elements** (section 3.2). |
| **Card design** | patron card layout | Front or back, guide box and grid, and positioned elements: text lines with placeholders, the barcode, and images (section 3.3). |

Plus **library images** (Koha `creator_images`) and **batches** of Items or patrons (section 3.4).

Rules that differ from Koha on purpose:

1. **Lengths are integers** in micrometres (`Length(i64)`), never `f64`, like money in cents. The editor shows and accepts the sheet's unit; the switch converts Koha's floats once, rounding to the micrometre.
2. **Geometry is checked when saved**: labels must fit the page with their gaps, padding must fit inside the label, columns and rows are 1 to 50, sizes are positive and at most 1 m. Koha accepts any number and prints off the page.
3. **A design never names a database column or a MARC tag.** Elements come from a closed list drawn from the model (section 3.2). The switch translates Koha's format strings at the boundary.
4. **In use means kept.** A sheet, design or image used by another record or a batch cannot be deleted; it can be retired, which hides it from new choices (as serial frequencies do, [frequencies](../specs/serials/frequencies-and-patterns.md)).
5. **Factory rows** reproduce today's two built-in documents (the A4 sheet of 65 spine labels and the A4 sheet of 10 ID-1 cards) with names from Fluent, so the current one-click PDFs keep working and look the same.

### 3.2 Label elements (closed list)

Each element of a label design has a source, a style (regular, bold, italic), the most lines it may take (1 to 4, Koha's fixed "two for title, one for the rest" becomes a setting) and whether a cut line ends with an ellipsis.

| Element | From the model | Koha tokens the switch maps to it |
|---|---|---|
| Branch | the Item's home branch name | `branchname` |
| Title | the Instance's title, optionally with its subtitle | `title`, `245a`, `245a 245b` |
| Main contributor | the Work's first contributor, optionally with dates | `author`, `100a`, `100a 100d` |
| Call number | the Item's call number, whole or split for the spine (Dewey today; LCC later) | `itemcallnumber`, `callnumber` |
| Series | series statement and numbering | `490a`, `490v` |
| Publication | place, publisher, date | `260a`–`c`, `264a`–`c` |
| Extent | extent and dimensions | `300a`–`c` |
| ISBN, ISSN | the Instance's identifiers | `isbn`, `issn` |
| Subject | the Work's first subject | `650a` |
| Item type, Location, Collection | the Item's | `itemtype`, `location_description`, `ccode_description` |
| Copy, Accession number, Barcode text | the Item's | `copynumber`, `stocknumber`, `barcode` |
| Fixed text | typed by the library, at most 200 characters | a quoted literal |

A Koha token with no row here (for example `booksellerid`) is listed in the switch report with the layout that used it, and the design is brought without it.

### 3.3 Card elements

- **Text lines** (any number up to 12; Koha allows 3): text with placeholders, font, size, style, alignment, position and the most lines. Placeholders come from a closed list: given name, surname, full name, card number, category, home branch, enrolment date, expiry date, and the additional patron fields (task 7.1) that the library marks as printable, through a new flag on those fields. Dates are formatted in the language chosen for the design.
- **Barcode** of the card number: symbology, position, width, height, number printed below or not.
- **Images**: a library image at a position and height. The patron's photo is a later part (decision 5).
- **Back side**: a design is front or back; printing pairs a front with an optional back and, for duplex, mirrors the columns as Koha does.
- **Never on a card:** CPF, address, telephone, e-mail and date of birth are not in the placeholder list, which keeps the patron card within the access boundary ([patron cards](../specs/circulation/patron-cards.md), item 2).

### 3.4 Batches and printing

1. **Label batch:** a named list of Items in order. Add by pasting or uploading barcodes or Item numbers (the task 9.6 reader, with its found, not found and repeated report instead of Koha's silent drop), from the catalog selection bar, from an item batch report, and from the Item grid after saving new Items. Remove selected, remove duplicates (duplicates are allowed until then: two labels for one Item is sometimes intended), and delete. At most 5,000 entries, as today.
2. **Card batch:** the same for patrons, from patron search, a list of card numbers, or the patron record. At most 1,000 entries. Requires the patron permission, and printing writes one `audit_log` entry naming the batch and the count.
3. **Print** (one dialog for both): batch or ad-hoc selection, sheet, design (and back design for cards), printer adjustment, order (cards: card number, given name, surname), and the **starting position chosen on a picture of the sheet**, which replaces Koha's "starting label number" box and makes reusing a half-used sheet obvious. Output: PDF, or CSV with one row per label and one column per element, for libraries that print through other software.
4. **Quick prints stay:** the catalog bar's "Spine labels" and the patron record's card button print at once with the library's default design and sheet, and the quick spine label by barcode prints one label on a one-label sheet.
5. **Barcode range** (later part): numbers from–to, or the next free barcodes from `next_barcode`, printed as barcode-only labels for Items not yet created.

### 3.5 How it prints

- **PDF from Typst on the server, not HTML print.** Browsers add their own margins and scaling, which breaks sheet alignment by millimetres; a PDF at 100% scale prints the same everywhere, which is also why Koha builds PDFs.
- **Rust plans, Typst draws.** A pure domain function turns sheet, printer adjustment, starting position, arrangement, duplex and the batch into a page plan: for each label, its page, box and the elements with their text or bar widths. One built-in Typst program places those boxes and sets the text, measuring with real font metrics (Koha estimates a wrap column from the font size). Positions are therefore unit-tested in Rust and text shaping stays in Typst.
- **Preview:** the editor shows one sheet rendered to SVG by `typst-svg` (same version as `typst`), with fictional sample data or the first entries of a chosen batch, refreshed as fields change; without script, an "Update preview" button posts the form. The preview and the PDF come from the same plan, so what is seen is what prints.
- **Images** reach Typst as in-memory files the program may read by name; it still sees no disk, package or clock.
- **Fonts:** Koha's 12 core fonts map to bundled Liberation Serif, Sans and Mono (metric-compatible with Times, Helvetica and Courier) if decision 4 is accepted, otherwise to Typst's three fonts.
- **The `[printing]` Typst files** in `elzevir.toml` stay as an advanced override of the factory designs (decision 2).

### 3.6 Barcodes

Encoders are pure functions in `elzevir-domain`, each returning bar widths as `code39` does today, with a typed refusal for data the symbology cannot carry (shown per label in the print report, never a silent blank).

| Symbology | Koha | When |
|---|---|---|
| Code 39 | yes (default) | exists |
| Code 39 + modulo 43 | yes | MVP |
| Code 39 + modulo 10 | yes (`CheckDigits('siret')`, hides the text) | MVP, keeping the text visible (deviation) |
| Code 128 | no | MVP: denser than Code 39 and widely supported by scanners and label printers |
| EAN-13 | yes | MVP: check digit computed when 12 digits are given |
| Industrial 2 of 5, COOP 2 of 5 | yes | later part; the switch keeps the setting and the report says it prints as Code 39 until then |
| QR code | no | later part, for a card's OPAC link (`qrcode` crate, MIT or Apache-2.0) |

### 3.7 Data model and migrations (SQLite, writer thread only)

`print_sheets`, `printer_adjustments`, `label_designs`, `card_designs` (elements as one validated JSON document per design, like page blocks in [ADR 0011](../adr/0011-page-block-documents.md)), `print_images` (bytes, media type, pixel size; PNG, JPEG or SVG, at most 1 MiB each and 50 in all), `print_batches` and `print_batch_entries` (position, and an Item or a patron, `ON DELETE CASCADE` as in Koha so a deleted Item leaves its batches). Each part adds its own migration; nothing changes in the BIBFRAME core, since these are library settings with no equivalent in the LC ontology (implementation rule 4), and the elements read the model through the app layer. A new permission, **Labels and cards** (Koha `tools.label_creator`), manages sheets, designs, adjustments and images; building and printing a label batch needs cataloguing, and a card batch needs the patron permission.

Search: batches, sheets and designs are short administrative lists filtered on the page; nothing here is searched by the public or across the catalog, so no Tantivy field is added (implementation rule 3), and Items are added through the existing barcode and catalog lookups.

### 3.8 The Koha switch

`migrate-koha` brings `creator_templates` (by `creator`), `printers_profile`, `creator_layouts` (format strings translated by the table in 3.2, card XML parsed), `creator_images` and `creator_batches`. Every row arrives or is listed with its reason: a layout token with no element, an entry whose Item or patron did not arrive (on the copy, 261 of the 264 card entries), or a barcode type not yet printed. `verify-koha` compares counts by Koha number.

### 3.9 Languages

All screen text, element names, placeholder names, factory names and refusals go through Fluent, English first, then pt-BR. Names and fixed text the library types are its own data and are not translated. A card design has a language for its dates (default: the interface language).

## 4. Koha behaviour: kept and changed

Kept: the four record kinds, the six symbologies (two in a later part), the five arrangements, call number split, italic title, guide boxes and grid, starting position, printer offset and creep, front and back cards with duplex column swap, ordering cards, batches with remove selected and remove duplicates, CSV export, barcode range, quick spine label.

Changed (each becomes a row in `docs/known-deviations.md` when built):

1. Elements from a closed list instead of database columns and MARC codes (Koha also builds SQL from card placeholders in `C4::Patroncards::Lib::get_borrower_attributes`).
2. Lines per element configurable, with real text measurement, instead of two lines for the title and one for the rest by an estimated column count.
3. Unicode fonts embedded in the PDF instead of PDF core fonts.
4. Unknown barcodes added to a batch are reported, not dropped.
5. Geometry validated when saved.
6. Code 39 modulo 10 keeps the number visible.
7. Lengths stored as integers.
8. In-use records are retired, not deleted.

## 5. Screens

- **Tools → Labels and cards**, one screen with tabs: Batches (default), Designs (label and card), Sheets, Printer adjustments, Images. Each tab is a table with name, use count and actions, and "New".
- **Design editor**: the form on the left (desktop) or above (phone), the live preview of one sheet on the right with the selected element outlined. Elements are reordered by buttons, `Alt+↑`/`Alt+↓` and drag, as in the page builder. Card elements are placed by typing x and y; dragging them on the preview is a later part.
- **Batch screen**: the paste box and report from task 9.6, the entries table (position, title, call number, barcode, type), the actions bar, and "Print".
- **Print dialog**: the choices of 3.4 item 3 with the clickable sheet picture.

Screenshots of each part on desktop and phone, light and dark, as in earlier tasks.

## 6. Tests and proof

1. Domain: unit tests and `proptest` for the plan (no label leaves the page or overlaps another; the starting position maps to the right box; offset and creep move what Koha moves; alternating and duplex order), and for each encoder (check digits against published examples, widths against `python-barcode`, every symbology scanned back from a rendered PDF with `zbarimg`).
2. `insta` snapshots of the page plan for each factory design and each design the switch brings from the copy.
3. Store: migrations, in-use refusals, cascade from Item and patron deletion.
4. Web: permissions, CSRF, limits (entries, images, elements, text lengths), refusals with their reasons.
5. **Oracle proof** (read only, through a recorder run with `koha-shell` inside a rolled-back transaction, with fictional Items): for every label template and layout of the copy, Koha's PDF and Elzevir's PDF for the same Items carry the same text per label, each label's first line starts within 1 mm of Koha's (fonts differ, so not to the point), and every barcode scans to the same value.
6. Switch proof: on the copy, every `creator_*` row arrives or is listed, and the brought sheets reproduce Koha's label boxes to the micrometre.

## 7. Decisions for Paulo

1. **Roadmap.** Make this task 9.14 now, inside Phase 9 (catalog and OPAC), instead of "advanced label designer" after Phase 12. *Recommendation: yes; it does not touch the open serials and acquisitions work.*
2. **Designs as records with a form editor and live preview**, as in Koha, keeping the `[printing]` Typst files only as an advanced override of the factory designs. The alternative is to keep Typst files as the only way to design. *Recommendation: records and editor; staff should not need to edit code.*
3. **Symbologies in the first parts:** Koha's Code 39 family and EAN-13, plus Code 128 (not in Koha); the two 2 of 5 types and QR later. *Recommendation: yes.*
4. **Fonts:** bundle Liberation Serif, Sans and Mono (SIL Open Font License, a few megabytes in the binary) so Koha's Times, Helvetica and Courier designs keep their metrics, or stay with Typst's three fonts. *Recommendation: bundle Liberation.*
5. **What a card may show:** the placeholder list of 3.3, without CPF, address, telephone, e-mail or date of birth; patron photos left for a later part with their own consent rule under LGPD (the copy has none). *Recommendation: yes.*
6. **Old batches in the switch:** bring all 426 batches (18,546 entries) so nothing is lost, or only sheets, designs, adjustments and images. *Recommendation: bring all; staff delete what they no longer need, and the switch report lists the card entries whose patron did not arrive.*

## 8. Parts

Each part is a vertical slice (specification, migration, command, screen, switch and proof), split into pull requests of about 500 lines, and finished before the next starts.

| Part | Delivers |
|---|---|
| a | Sheets and printer adjustments: records, validation, permission, factory rows, tab and editor with the sheet preview; switch brings templates and profiles |
| b | Label designs: elements, arrangements, fonts, Code 39 family, Code 128 and EAN-13, page plan, live preview; today's spine PDF becomes the factory design; switch brings label layouts with the token table |
| c | Label batches and printing: batch screen, entry points, print dialog with starting position, PDF and CSV, quick spine label; switch brings label batches; oracle proof |
| d | Library images and card designs: images tab, card editor (text lines, barcode, images, front and back); today's card PDF becomes the factory design; switch brings card layouts and images |
| e | Card batches and printing: from search, list and record, order, duplex, audit entry; switch brings card batches; oracle proof |
| f | Later: barcode range with next free barcodes, Industrial and COOP 2 of 5, QR, dragging card elements, LCC split, patron photo (after its own decision) |

## 9. Outside this study

Spine labels printed automatically at check-in or receipt (`SpineLabelAutoPrint`, off on the copy), printing straight to a printer without a PDF (needs the desktop shell and is a separate study), and RFID tag encoding.
