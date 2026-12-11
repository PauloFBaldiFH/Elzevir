# Labels

> Status: task 5.6, part a (spine labels), in section 1; task 9.14, part a (sheets and printer adjustments), in section 2, from the [study](../../architecture/labels-and-cards-study.md) Paulo approved on 2026-12-11. Patron cards are in [patron-cards.md](../circulation/patron-cards.md). Basis: Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (rows 5.6 and 9.14), and [doc 02](../../architecture/02-implementation-approach.md) (Typst for printed documents).
>
> Task 9.14a is delivered in parts: a1 the rules (lengths, sheet geometry, label boxes and adjustments, in `elzevir-domain`), a2 storage, refusals, factory rows and the permission, a3 the two pages and the preview (a3a the printer adjustments page and the Tools entry, a3b the sheets page with its server-drawn preview and "Update preview", a3c the script that follows each change and converts the values when the unit changes), and a4 the switch with the oracle proof (a4a reading Koha's templates and profiles and fitting them to these rules, a4b writing them with the report, a4c the proof).

## 1. Spine labels from the selection (task 5.6a)

1. On the catalog selection bar, **Spine labels (PDF)** downloads `etiquetas.pdf` with one label per item from the selected families. Process families in selection order and items within each family in listing order. Include each family once. Requires a staff session, like MARC export of the selection.
2. Include items with call numbers. Skip absent or whitespace-only numbers. The response header `x-elzevir-without-call-number` gives the count skipped. If no selected item has a number, return 400 without a PDF.
3. One print contains at most 5,000 labels. More is refused (413).
4. **Spine lines.** Split the call number as Koha does for CDD: remove slashes, print the class (with any leading letters such as `R` or `CD-ROM` on their own line), then each remaining word on a line. `869.3 A474d v.2 ex.3` gives `869.3`, `A474d`, `v.2`, `ex.3`. `R220.3 H2793Z H32 c.2` gives `R`, `220.3`, `H2793Z`, `H32`, `c.2`. If it does not start with a class of three or more digits, split on spaces.
5. **Editable template.** The embedded Typst engine composes the PDF on the server from a `.typ` template. The default template is an A4 sheet with 65 labels of 38.1 × 21.2 mm (5 columns and 13 rows), with lines centered in bold 9 pt DejaVu Sans Mono. Sheet dimensions are at the top of the file. For another sheet, copy the template into the data directory, adjust the dimensions, and configure it in `elzevir.toml`:

   ```toml
   [printing]
   spine_labels = "modelos/etiquetas.typ"
   ```

   The path is relative to the data directory. A missing file or file larger than 1 MiB prevents the server from starting and reports the error.
6. The template receives JSON in `sys.inputs.data`: `labels`, a list of labels with `call_number`, `lines`, `barcode`, `title` (Instance), and `author` (the Work's main contributor). The last two and the barcode can be `none`. A template can therefore put title, author, or barcode on the label.
7. The template cannot read files, download packages, or see the date. It has only Typst's embedded fonts (Libertinus Serif, New Computer Modern, and DejaVu Sans Mono). A template error returns 500 with Typst's messages.

## 2. Sheets and printer adjustments (task 9.14, part a)

A **sheet** describes the paper: its size and the grid of labels or cards on it. A **printer adjustment** corrects one printer that prints a little off. Both are records the library creates; label designs (part b), batches and printing (part c) and card designs (parts d and e) choose them. The BIBFRAME ontology has no class for either: they are library settings, like circulation policies, and never enter the description. Until part c, printing still uses the Typst templates of section 1 and of [patron cards](../circulation/patron-cards.md).

### Lengths

8. Every length is stored as a whole number of micrometres (`Length`), never as a floating-point number, as money is kept in cents.
9. Each sheet and each adjustment has a **display unit**: millimetres, centimetres, inches or PostScript points (1/72 inch). Forms show and read lengths in that unit: up to six decimals, trailing zeros dropped, with a point or a comma as decimal separator, rounded half away from zero to the micrometre. Six decimals read back to the same micrometre in every unit, so opening and saving a form never moves a length. Changing the unit changes only how lengths are shown. Koha also offers Adobe agates (1/14 inch); a Koha row in agates arrives in points (item 27).

### Sheets

10. A sheet has a **kind** (labels or cards, chosen when the sheet is added and fixed from then on), a **name** (1 to 100 characters, unique among sheets of its kind, ignoring case), an optional **description** (at most 500 characters), the display unit, a state (item 18) and its geometry:
    1. page width and height;
    2. label width and height (for a card sheet, the card's);
    3. top and left page margin: from the page's top-left corner to the first label;
    4. top and left padding: from a label's top-left corner to where its content starts (Koha's "text margins");
    5. columns and rows, whole numbers from 1 to 99;
    6. column gap and row gap: the space between two labels side by side and one above the other;
    7. an optional default printer adjustment (item 15).
11. **Label boxes.** Positions are numbered from 1 in reading order: left to right, then top to bottom. Position *n* is in row ⌈*n* / columns⌉ and column *n* − (row − 1) × columns. Its box starts at left margin + (column − 1) × (label width + column gap) across and at top margin + (row − 1) × (label height + row gap) down, and has the label's size. This is the arithmetic of Koha's `C4::Creators::Template::get_label_position` and `_calc_next_label_pos` in `labels/label-create-pdf.pl`, measured from the top instead of from PDF's bottom-left corner, and it lives in one pure domain function.
12. A sheet is refused when:
    1. the name is empty, too long or already another sheet's of the same kind, ignoring case; or the description is too long;
    2. the page or the label has a width or height of zero, or any length is above 1 metre;
    3. a margin, padding or gap is negative;
    4. columns or rows are outside 1 to 99;
    5. the last column or row would start at or past the page's edge: left margin + (columns − 1) × (label width + column gap) is not less than the page's width, or the same down the page with rows, label height and row gap. The refusal says which way and by how much, in the sheet's unit. A grid whose last labels start on the page but end past its edge is accepted, with a warning on the form saying by how much, since a label's content may still lie on the page: 4 of the copy's 7 templates pass the page's edge by 0.1 to 1.55 mm and print as their library wants;
    6. the left padding is not less than the label's width, or the top padding not less than its height.

    Koha checks none of these and prints labels wholly off the page. A sheet that fits only after its default adjustment's creep is still accepted, since the adjustment describes the printer, not the paper.
13. **Factory sheets** are the two documents Elzevir prints today, so the switch to designs in parts b and d keeps their look: "A4, 65 labels" (labels: page 210 × 297 mm, margins 10.7 and 4.7 mm, 5 columns and 13 rows of 38.1 × 21.2 mm, gaps 2.5 and 0 mm, no padding) and "A4, 10 ID-1 cards" (cards: margins 7.5 and 14.4 mm, 2 columns and 5 rows of 85.6 × 54 mm, gaps 10 and 3 mm, padding 4 mm). Their names come from Fluent in the reader's language; renaming one stores the library's name, and clearing the name brings back the factory one. Their geometry can be changed like any other row's.
14. The form offers **page sizes** that fill the page width and height: A4 (210 × 297 mm), A5 (148 × 210 mm), US Letter (8.5 × 11 in) and US Legal (8.5 × 14 in), each also turned sideways, and "Other size". A sheet of one label per page describes a roll printer or a card printer: one column, one row, and the page the size of the label.

### Printer adjustments

15. A printer adjustment has a **name** (1 to 100 characters, unique ignoring case), an optional **tray** note (at most 40 characters, Koha's paper bin, shown only), the display unit, a state (item 18) and four signed lengths, each from −50 mm to 50 mm:
    1. **horizontal and vertical offset**, which move the whole grid: they are added to the left and top margins, so a positive vertical offset moves labels down;
    2. **horizontal and vertical creep**, which are added to the label width and height, so each box is that much larger and the error grows one creep per column or row across the sheet, as Koha's does (`C4::Creators::Template::_apply_profile`, whose changed label size also reaches the label's content in `labels/label-create-pdf.pl`). Padding and gaps are not changed.
16. An adjustment belongs to no kind: one printer prints both labels and cards. A sheet may name one as its default; printing (part c) applies the sheet's default unless another is chosen. Koha links a profile to one template and applies it whenever that template prints.
17. An adjustment with all four lengths at zero changes nothing and is allowed (Koha's default profile is all zero).

### In use and retired

18. A sheet or adjustment is **in use** or **retired**. A retired row keeps working wherever it is already chosen, shows a "retired" mark, and is not offered for new choices. Retiring and bringing back are always allowed.
19. Deleting an adjustment that is some sheet's default is refused with the number of sheets that name it and a hint to retire it. Deleting a sheet is refused the same way once label designs, card designs or batches name it (parts b to e); in part a nothing names a sheet yet.
20. Every change goes through the writer thread and the audit log, which keeps the command as sent, the staff member and the time.

### Screens and permission

21. A new staff permission, **Labels and cards** (Koha `tools.label_creator`), gives access to the sheets and adjustments pages, and later to designs and images ([staff profiles](../operations/staff-profiles.md)). Its migration gives it to every account and profile with cataloguing, and `elzevir init` and `elzevir add-staff` give it with cataloguing, so no one who can print spine labels today loses access to the screens that will replace them. The switch gives it to Koha staff with `tools.label_creator`.
22. The Tools drawer gains **Labels and cards**, which opens `/equipe/etiquetas`. In part a that address shows the **Sheets** tab (`/equipe/etiquetas/folhas`, each row's form under its id, `nova` for a new one) and the **Printer adjustments** tab (`/equipe/etiquetas/ajustes`, the same way); the Batches and Designs tabs come with parts b and c. Each list shows the name, the kind (sheets), a summary in the row's unit ("A4 · 5 × 13 · 38.1 × 21.2 mm"; for an adjustment its four values), the state, and the number of records that use the row. Each row can be edited, retired, brought back or deleted; deleting asks for a second click in the row's form.
23. The sheet form groups its fields as Page, Labels and Spacing, with the unit and the page size at the top. Beside it (below it on a phone) a **preview** draws the page to scale as an SVG built on the server: every label box with its position number, the margins and gaps marked, and the boxes moved by an adjustment chosen in a select above the preview (the sheet's default first). A refusal of item 12 shows on its field and keeps every value typed. Without script, "Update preview" posts the form and draws the preview again without saving; with script, the preview follows each change and changing the unit converts the values shown.
24. The adjustment form has the name, tray, unit and the four lengths, with a sentence under each saying which way a positive value moves the labels.
25. Pages work by keyboard, are checked on desktop and phone, in light and dark, and every `POST` carries the session's CSRF token. Without the permission the pages answer 403 and the drawer hides the entry.
26. Sheets and adjustments are not in the catalog search: they are two short lists that staff read whole (implementation rule 3 covers what users search for).

### Koha switch

27. The switch reads `creator_templates` (both creators) and `printers_profile`, and keeps each row's Koha number in `koha_keys`. Lengths are converted from the row's unit with exact factors (1 mm = 1,000 µm, 1 inch = 25,400 µm, 1 point = 25,400/72 µm, 1 agate = 25,400/14 µm), then rounded half away from zero. Koha keeps lengths as single-precision `float`, so 3.8 may read as 3.7999999523, and the rounding gives back 38,000 µm; Koha's own factors (`C4::Creators::Lib`, 2.83464567 points per millimetre) agree to well under a micrometre per metre. A unit Koha does not know is refused with its Koha number.
28. A template becomes a sheet of its creator's kind: `template_code` is the name and `template_desc` the description (Koha's default "Default description" is kept as written); the display unit is the template's (agates become points). A template's `profile_id` becomes the sheet's default adjustment when that profile arrives. A profile becomes an adjustment: `printer_name` is the name, `paper_bin` the tray, and Koha's `template_id` is used only when the template has no `profile_id` of its own.
29. A template that item 12 refuses (for example a column that starts off its page) is not brought: the report lists its Koha number, name and reason, and nothing else is lost, since Koha's layouts and batches do not name a template. A name that is empty, too long or already taken (ignoring case) arrives as "Koha template N" or "Koha profile N", cut, or followed by " (2)", and the report says so. An offset or creep beyond ±50 mm is refused the same way.
30. Run twice, the switch neither duplicates nor changes rows it already brought: it finds them by their Koha number, leaves a row already as Koha has it untouched (its version stays), updates in place a row Koha changed since, and writes again a row the library deleted.
31. The copy holds 7 templates (6 for labels and 1 for cards, all in centimetres) and no profile; all 7 arrive.

## 3. Source in Koha

- `C4::Labels::Label::draw_label_text` (one label per item, call number split when `callnum_split` is enabled) and `C4::ClassSplitRoutine::Dewey::split_callnumber`, with `t/Labels_split_ddcn.t`.
- The Typst template (doc 03, §3.4) replaces Koha's label creator (`labels/`: templates, profiles, and batches with PDF coordinates).
- Sheets and adjustments (section 2): `C4::Creators::Template` (`get_label_position`, `_conv_points`, `_apply_profile`), `C4::Creators::Profile`, `C4::Creators::Lib` (units), `labels/label-edit-template.pl`, `labels/label-edit-profile.pl`, `patroncards/edit-template.pl`, `patroncards/edit-profile.pl`, and `_calc_next_label_pos` in `labels/label-create-pdf.pl`.

## 4. Parity

`livre` (labels are outside the required parity areas), with call-number splitting matching Koha. Evidence: unit tests in `elzevir-domain::labels` (cases from `t/Labels_split_ddcn.t`, also checked by running the Koha sub), in `elzevir-app::printing` (one label per item with a number), and in `elzevir-print` (PDF with a page per sheet, invalid template, template that tries to read a file, limit). `crates/elzevir-web/tests/staff_catalog.rs` covers bar link, session, PDF, header, selection order and duplication, with no printer. `crates/elzevir/tests/batch.rs` covers labels composed by Typst from sample catalog families. The template configuration is also tested.

Sheets and adjustments (section 2) are outside required parity too; the proof covers the geometry and the switch. Evidence planned per part: unit tests and `proptest` in `elzevir-domain` (an accepted sheet's boxes never leave the page or overlap, position *n* maps to its row and column, offset and creep move boxes as item 15 says, lengths read back from every unit to the same micrometre); store tests for the refusals, the in-use rule, the audit log and the permission's migration; web tests for the pages, the preview, CSRF and 403; screenshots on desktop and phone, light and dark; and the oracle proof: a recorder run with `koha-shell` inside a transaction undone at the end writes fictional templates and profiles (centimetres, millimetres, inches, points and agates, with offset and creep) and records Koha's `get_label_position` for every position of each, and the same rows switched into Elzevir give the same boxes within 1 µm when every length is in millimetres or centimetres, which are whole micrometres. A length in points, agates or inches may not be a whole micrometre (1 point is 352.7 µm, a creep of 0.004 inch is 101.6 µm); it is rounded when switched, so each rounded length summed into a box (margin, offset, and per column or row the size, creep and gap) may add half a micrometre more. The recording shows at most 6 µm at the far corner of a sheet in points, well under a printer dot (42 µm at 600 dpi). The copy's 7 templates (all in centimetres) were checked the same way, without keeping them in the repository: all 423 positions within 1 µm. Recorder `tools/koha-parity/print_positions.pl`, recording `crates/elzevir-store/tests/data/koha-print-positions-oracle.sql`, replay `crates/elzevir-store/tests/print_positions_oracle.rs`.

## 5. Edge cases

1. Two spaces after letters (`REF  x`): the first stays with the letters, as in Koha.
2. Slash in the middle (`869.3/A474d`): remove it and keep the number on one line (`869.3A474d`), as in Koha.
3. Number with surrounding spaces: trim before splitting.

## 6. Deviations

- Koha stores templates, printer profiles, and label batches in the database and builds PDFs from coordinates. Elzevir prints directly from the catalog selection and the Typst template defines the sheet, margins, and content.
- Koha offers other splitting methods (LCC, NLM, regular expression) and barcode label types. Elzevir uses the library's DDC split, and the item barcode appears when the template writes it.
- Elzevir trims the call number before splitting. Koha does not.
- Sheets (section 2): geometry is checked when saved (Koha accepts a column that starts off the page); lengths are whole micrometres instead of floats; agates are shown as points; a printer adjustment is not tied to one template, and a sheet names a default one; a row in use is retired instead of deleted.
