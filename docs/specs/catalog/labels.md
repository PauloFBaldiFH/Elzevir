# Labels

> Status: task 5.6, part a (spine labels), in section 1; task 9.14, part a (sheets and printer adjustments), in section 2, and task 9.14, part b (label designs), in section 3, from the [study](../../architecture/labels-and-cards-study.md) Paulo approved on 2026-12-11. Patron cards are in [patron-cards.md](../circulation/patron-cards.md). Basis: Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (rows 5.6 and 9.14), and [doc 02](../../architecture/02-implementation-approach.md) (Typst for printed documents).
>
> Task 9.14a is delivered in parts: a1 the rules (lengths, sheet geometry, label boxes and adjustments, in `elzevir-domain`), a2 storage, refusals, factory rows and the permission, a3 the two pages and the preview (a3a the printer adjustments page and the Tools entry, a3b the sheets page with its server-drawn preview and "Update preview", a3c the script that follows each change and converts the values when the unit changes), and a4 the switch with the oracle proof (a4a reading Koha's templates and profiles and fitting them to these rules, a4b writing them with the report, a4c the proof). Task 9.14b (label designs, section 3) is delivered in parts: b1 the barcode encoders, b2 the design rules and text wrapping, b3 the page plan, b4 the fonts and the Typst program that draws a plan as PDF and SVG, b5 storage, refusals and the factory design, b6 the Designs tab and editor without script, b7 the script (live preview and moving elements), b8 the switch of Koha's label layouts with its report, and b9 the oracle proof.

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

## 3. Label designs (task 9.14, part b)

A **label design** says what a label shows and how: its arrangement of text and barcode, the barcode's symbology and size, the font, and an ordered list of **elements**, each a line of text read from the catalog. A design describes no paper, so one design prints on any sheet, as a Koha layout does. Like sheets, designs are library settings with no BIBFRAME class (implementation rule 4): the elements read the model through the app layer and never enter it. Until part c, printing still uses the Typst templates of section 1; part b delivers the designs, their editor with its preview, the factory design and the switch.

### The design

32. A label design has a **name** (1 to 100 characters, unique among label designs ignoring case), an optional **description** (at most 500 characters), a state (in use or retired, as item 18), an optional **preferred sheet** (a labels sheet, offered first by the preview and by printing in part c) and these settings:
    1. **Arrangement** (Koha's printing type): *text only* (`BIB`), *barcode only* (`BAR`), *barcode, then text* (`BARBIB`), *text, then barcode* (`BIBBAR`) or *alternating* (`ALT`), where each Item takes two consecutive positions, a text-only label and then a barcode-only one.
    2. **Symbology**: Code 39, Code 39 with a modulo 43 check character, Code 39 with a modulo 10 check digit, Code 128 or EAN-13 (items 40 to 43).
    3. **Barcode width**, in thousandths of the label's width, from 100 to 1,000 (Koha's `scale_width`, 0.8 by default), and **bar height**, in thousandths of the label's height, from 50 to 1,000 (item 44).
    4. **Font** from a closed list: *Serif* (Liberation Serif, for Koha's Times), *Sans* (Liberation Sans, for Helvetica), *Mono* (Liberation Mono, for Courier) and *DejaVu Sans Mono* (today's spine labels). Liberation 2 is bundled in the binary under the SIL Open Font License, so the PDF embeds the same fonts on every server; the three Liberation families are metric-compatible with Times, Helvetica (through Arial) and Courier, the PDF core fonts Koha uses, so a Koha design keeps its line lengths.
    5. **Size** in whole points, from 2 to 72, and **line spacing**, baseline to baseline, in percent of the size, from 80 to 300 (Koha's lines are one size apart: 100).
    6. **Alignment** across (left, centre or right, Koha's `text_justify`) and down (top, middle or bottom; Koha has only top). The barcode follows the alignment across (item 45).
    7. **Label outlines**: whether the PDF draws each label's edge, a thin red line for trial prints (Koha's guide box). The preview always draws them.
33. **Elements.** A design has 1 to 20 elements (none is allowed only for *barcode only*, which prints no text). Each element is one or more lines of text, printed in order from the top of the text area, and has:
    1. 1 to 4 **parts**, joined on the line with a space; a part with no value is left out, and an element whose parts are all empty takes no line, as in Koha;
    2. a **style**: regular, bold, italic or bold italic;
    3. the **most lines**, 1 to 4: the text wraps between words at the width of the text area, measured with the font's real advance widths; a word longer than a line is broken where it reaches the edge; text beyond the last line is dropped, and the last line ends with "…" when the element asks for it;
    4. for an element whose only part is the call number, **split for the spine**: the number is split as item 4 says and every piece takes its own line, whatever the most lines (Koha's `callnum_split`).

    A trailing slash and the spaces before it are removed from every value except the call number, as Koha does for transcribed titles.
34. **Parts** come from a closed list, each read from the model as described:

    | Part | Value |
    |---|---|
    | Branch | the name of the Item's home branch |
    | Title | the Instance's main title |
    | Subtitle | the rest of the Instance's title (its subtitle) |
    | Main contributor | the name of the Work's first contributor, as its authority or the description writes it |
    | Contributor dates | that contributor's dates |
    | Call number | the Item's call number |
    | Series title, Series numbering | the Instance's first series statement and its numbering |
    | Place of publication, Publisher, Date of publication | from the Instance's first publication statement |
    | Extent, Other physical details, Dimensions | the Instance's |
    | ISBN, ISSN | the Instance's first identifier of that kind |
    | Subject | the label of the Work's first subject |
    | Item type, Location, Collection | the names (not the codes) of the Item's |
    | Copy number, Accession number, Barcode | the Item's, as written |
    | Fixed text | typed in the design, 1 to 200 characters |

    A design never names a database column, a MARC tag or a Koha code; the switch translates Koha's format strings at the boundary (item 50).
35. A design is refused when its name is empty, too long or another label design's ignoring case; its description is too long; a number of item 32 is outside its range; it has no element and prints text, or more than 20 elements; an element has no part or more than 4, a most lines outside 1 to 4, or a fixed text that is empty or longer than 200 characters; split for the spine is asked of an element that is not the call number alone; or its preferred sheet is a cards sheet. A refusal names the setting or the element and keeps every value typed.
36. **Factory design.** "Spine label" reproduces today's spine PDF (section 1, item 5): text only, DejaVu Sans Mono, 9 points, line spacing 108 percent (Typst's 0.35 em leading in that font), centred across and in the middle down, one element (the call number, bold, split for the spine), outlines off, preferred sheet "A4, 65 labels", Code 39 and Koha's default barcode sizes for when the arrangement changes. Its name comes from Fluent in the reader's language, as item 13 says for sheets. Part c makes the quick spine print use it (and the `[printing]` Typst file stays an override for libraries that set one).
37. A **new design** starts as Koha's new layout, with a readable size: barcode only, Code 39, width 800, bar height 200, Serif 10 points, line spacing 100, left and top, outlines off, and the elements Title, Main contributor, ISBN, ISSN, Item type, Barcode and Call number (Koha's preset fields), each regular on one line (the title on two).
38. Retiring, bringing back, deleting and the audit log follow items 18 to 20. Nothing names a design in part b, so a design can always be deleted; once part c's printing defaults name one, deleting it is refused as item 19 says. A design that names a sheet as preferred makes that sheet in use (item 19), and retiring the sheet keeps the design working.
39. Designs are not in the catalog search, for the reason of item 26.

### Barcodes

40. Each symbology is a pure function in `elzevir-domain` that turns the Item's barcode into bar and space widths in modules, with quiet zones of 10 modules on each side, or into a refusal with its reason. A label whose barcode is refused, or an Item without a barcode, prints its text without bars, and the print report (part c) lists it; nothing fails silently, unlike Koha, which logs a warning and leaves the space blank.
41. **Code 39** encodes digits, capital letters, space and `-.$/+%` between `*` start and stop characters (Koha: `GD::Barcode::Code39`); any other character, lowercase included, is refused with a hint to use Code 128. *Modulo 43* appends the character whose value is the sum of the values modulo 43 (Koha: `Algorithm::CheckDigits` `code_39`). *Modulo 10* takes digits and spaces only and appends the digit Koha's `Algorithm::CheckDigits` `siret` computes, a Luhn sum in which Perl's division adds a tenth of every doubled digit before the sum is cut to a whole number, so the digit differs from Luhn's for most numbers (5 for `4444`, where Luhn gives 6), and the double-precision rounding of those tenths changes it again for some (344 of the numbers from 1 to 99,999). Elzevir reproduces that digit exactly, with the same arithmetic in the same order, so a label reprinted after the switch carries the same digit as the one Koha printed, and the oracle proof (item 53) holds it to Koha's own output. Koha prints a modulo 10 barcode for data with any other character as an empty symbol; Elzevir refuses it.
42. **Code 128** (not in Koha) encodes the printable ASCII characters (space to `~`), choosing code set C for runs of digits where that makes the symbol shorter and B elsewhere, with the modulo 103 check character; other characters are refused.
43. **EAN-13** takes 12 digits and appends the check digit, or 13 digits whose check digit is right; anything else is refused. Koha pads the data to 13 digits with leading zeros instead of computing the digit, so a 12-digit number gains a leading zero and usually does not scan, a 13-digit number prints even with a wrong check digit, and data with letters prints as thirteen zeros.
44. **Size and text.** The barcode takes its width setting's share of the label's width (800 thousandths of a 38 mm label is 30.4 mm, quiet zones included), and its bars the bar height setting's share of the label's height; with the human-readable text, which every symbology prints under the bars in Liberation Mono at half the bar height (Code 39 without its `*`), the barcode block is 1.5 bar heights tall. Koha scales its symbol the same way across, and its `scale_height` × 20,000 is the bar height in thousandths: Koha's bars are 20 units of a 38-unit block scaled by `scale_height` × the label's height in points. The preview warns when a narrow bar would be under 0.19 mm, below what most scanners read.

### Where things go on a label

45. The **content area** is the label box inset by the sheet's left padding on the left and on the right and by its top padding at the top and at the bottom, as Koha uses its two text margins (it centres between two left margins and keeps one from the right edge). *Text only* sets the text in the whole content area; *barcode only* puts the barcode block at the bottom of the content area; *text, then barcode* puts the barcode block at the bottom and the text above it; *barcode, then text* puts the barcode block at the top and the text below it. Across, the barcode block starts at the area's left edge, is centred, or ends at its right edge, following the alignment.
46. **Lines.** Each line is placed at its baseline. With top alignment, the first baseline is on the top edge of the text area, where Koha puts it, unless that would put the font's ascent above the label's top edge or, under *barcode, then text*, into the barcode block, in which case it moves down just enough to keep the letters clear of them. Middle and bottom alignment centre the lines, or set them on the bottom edge, from the first line's ascent to the last line's descent. Lines follow at the line spacing. Across, a line starts at the area's left edge, is centred on it, or ends at its right edge, measured with the font's advance widths, as Koha measures with `StrWidth`. Text and bars outside the label box are clipped, so nothing prints on a neighbour.
47. **The page plan** is one pure domain function: from the sheet with its printer adjustment (items 11 and 15), the design, the starting position and the labels' values, it gives every label's page, box, lines (font, style, size, baseline position and text) and barcode (position, module width, bar height and widths), and the warnings (a barcode refused, an element cut, a barcode block taller than the content area, a narrow bar under 0.19 mm). Text measuring is a port the domain receives, implemented in `elzevir-print` from the bundled fonts' advance widths. One built-in Typst program draws the plan: it places each line and bar where the plan says, so the preview and the PDF come from the same plan and positions are unit-tested in Rust.

### Screen

48. The **Designs** tab of Labels and cards (`/equipe/etiquetas/desenhos`, each design under its id, `novo` for a new one; `/equipe/etiquetas` opens it from part b on) lists each design's name, arrangement, symbology, font and size, state and use count, with the actions of item 22.
49. The **design editor** groups the settings as Arrangement and barcode, Text, and Elements, with a preview beside the form (below it on a phone): one page of the preferred sheet, or of the sheet chosen above the preview, filled with fictional sample Items whose values come from Fluent in the reader's language, drawn by Typst as SVG (`typst-svg`, the same version as `typst`), with the plan's warnings under it. Each element is a row with its parts, style, most lines and options; elements are added, removed and moved by buttons, `Alt+↑` and `Alt+↓`, and by dragging, as in the page builder. Without script every button posts the form and the page comes back with the change and a new preview, nothing saved; with script the preview follows each change. Item 25 applies.

### Koha switch

50. The switch reads `creator_layouts` rows whose `creator` is `Labels` and keeps each one's Koha number in `koha_keys`. `layout_name` is the name (a missing, long or taken name as item 29 says, "Koha layout N"); `printing_type` the arrangement; `barcode_type` the symbology, where `COOP2OF5` and `INDUSTRIAL2OF5` arrive as Code 39 and the report says so (those two come in part f); `scale_width` × 1,000 the barcode width and `scale_height` × 20,000 the bar height, rounded half away from zero; `text_justify` the alignment across, with top alignment; `guidebox` the outlines; `font` the family and the style of every element (`TR`, `TB`, `TI`, `TBI` Serif; `H`, `HB`, `HO`, `HBO` Sans; `C`, `CB`, `CO`, `CBO` Mono; `B` bold, `I` or `O` italic); `font_size` the size; line spacing 100. `units` and `start_label` are not brought: lengths belong to the sheet, and the starting position is chosen when printing.
51. `format_string` is read with Koha's grammar (`C4::Labels::Label::_get_text_fields` and `_get_barcode_data`): fields separated by commas, a double-quoted field being one element with several parts, a single-quoted text a fixed text, and `callnumber` read as `itemcallnumber`. Each token becomes a part by this table, and each element gets one line, except an element made of the title token, which gets two, without "…" (Koha's wrap keeps two lines for `title` and one for the rest). `oblique_title` makes italic the elements whose token is `title`, as Koha does; `callnum_split` splits an element that is the call number alone.

    | Koha tokens | Part |
    |---|---|
    | `branchname`, `homebranch_description` | Branch |
    | `title`, `245a` | Title |
    | `subtitle`, `245b` | Subtitle |
    | `author`, `100a`, `110a` | Main contributor |
    | `100d` | Contributor dates |
    | `itemcallnumber`, `callnumber`, `952o` | Call number |
    | `seriestitle`, `490a` | Series title |
    | `volume`, `490v` | Series numbering |
    | `place`, `260a`, `264a` | Place of publication |
    | `publishercode`, `260b`, `264b` | Publisher |
    | `publicationyear`, `copyrightdate`, `260c`, `264c` | Date of publication |
    | `pages`, `300a` | Extent |
    | `illus`, `300b` | Other physical details |
    | `size`, `300c` | Dimensions |
    | `isbn`, `020a` | ISBN |
    | `issn`, `022a` | ISSN |
    | `650a` | Subject |
    | `itemtype`, `itype` | Item type |
    | `location`, `location_description`, `permanent_location_description` | Location |
    | `ccode`, `ccode_description` | Collection |
    | `copynumber` | Copy number |
    | `stocknumber` | Accession number |
    | `barcode` | Barcode |

    A token with no row (for example `booksellerid`, or a MARC tag the table does not list) is left out, and the report lists it with the layout's number and name; a format string Koha itself cannot parse is reported whole. A layout that item 35 would refuse (a size or barcode setting out of range, or no element left for a layout that prints text) is not brought, and the report lists its number, name and reason. Run twice, the switch behaves as item 30 says.
52. On the copy, the 6 label layouts arrive (all Code 39 and Times Roman; five ask for an italic title, which reaches the two that print the `title` token); one token, `booksellerid`, is reported. The card layout is part d's.

### Proof

53. The oracle proof (a recorder run with `koha-shell`, reading only, with fictional values and records) records Koha's `CheckDigits('code_39')` and `CheckDigits('siret')` completions, `GD::Barcode::Code39` and `GD::Barcode::EAN13` patterns, and `_get_text_fields` with `_get_barcode_data` on a fictional MARC record and Item for every token of item 51; the replay checks that Elzevir's check characters and bars are Koha's and that each token's switched part reads the same text from the same record imported into Elzevir. Code 128 is checked against published examples and by scanning a rendered label back with `zbarimg`, as every symbology is. Printing proper (positions and scans of whole batches against Koha's PDFs) is part c's proof.

## 4. Source in Koha

- `C4::Labels::Label::draw_label_text` (one label per item, call number split when `callnum_split` is enabled) and `C4::ClassSplitRoutine::Dewey::split_callnumber`, with `t/Labels_split_ddcn.t`.
- The Typst template (doc 03, §3.4) replaces Koha's label creator (`labels/`: templates, profiles, and batches with PDF coordinates).
- Sheets and adjustments (section 2): `C4::Creators::Template` (`get_label_position`, `_conv_points`, `_apply_profile`), `C4::Creators::Profile`, `C4::Creators::Lib` (units), `labels/label-edit-template.pl`, `labels/label-edit-profile.pl`, `patroncards/edit-template.pl`, `patroncards/edit-profile.pl`, and `_calc_next_label_pos` in `labels/label-create-pdf.pl`.
- Label designs (section 3): `C4::Labels::Layout` and `C4::Creators::Layout` (defaults, `get_text_wrap_cols`), `C4::Labels::Label` (`_BIB`, `_BAR`, `_BIBBAR`, `_BARBIB`, `create_label`, `draw_label_text`, `_get_text_fields`, `_get_barcode_data`, `barcode`), `C4::Creators::Lib` (barcode, printing, font and justification types), `labels/label-edit-layout.pl`, the `ALT` branch of `labels/label-create-pdf.pl`, and the CPAN modules Koha calls: `PDF::Reuse::Barcode` (symbol geometry), `GD::Barcode::Code39`, `GD::Barcode::EAN13` and `Algorithm::CheckDigits` (`M43_001`, `M10_002`).

## 5. Parity

`livre` (labels are outside the required parity areas), with call-number splitting matching Koha. Evidence: unit tests in `elzevir-domain::labels` (cases from `t/Labels_split_ddcn.t`, also checked by running the Koha sub), in `elzevir-app::printing` (one label per item with a number), and in `elzevir-print` (PDF with a page per sheet, invalid template, template that tries to read a file, limit). `crates/elzevir-web/tests/staff_catalog.rs` covers bar link, session, PDF, header, selection order and duplication, with no printer. `crates/elzevir/tests/batch.rs` covers labels composed by Typst from sample catalog families. The template configuration is also tested.

Sheets and adjustments (section 2) are outside required parity too; the proof covers the geometry and the switch. Evidence planned per part: unit tests and `proptest` in `elzevir-domain` (an accepted sheet's boxes never leave the page or overlap, position *n* maps to its row and column, offset and creep move boxes as item 15 says, lengths read back from every unit to the same micrometre); store tests for the refusals, the in-use rule, the audit log and the permission's migration; web tests for the pages, the preview, CSRF and 403; screenshots on desktop and phone, light and dark; and the oracle proof: a recorder run with `koha-shell` inside a transaction undone at the end writes fictional templates and profiles (centimetres, millimetres, inches, points and agates, with offset and creep) and records Koha's `get_label_position` for every position of each, and the same rows switched into Elzevir give the same boxes within 1 µm when every length is in millimetres or centimetres, which are whole micrometres. A length in points, agates or inches may not be a whole micrometre (1 point is 352.7 µm, a creep of 0.004 inch is 101.6 µm); it is rounded when switched, so each rounded length summed into a box (margin, offset, and per column or row the size, creep and gap) may add half a micrometre more. The recording shows at most 6 µm at the far corner of a sheet in points, well under a printer dot (42 µm at 600 dpi). The copy's 7 templates (all in centimetres) were checked the same way, without keeping them in the repository: all 423 positions within 1 µm. Recorder `tools/koha-parity/print_positions.pl`, recording `crates/elzevir-store/tests/data/koha-print-positions-oracle.sql`, replay `crates/elzevir-store/tests/print_positions_oracle.rs`.

Label designs (section 3) are outside required parity as well. Evidence planned per part: unit tests and `proptest` in `elzevir-domain` for each encoder (check characters against published examples and against Koha, bars against `python-barcode`, refusals), for the design rules and wrapping (with a fixed-width measure), and for the plan (no line or bar leaves its label, the starting position and the alternating arrangement take the right boxes, alignment and the ascent rule of item 46); an `insta` snapshot of the factory design's plan; a PDF of the factory design compared with today's spine PDF (same lines on the same boxes); every symbology scanned back from a rendered label with `zbarimg`; store, web and screenshot tests as in section 2; and the oracle proof of item 53.

## 6. Edge cases

1. Two spaces after letters (`REF  x`): the first stays with the letters, as in Koha.
2. Slash in the middle (`869.3/A474d`): remove it and keep the number on one line (`869.3A474d`), as in Koha.
3. Number with surrounding spaces: trim before splitting.

## 7. Deviations

- Koha stores templates, printer profiles, and label batches in the database and builds PDFs from coordinates. Elzevir prints directly from the catalog selection and the Typst template defines the sheet, margins, and content.
- Koha offers other splitting methods (LCC, NLM, regular expression) and barcode label types. Elzevir uses the library's DDC split, and the item barcode appears when the template writes it.
- Elzevir trims the call number before splitting. Koha does not.
- Sheets (section 2): geometry is checked when saved (Koha accepts a column that starts off the page); lengths are whole micrometres instead of floats; agates are shown as points; a printer adjustment is not tied to one template, and a sheet names a default one; a row in use is retired instead of deleted.
- Label designs (section 3): elements come from a closed list instead of database columns and MARC tags, and `location` and `ccode` print names where Koha prints codes; lines per element are set by the design and measured with the font, instead of two for the title and one for the rest at an estimated column count; Liberation fonts are embedded instead of PDF core fonts; text alignment also places the barcode; the first line never rises above the label and nothing prints outside it; *barcode, then text* keeps the barcode inside the label (Koha draws that barcode upward from the top text margin, so on the copy's sheets its bars land above the label's top edge, as read in `C4::Labels::Label::_BARBIB` and `PDF::Reuse::Barcode`; the part c proof records it); EAN-13 computes and checks the check digit and is scaled like the other symbologies (Koha prints it at a fixed size); Code 39 modulo 10 keeps the number visible and refuses data with letters; Code 128 is added; a barcode that cannot be printed is reported instead of left blank.
