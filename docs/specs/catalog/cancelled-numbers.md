# Cancelled and wrong numbers (v0)

> Status: v0, item `W4-12` (PR 1b) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [MARC21 mapping](marc21-mapping.md), [complete BIBFRAME](complete-bibframe.md), item 29, [search](search.md) and [Koha preferences](../migration/koha-preferences.md). Based on Koha 26.05.06.

Some books are printed with a wrong ISBN, and a publisher sometimes gives one number to two books. The cataloger records such a number apart from the right one, and whoever has the book in hand types the number that is printed.

## 1. Behavior

1. **What they are.** A cancelled or wrong number of an Instance is a `bf:identifiedBy` statement with a `bf:Isbn` or a `bf:Issn` and its `bf:status` from the Library of Congress list `mstatus`: `cancinv` (cancelled or invalid) or `incorrect`. It is not one of the Instance's identifiers: it does not match records on import, find a cover, open a record by its number or go to a citation.
2. **From MARC21.** `020 $z` is a cancelled ISBN, `022 $z` a cancelled ISSN and `022 $y` an incorrect one, as in the conversion of the Library of Congress.
3. **To MARC21.** Each goes back to its subfield. One that did not change keeps its field, beside the right number or apart from it; a new one goes in a field of its own.
4. **Records already here.** The numbers of the records kept as they came are read once, on the update.
5. **Search.** With `cancelled_numbers = true` in `[search]` of `elzevir.toml`, the search boxes of the staff, the OPAC and the API find a record by them, with or without hyphens, after the record whose right number it is and before those that only have the words. `false` is the default, as in Koha.
6. **In the form** they are rows of the Identifiers section, as every other statement of the Instance.
7. **Switching from Koha.** `SearchCancelledAndInvalidISBNandISSN` becomes `cancelled_numbers`.

## 2. Edge cases

1. A number without a value gives nothing, and stays in the source record.
2. A number of another agency (`016 $z`) and one of `024 $z` stay in the source record.
3. The advanced search by ISBN and the record matching read only the right numbers.

## 3. Origin in Koha

- `SearchCancelledAndInvalidISBNandISSN`, in `Koha::SearchEngine::Elasticsearch::QueryBuilder` and the index mappings of `isbn-all` and `issn-all`.

## 4. Deviations and choices

- **A key of the installation, not a choice of the desk.** It says how the index is asked, beside `complete_words`, and takes a restart as that one does.

## 5. Parity

`livre`. Exit class N2.
