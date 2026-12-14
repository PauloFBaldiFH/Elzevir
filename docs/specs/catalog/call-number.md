# Suggested call number (v0)

> Status: v0, task 2.16. Basis: [items](items.md), [complete BIBFRAME](complete-bibframe.md), item 10 (Cutter is the item part of the call number, outside the ontology classes), and doc 04 (Palotina: DDC and PHA table). Task criterion: **the field suggests the author's Cutter from the configured table. The cataloger confirms or changes it**.

## 1. Behavior

### The table

1. The author table (Heloísa de Almeida Prado's PHA table or a Cutter-Sanborn table) is copyrighted and **does not ship with Elzevir**. Each library provides its own copy as a text file and references it in the data directory's `elzevir.toml`:

   ```toml
   [call_number]
   author_table = "tabelas/pha.txt"   # relativo ao diretório de dados
   ```

   Without the key, there is no suggestion. An unknown key, a missing file, or a table with no entries prevents `serve` from starting and produces the error message.
2. Each line follows one printed line: `entrada número` (`Assi 848`), `número entrada` (`  848     Assi`, as printed by Cutter-Sanborn), or the PHA line `entrada número entrada` (`Lent 589 Leo`). A tab or `;` can separate parts. Accept a comma only when adjacent to the number (`Sampaio M.,184`). Ignore blank lines and lines starting with `#`. Accept a BOM and Windows line endings. Limits: 8 MiB, 100 000 lines, 512 bytes per line.
3. At startup, the server reports the entry count and lists lines it could not parse, out-of-order numbers (numbering is decimal: `1, 11, 111, 112, 12` compare as text), and duplicate entries (first wins), so they can be checked against the book.

### Author notation

4. Follow the explanation in the PHA table, the same rule as the Koha Nexus Cutter Calculator: use the entry **immediately preceding** the name alphabetically (a name before all entries for its letter takes the first), the capitalized surname initial, the number, and the title initial.
5. Compare names in lowercase, without accents, using only letters, digits, and single spaces. Read `M'` and `Mc` as `Mac`. Join prefixes `van der`, `van den`, `van de`, `de la`, `de las`, `de los`, `von der`, `von`, and `la`, `le`, `les`, `du`, `des`, `van`, `ten`, `ter`, `del`, `della`, `delle`, `di`, `da`, `de`, `dos`, `das`, `do`, `lo`, `el`, `al` to the next word (`La Fontaine` → `lafontaine`). Remove the apostrophe (`O'Donnel` → `odonnel`).
6. The main entry determines the lookup: person or family (`Sobrenome, Prenome`) by name, organization, event, or jurisdiction by the first word. Without a main entry, use the first word of the title after the article and omit the title initial.
7. Derive the title initial from the Instance's title proper (before ` : ` and ` / `) after removing the initial article (`o`, `a`, `os`, `as`, `um`, `uma`, `uns`, `umas`, `the`, `an`, `el`, `la`, `los`, `las`, `lo`, `le`, `les`, `un`, `une`, `il`, `gli`, `der`, `die`, `das`, `ein`, `eine`, and `l'`). A title initial `l` becomes uppercase `L` to distinguish it from digit 1.

### The suggestion

8. The suggested call number is the Work's primary classification (DDC in Palotina), author notation, and from the 2nd edition onward `N. ed.` (read from the start of the edition statement). `Assis, Machado de` + *Dom Casmurro*, 2. ed., in 869.3 → `869.3 A848d 2. ed.`.
9. The item grid shows the suggestion above the rows with the table entry that supplied the notation. A new row with an otherwise empty call number begins with the suggestion in italics until saved or changed. A new row after a filled row still copies the call number from above ([items](items.md), item 19).
10. Without a table, an entry for the name's letter, or a leading letter in the name, show no suggestion and leave the grid as before.

## 2. Source in Koha

- Koha has no author table. `cataloguing/value_builder/callnumber.pl` builds the call number from classification. Notation comes from the Koha Nexus Cutter Calculator (`KohaEasy::Cataloguing::Rules::notation`), which follows the PHA table explanation.

## 3. Parity

`livre`: interface and configuration. Koha Nexus Cutter Calculator options (omit the title letter, item, fixed main entry, read table from PDF) are deferred.

Tests: `crates/elzevir-domain/src/call_number.rs` (table and notation), `crates/elzevir-app/src/call_number.rs` (suggestion), `crates/elzevir/src/config/mod.rs` (`elzevir.toml`), and `crates/elzevir-web/tests/staff_catalog.rs` (grid).
