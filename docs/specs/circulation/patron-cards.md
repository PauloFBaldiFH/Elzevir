# Patron cards

> Status: task 5.6, part b (patron cards), in section 1; task 9.14, part d (library images and card designs), in section 2, from the [study](../../architecture/labels-and-cards-study.md) Paulo approved on 2026-12-11. Part a of task 5.6, spine labels, and parts a to c of task 9.14 (sheets, printer adjustments, label designs and label batches) are in [labels](../catalog/labels.md), with the print engine (embedded Typst). Based on Koha 26.05.05 and [doc 03](../../architecture/03-reconstruction-strategy.md) (rows 5.6 and 9.14).
>
> Task 9.14d is delivered in parts: d1 the card design rules and the card plan (in `elzevir-domain`), d2 library images (storage, refusals and the Images tab), d3 card designs (storage, refusals, the factory design and the printable flag of additional patron fields), d4 the Card designs tab and editor without script, with the preview, d5 the editor's script (live preview), and d6 the switch of Koha's card layouts and images with its report. Printing cards through designs, card batches and the oracle proof are part e.

## 1. Behavior

1. `GET /equipe/leitores/carteirinhas?leitor=…` downloads `carteirinhas.pdf` with one card per supplied patron, in supplied order, without duplicates. It requires circulation or patron permission, as does patron search. The limit is 50 cards at a time, the same as search. More are rejected (413). No patron or a nonnumeric value gives 400. If none of the patrons exists or all were anonymized, return 404. A missing patron among others is skipped.
2. **Card data:** name (given name and surname), card number, category, home branch, last date of enrollment (formatted in the interface language), and card number as a barcode. These are the data already shown in the search list, without CPF, contact details, or address.
3. **Barcode:** Code 39, the default type for Koha cards, with `*` at the beginning and end. It encodes digits, uppercase letters, spaces, and `- . $ / + %`. A card number with any other character (lowercase, accented) is printed without bars and shows only the written number.
4. **Editable template:** as with labels, Typst composes the card from a `.typ` template. The default is an A4 sheet with 10 cards measuring 85.6 × 54 mm (credit card size), in 2 columns and 5 rows, each with a thin cutting border. Branch at the top, then name, category, and expiry, then barcode with the number below. To change it, the library copies the template and points to it in `elzevir.toml`:

   ```toml
   [printing]
   patron_cards = "modelos/carteirinhas.typ"
   ```

5. The template receives in `sys.inputs.data` the `cards` list (each with `name`, `surname`, `first_name`, `cardnumber`, `category`, `branch`, `expires`, and `bars`, the bar and space widths in narrow modules, starting with a bar) and `texts`, the surrounding labels in the interface language (`cardnumber` and `expires`). Label rules also apply: no files, packages, or date, and only Typst fonts.
6. **Where to print:** patron search lists have a link to print cards for every patron found, and the patron record has a button for that patron's card.

## 2. Library images and card designs (task 9.14, part d)

A **card design** says what a patron card shows and where: lines of text read from the patron, the card number as a barcode, and library images such as a logo, each placed at a typed position on the card. A design describes no paper, so one design prints on any cards sheet ([labels](../catalog/labels.md), section 2), as a Koha patron card layout does. **Library images** are pictures the library uploads for its designs (Koha's `creator_images`). Like sheets and label designs, both are library settings with no BIBFRAME class (implementation rule 4), and the patron data they print is read through the app layer behind the access boundary. Until part e, the cards of section 1 still print through the Typst template; part d delivers the images, the designs, their editor with its preview, the factory design and the switch.

### Library images

7. A library image has a **name** (1 to 100 characters, unique among images ignoring case), a state (in use or retired, [labels](../catalog/labels.md), item 18), its **file**, and what Elzevir reads from the file when it is uploaded: the type (PNG or JPEG), the size in bytes and the size in pixels.
8. **Upload.** A file is accepted when it is at most 1 MiB, decodes as a PNG or JPEG image whatever its name says, and is 1 to 4,000 pixels each way. The file is kept as uploaded: Koha converts every image to PNG and stores at most 2 MiB (with a larger file it shows the error and stores the image anyway). A library keeps at most 50 images, retired ones included; Koha's `ImageLimit` (5 on the copy) becomes this fixed limit. A refusal says which rule failed, and the name typed stays in the form.
9. An image can be renamed, given a new file (the same checks; designs that use it print the new file from then on), retired, brought back and deleted. A card design that places an image makes it in use: deleting it is then refused with the number of designs ([labels](../catalog/labels.md), item 19), while retiring keeps those designs working. Koha deletes an image any layout names, and those cards then print without it. Every change goes through the writer thread and the audit log, which records the image's name, type and sizes, not its bytes.
10. **The Images tab** of Labels and cards (`/equipe/etiquetas/imagens`, each image under its id, `nova` for a new one) lists each image as a thumbnail with its name, type, size in pixels and in kilobytes, state and use count, with the actions of [labels](../catalog/labels.md), item 22. The file is served at `/equipe/etiquetas/imagens/{id}/arquivo` with its own type, to staff with the Labels and cards permission only, and with `X-Content-Type-Options: nosniff`.

### The design

11. A card design has a **name** (1 to 100 characters, unique among card designs ignoring case), an optional **description** (at most 500 characters), a state ([labels](../catalog/labels.md), item 18), an optional **preferred sheet** (a cards sheet, offered first by the preview and by printing in part e), the **display unit** for its lengths (millimetres, centimetres, inches or points, as sheets, [labels](../catalog/labels.md), item 9), and these settings:
    1. **Side**: front or back. Printing (part e) pairs a front design with an optional back one for card printers that print both sides, and mirrors the columns of a back on sheets printed on both sides, as Koha's `page_side` does.
    2. **Card outlines**: whether the PDF draws each card's edge in a thin red line, for trial prints (Koha's guide box).
    3. **Guide grid**: whether the PDF draws a grid over each card, a line every millimetre (every tenth of an inch when the display unit is inches or points) with stronger lines every fifth and tenth, and the card's size written in its corners, for placing elements on a test print (Koha's guide grid draws a line every unit of the layout, so every point or every centimetre).
    4. **Date language**: the language dates are written in (item 14), English or Portuguese (Brazil), or the language of whoever prints (the default).
12. **Elements.** A design has 1 to 20 elements, drawn in their order, so a later one prints over an earlier one: at most 12 **text** elements (Koha allows 3), at most one **barcode** and at most 4 **images** (Koha allows 2). Every element has a **position**, two lengths measured from the card's top-left corner: across to its left edge, and down to its top (for a text element, down to the first line's baseline). The sheet's padding does not move elements, as Koha's card drawing ignores its text margins. An element may stand partly outside the card; what falls outside is not printed (item 19).
13. **A text element** is one or more lines of text, with:
    1. 1 to 6 **parts**, joined with a space; a part with no value is left out, and an element whose parts are all empty prints nothing;
    2. a **font** and **size** (the closed list and the range of [labels](../catalog/labels.md), item 32.4 and 32.5), a **style** (regular, bold, italic or bold italic) and a **line spacing** in percent of the size, from 80 to 300 (Koha's is 120, its `leading`);
    3. a **width**, a length, or none for "up to the card's right edge"; the text wraps between words within it, measured with the font's real advance widths, and a word longer than a line is broken where it reaches the edge;
    4. an **alignment** within that width: left, centre or right;
    5. the **most lines**, 1 to 4: text beyond the last line is dropped, and the last line ends with "…" when the element asks for it.
14. **Parts** come from a closed list, each read from the patron as the patron record shows it:

    | Part | Value |
    |---|---|
    | Given name, Surname | the patron's, as registered |
    | Full name | given name and surname, as section 1, item 2 writes it |
    | Card number | the patron's card number |
    | Category | the name of the patron's category |
    | Home branch | the name of the patron's home branch |
    | Enrolled on, Expires on | the date of the last enrolment and of expiry, written in the design's date language (`12/03/2027` in Portuguese, `3/12/2027` in English) |
    | Additional field | the value of one additional patron field marked **printed on cards** (item 15), a list field by its option's label, a date field as a date; several values joined by a comma |
    | Fixed text | typed in the design, 1 to 200 characters |

    The CPF, the address, the telephones, the e-mail addresses, the date of birth, the notes and every other patron datum are not in the list, so no design can print them: a card stays within the access boundary of section 1, item 2. Koha's layout text names any column of `borrowers`, which `C4::Patroncards::Lib::get_borrower_attributes` reads by building its query from those names.
15. **Printed on cards.** An additional patron field ([additional patron fields](patron-attributes.md), item 1) gains the setting **printed on cards**, off by default and for every field the switch brings (Koha has no such setting). Only a field with it on is offered as a part; turning it off, or deleting the field, is refused while a card design prints the field, with the designs' names.
16. **A barcode element** prints the patron's card number with a symbology of [labels](../catalog/labels.md), items 40 to 43 (Code 39 by default, the type of section 1, item 3), with:
    1. a **width** in thousandths of the card's width, from 100 to 1,000 (Koha's `width_scale`, 0.8 by default), the quiet zones included;
    2. a **bar height** in thousandths of the card's height, from 20 to 1,000 (Koha's `height_scale`, 0.01 by default, is a share of the card's height that Koha's symbol multiplies by 20, so its 0.01 is a bar height of 200);
    3. whether the **number** is printed under the bars (Koha's `text_print`), in Liberation Mono at half the bar height, as on labels ([labels](../catalog/labels.md), item 44).

    Its position places the top-left corner of the bars. A card number the symbology refuses prints the card without bars, and the print report of part e lists it, as for labels.
17. **An image element** places a library image (item 7) by its top-left corner at a **height**, a length; its width follows the image's proportions, as Koha's does. The patron's photo (Koha's `patronimages` source) is not offered: it comes in a later part with its own consent rule under the LGPD (study decision 5).
18. A design is refused when its name is empty, too long or another card design's ignoring case; its description is too long; it has no element or more elements of a kind than item 12 allows; a number of items 13 or 16 is outside its range; a length is negative or above 1 metre; a text element has no part or more than 6, or a fixed text that is empty or longer than 200 characters; a part names an additional field that is not printed on cards or no longer exists; an image element names no image or a deleted one, or has a height of zero; or its preferred sheet is a labels sheet. A refusal names the setting or the element and keeps every value typed.
19. **The card plan** is one pure domain function, like the label plan ([labels](../catalog/labels.md), item 47): from the cards sheet with its printer adjustment, the design, the starting position and each card's values, it gives every card's page and box and, for each element, its lines (font, style, size, baseline position and text), bars (position, module width, bar height and widths) or image (position and size), with the outlines and the grid when the design asks for them. Elements are clipped to the card box. Its warnings are a barcode refused, a text cut, an element wholly outside the card, and a narrow bar under 0.19 mm. The built-in Typst program draws the plan as PDF and as SVG, reading the images as in-memory files by name; it still sees no disk, package or clock. Part d plans fronts from position 1 for the preview; back sides, duplex and printing are part e's.

### Factory design, new designs, in use

20. **Factory design.** "Patron card" places today's card (section 1, item 4) as elements, so part e can print the cards of section 1 through it without changing their look: the home branch in bold at the top, the full name in bold below it, the category and the expiry date on the next line, and the card number in Code 39 centred at the bottom with the number under the bars, in Serif (Liberation Serif, which replaces the template's Libertinus Serif), with outlines on, preferred sheet "A4, 10 ID-1 cards" ([labels](../catalog/labels.md), item 13) and positions in millimetres. Its name comes from Fluent in the reader's language, as factory sheets' names do. The `[printing] patron_cards` Typst file (section 1, item 4) stays an override for libraries that set one.
21. A **new design** starts as front, outlines and grid off, millimetres, the date language of whoever prints, and three elements: Full name (Serif 10 points, bold) at 3 mm and 6 mm, Card number (Serif 8 points) at 3 mm and 11 mm, and a Code 39 barcode of width 800 and bar height 200 with its number at 3 mm and 14 mm.
22. Retiring, bringing back, deleting and the audit log follow [labels](../catalog/labels.md), items 18 to 20. Nothing names a card design in part d, so a design can always be deleted; once part e's printing defaults name one, deleting it is refused as for label designs. A design that names a sheet as preferred makes that sheet in use, and one that places an image makes the image in use (item 9).
23. Images and card designs are not in the catalog search, for the reason of [labels](../catalog/labels.md), item 26.

### Screens and permission

24. Images and card designs need the **Labels and cards** permission ([labels](../catalog/labels.md), item 21). The editor's preview prints only fictional sample patrons, so designing a card needs no patron permission; printing real cards (part e) does.
25. The **Designs** tab of Labels and cards gains a second list, **Card designs** (`/equipe/etiquetas/carteirinhas`, each design under its id, `nova` for a new one), with each design's name, side, preferred sheet, element counts (text, barcode, images) and state (and, once part e's printing defaults name card designs, their use count), and the actions of [labels](../catalog/labels.md), item 22. The tab bar gains **Images** (item 10).
26. The **card editor** groups the settings as Card (side, outlines, grid, unit, date language, preferred sheet) and Elements, with a preview beside the form (below it on a phone): one page of the preferred sheet, or of the cards sheet chosen above the preview, filled with fictional sample patrons whose values come from Fluent in the reader's language (with a sample value for each additional field printed on cards), drawn as SVG from the card plan, with the grid always drawn and the plan's warnings under it. Each element is a row with its kind, position and settings; elements are added (text, barcode, image), removed and moved by buttons, `Alt+↑` and `Alt+↓`, and by dragging the rows, as in the label editor. Positions are typed; dragging elements on the preview is a later part. Without script every button posts the form and the page comes back with the change and a new preview, nothing saved; with script the preview follows each change and changing the unit converts the lengths shown. [Labels](../catalog/labels.md), item 25 applies.
27. The additional patron fields page ([additional patron fields](patron-attributes.md), item 3) gains the **printed on cards** box, with the patrons permission, as the field's other settings.

### Koha switch

28. The switch reads `creator_images` and the `creator_layouts` rows whose `creator` is `Patroncards`, and keeps each row's Koha number in `koha_keys` (two new kinds). Run twice, it follows [labels](../catalog/labels.md), item 30. An image comes first, so the layouts can name it: `image_name` is the name (a missing, long or taken name as [labels](../catalog/labels.md), item 29 says, "Koha image N"), `imagefile` the file. An image item 8 refuses (too large, not a PNG or JPEG Elzevir can decode, too many pixels, or past 50 images) is not brought, and the report lists its number, name and reason.
29. A card layout's `layout_name` is the name (as item 28 says, "Koha layout N"), and `layout_xml` is read as Koha's `XML::Simple` writes it: `page_side` (`F` front, `B` back), `guide_box`, `guide_grid`, `units` (Koha's five units, read with the factors of [labels](../catalog/labels.md), item 27; agates shown as points), the `text` elements in their order (each a text then its attributes), the `barcode` element and the `images`. The design's preferred sheet is the first Koha card template brought (by number) and, with none, the factory "A4, 10 ID-1 cards": Koha measures positions up from the card's bottom edge, so the switch needs that sheet's card height (*H*) to measure them down from the top. Elements arrive in the order Koha draws them: the barcode, then the images, then the texts.
    1. **Text.** Koha's text is split on spaces as Koha splits it: a word holding `<column>` becomes that column's part and nothing else of the word (Koha replaces the whole word with the value, so `(<cardnumber>)` prints without its brackets), and the other words, joined by single spaces, become fixed texts between them. Columns map to parts: `firstname` Given name, `surname` Surname, `cardnumber` Card number, `categorycode` Category, `branchcode` Home branch, `dateenrolled` Enrolled on, `dateexpiry` Expires on; any other column is left out and the report lists it with the layout. `font` gives the font and style ([labels](../catalog/labels.md), item 50), `font_size` the size, line spacing 120, most lines 4, no "…". `llx` is the position across and *H* − `lly` the first baseline down. `text_alignment` `L` arrives as left with no width; `C`, `R` and `J` arrive as centre, right and left in a width up to the card's right edge, and the report counts them, since Koha places such lines by a rule section 6 records.
    2. **Barcode.** `type` the symbology (`COOP2OF5` and `INDUSTRIAL2OF5` as Code 39, reported, as for label layouts); `width_scale` × 1,000 the width and `height_scale` × 20,000 the bar height, rounded half away from zero, each empty value read as Koha's default (0.8 and 0.01); `text_print` whether the number prints; `llx` across, and down *H* − (`lly` + 29 *s*), where *s* is `height_scale` × *H*: Koha draws a Code 39 block 38 units of *s* tall from `lly`, its bars from 9 to 29 units (`PDF::Reuse::Barcode`, as on labels). A layout without a barcode element brings none. `EAN13` arrives as EAN-13 and is reported, since Koha's card drawing prints no bars for it (`C4::Patroncards::Patroncard::_draw_barcode` knows only the Code 39 and 2 of 5 types).
    3. **Images.** An image whose `image_source` is `creator_images` places the image of that `image_name` when it arrived; `Dx` is its height in points (Koha rounds it up), `Tx` across and *H* − (`Ty` + height) down. An image whose source is `patronimages`, or names an image that did not arrive, is left out and reported; `none` brings nothing.

    A layout that item 18 refuses after this (for example with no element left) is not brought, and the report lists its number, name and reason.
30. On the copy, both images arrive (PNG, 136 and 37 KB, used by no layout), and the one card layout arrives (front, in centimetres, no outlines and no grid): two text elements in Times Roman 7 points, left aligned, each a fixed caption and patron parts (given name and surname; card number), and a Code 39 barcode with Koha's default scales and no number under it. Its preferred sheet is the copy's one card template (5 × 13 cards of 3.21 × 2.13 cm). Card batches are part e's.

### Proof

31. Part d's evidence is the switch test above, unit tests and `proptest` of the card plan (no element leaves its card once clipped, positions read back in every unit, the barcode and lines where items 13 and 16 put them), an `insta` snapshot of the factory design's plan, a PDF of the factory design compared with today's card PDF (same data on the same cards), store and web tests as for label designs, and screenshots. The oracle proof that a switched layout prints its texts, barcode and images where Koha prints them, with the scans of Koha's and Elzevir's PDFs, is part e's, with card printing, as part b's text proof moved to part c.

## 3. Origin in Koha

- `patroncards/create-pdf.pl` (one card per patron, from the batch, list, or selected patrons) and `C4::Patroncards::Patroncard::_draw_barcode` (Code 39 with `*`).
- The Typst template (doc 03, §3.4) replaces Koha's card creator (`patroncards/`, with templates, profiles, layouts, and images in the database).
- Library images and card designs (section 2): `patroncards/image-manage.pl` and `C4::Patroncards::Lib` (`put_image`, `get_image`, `rm_image`, `get_borrower_attributes`, `text_alignment`, `leading`), `patroncards/edit-layout.pl` (the `layout_xml` document and its limits of 3 texts and 2 images), `C4::Patroncards::Layout`, `C4::Patroncards::Patroncard` (`draw_text`, `draw_barcode`, `_draw_barcode`, `draw_image`, `draw_guide_box`, `draw_guide_grid`), the image steps of `patroncards/create-pdf.pl`, `C4::Creators::Lib` (units, fonts, alignments, barcode types), and the `creator_images` and `creator_layouts` tables.

## 4. Parity

`livre` (patron cards are outside required parity). Evidence:

- unit tests in `elzevir-domain::labels`: Code 39 bars and rejection of character values it cannot encode. The table was checked against the `python-barcode` library, and a printed card was scanned back with `zbarimg`;
- tests in `elzevir-app::printing`: card data;
- tests in `elzevir-print`: 10 per sheet and the limit;
- `crates/elzevir/tests/patrons.rs` against the server: search link, record button, permission, PDF, duplicate patron, rejections;
- the template configuration test.

Library images and card designs (section 2) are outside required parity as well; the evidence planned per part is item 31.

## 5. Edge cases

1. The same patron twice in the list: one card.
2. Patron without a given name: the name is just the surname.

## 6. Deviations

- Koha stores card layouts, images, and batches in the database and allows Code 39 with a check digit (`CODE39MOD`, `CODE39MOD10`) and other types. Elzevir prints directly from search or the record in plain Code 39, and the Typst template defines the rest of the design.
- Library images and card designs (section 2): images are kept as uploaded (PNG or JPEG, at most 1 MiB and 4,000 pixels each way, 50 in all) instead of converted to PNG under `ImageLimit`, and an image in use cannot be deleted; a design holds up to 12 texts and 4 images instead of 3 and 2, and positions are measured down from the card's top-left corner; text parts come from a closed list instead of `borrowers` columns, so no design can print the CPF, address, contacts or date of birth, the category prints its name where Koha prints its code, and dates are written in the design's language where Koha prints them as stored (`2027-03-12`); a text wraps in a width it is given, measured with the embedded font, and is cut after the most lines it asks for, instead of wrapping in the card's width less the position (which Koha compares in mixed units) for as many lines as it takes; a centred or right-aligned line is placed in its width, where Koha centres on the card's middle shifted by a mix of the text's `llx` and `lly` in two units, and moves right-aligned lines by half the card's distance from the page's left edge (`C4::Patroncards::Lib::text_alignment`); the guide grid is drawn every millimetre or tenth of an inch instead of every unit; the patron's photo is left for a later part; EAN-13 and the other symbologies of labels print bars on cards, where Koha's card drawing prints none for EAN-13.
