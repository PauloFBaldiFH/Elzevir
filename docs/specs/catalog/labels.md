# Spine labels

> Status: task 5.6, part a (spine labels). Part b, patron cards, is in [patron-cards.md](../circulation/patron-cards.md). Basis: Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5 table, row 5.6), and [doc 02](../../architecture/02-implementation-approach.md) (Typst for printed documents).

## 1. Behavior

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

## 2. Source in Koha

- `C4::Labels::Label::draw_label_text` (one label per item, call number split when `callnum_split` is enabled) and `C4::ClassSplitRoutine::Dewey::split_callnumber`, with `t/Labels_split_ddcn.t`.
- The Typst template (doc 03, §3.4) replaces Koha's label creator (`labels/`: templates, profiles, and batches with PDF coordinates).

## 3. Parity

`livre` (labels are outside the required parity areas), with call-number splitting matching Koha. Evidence: unit tests in `elzevir-domain::labels` (cases from `t/Labels_split_ddcn.t`, also checked by running the Koha sub), in `elzevir-app::printing` (one label per item with a number), and in `elzevir-print` (PDF with a page per sheet, invalid template, template that tries to read a file, limit). `crates/elzevir-web/tests/staff_catalog.rs` covers bar link, session, PDF, header, selection order and duplication, with no printer. `crates/elzevir/tests/batch.rs` covers labels composed by Typst from sample catalog families. The template configuration is also tested.

## 4. Edge cases

1. Two spaces after letters (`REF  x`): the first stays with the letters, as in Koha.
2. Slash in the middle (`869.3/A474d`): remove it and keep the number on one line (`869.3A474d`), as in Koha.
3. Number with surrounding spaces: trim before splitting.

## 5. Deviations

- Koha stores templates, printer profiles, and label batches in the database and builds PDFs from coordinates. Elzevir prints directly from the catalog selection and the Typst template defines the sheet, margins, and content.
- Koha offers other splitting methods (LCC, NLM, regular expression) and barcode label types. Elzevir uses the library's DDC split, and the item barcode appears when the template writes it.
- Elzevir trims the call number before splitting. Koha does not.
