# Patron cards

> Status: task 5.6, part b (patron cards). Part a, spine labels, is in [labels](../catalog/labels.md), with the print engine (embedded Typst). Based on Koha 26.05.05 and [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5 table, row 5.6).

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

## 2. Origin in Koha

- `patroncards/create-pdf.pl` (one card per patron, from the batch, list, or selected patrons) and `C4::Patroncards::Patroncard::_draw_barcode` (Code 39 with `*`).
- The Typst template (doc 03, §3.4) replaces Koha's card creator (`patroncards/`, with templates, profiles, layouts, and images in the database).

## 3. Parity

`livre` (patron cards are outside required parity). Evidence:

- unit tests in `elzevir-domain::labels`: Code 39 bars and rejection of character values it cannot encode. The table was checked against the `python-barcode` library, and a printed card was scanned back with `zbarimg`;
- tests in `elzevir-app::printing`: card data;
- tests in `elzevir-print`: 10 per sheet and the limit;
- `crates/elzevir/tests/patrons.rs` against the server: search link, record button, permission, PDF, duplicate patron, rejections;
- the template configuration test.

## 4. Edge cases

1. The same patron twice in the list: one card.
2. Patron without a given name: the name is just the surname.

## 5. Deviations

- Koha stores card layouts, images, and batches in the database and allows Code 39 with a check digit (`CODE39MOD`, `CODE39MOD10`) and other types. Elzevir prints directly from search or the record in plain Code 39, and the Typst template defines the rest of the design.
