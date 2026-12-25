# Suggestions while typing in the top bar

Status: roadmap item `W4-20`, second part. Basis: Pass 3, document 31, section 3 (S-BAR-08); the measure [`T-MED-04`](../../performance/t-med-04-suggestions.md). The suggestion of patrons in the search of the Patrons module, and the one of the OPAC, are the third part.

The bar shows, under its field, titles, agents and subjects that begin with what is being typed. It is a help and never a step: whoever ignores it types and presses `Enter` as before. The bar also receives barcodes, and a lost reading at the desk is worse than any missing help, so every rule below gives way to the reading.

1. **Where.** Only in the Catalog and Authorities scopes. The operation scopes, Patrons, Repositories, "Go to" and the others suggest nothing, and the server answers nothing for them, whatever asks.
2. **What.** In Catalog, up to five titles, one per Work, then up to three agents. In Authorities, up to four agents, then up to four controlled subjects. Every word typed starts a word of the title, or of the heading or one of its variant forms, with case and accents ignored, also when the library does not complete the words of the search box ([search.md](../catalog/search.md), item 5a). A title shows its first contributor and date; an authority shows its number of Works. The icon says what each one is.
3. **From when.** From the third character, and only when the text has a letter: a barcode, a card number and an ISBN made of digits suggest nothing. The browser asks after a pause of 180 milliseconds in the typing.
4. **Only the last answer counts.** A new character, another scope, `Enter`, or leaving the field drops the question on its way and closes or replaces the list.
5. **`Enter` sends what was typed**, unless an arrow key marked a suggestion. The list never marks one by itself. Typing any character takes the mark away, so a reading that arrives while a suggestion is marked is sent whole.
6. **Choosing.** `↓` and `↑` walk the list and pass by the text typed, `Enter` or a click opens the suggestion, `Esc` closes the list and keeps the text. A title opens its family in the catalog; an authority opens the Works that name it, as its row in the list of authorities does ([authorities.md](../catalog/authorities.md), item 38).
7. **No patron, ever.** The answer comes from the catalog's index and the authorities' index, which hold no patron.
8. **What is not suggested.** A term kept only for searching ([authorities.md](../catalog/authorities.md), item 63). A record hidden from the public is suggested here, as the staff listing shows it.
9. **Failures.** Without script, without the index, or with a slow server, there is no list and the search works as before.
10. **Screen readers.** With the list open the field is a combobox; the number of suggestions is announced once, the marked one is read, and the focus never leaves the field.
11. **Nothing is kept.** What is typed is not stored or counted, and the account chooses nothing here.

Koha suggests only patrons while someone types (`PatronAutoComplete`). Elzevir does not bring that to the bar, where a patron's name could show on any screen and to accounts without the permission; it belongs to the search of the Patrons module (third part).

Tests: `crates/elzevir-web/src/bar_suggestions.rs` (scopes and texts that suggest nothing), `crates/elzevir/tests/entries/suggestions.rs` (through the server: titles, agents, subjects, variant forms, terms only for searching, no patron), `e2e/bar-suggestions.mjs` (keyboard, last answer, a simulated barcode reader in and out of the operation scopes).
