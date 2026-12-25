# Suggestions while typing

Status: roadmap item `W4-20`, second and third parts. Basis: Pass 3, document 31, section 3 (S-BAR-08); the measure [`T-MED-04`](../../performance/t-med-04-suggestions.md).

## In the top bar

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

## In the search of the OPAC

12. **Where.** In the search field of every page of the OPAC, for anyone, without a sign-in, in the Catalog scope. The scope of repositories suggests nothing.
13. **What.** Up to five titles, one per Work, then up to three agents and up to three controlled subjects, found as in item 2. A title shows its first contributor and date; an agent and a subject say what they are in words, for who does not know the icons.
14. **Only what the same visitor's search finds** ([opac-visibility.md](../catalog/opac-visibility.md), items 7 and 26 to 28). A hidden record is not suggested, nor an agent or a subject that only hidden records carry. A patron of an exempt category is suggested what they find, and no cache keeps that answer. The first twelve agents and the first twelve subjects that match are looked at, so when the public finds nothing by any of them, the rest is left to `Enter`.
15. **Choosing** a title opens its record; an agent or a subject opens the search for the records that carry it. The rest is as in the bar: items 3 to 6 and 8 to 11. What is suggested is no search made: it counts nowhere, not even among the [searches without result](../opac/searches-without-result.md).

Koha's OPAC suggests nothing while someone types, so nothing comes with the switch and there is no choice to make.

## In the search of patrons

16. **Where.** Only in the search field of the Patrons module, for who may search patrons there ([patrons.md](../circulation/patrons.md), item 10). Without the permission, or when the library turns it off, the server answers nothing. The choice is `staff.interface.patron_suggestions`, on at first, in the group "Staff interface" of the [policy choices](../operations/policy-choices.md) (item 72).
17. **What.** Up to ten patrons, in the order of the list. Every word typed starts a word of the name, the preferred name too, with case and accents ignored. Each one shows name, card number, category and, in a library with more than one branch, the branch, which the list below shows as well, and nothing else. A searchable additional field finds a patron only with `Enter`: here the name would appear without the word that found it. The middle of a word is also left to `Enter`, because no index holds it. An account limited to some branches is suggested only the patrons it sees ([staff profiles](../operations/staff-profiles.md), item 42b), as in the list, and nothing says that others exist.
18. **Choosing** opens the patron's record, which is recorded as every opening is (patrons.md, item 12), and needs what that opening needs. What is typed and what is suggested are not recorded, as the list itself is not. Anonymized patrons are never suggested.
19. **The rest is as in the bar:** items 3 to 6 and 9 to 11. A card that is read is sent whole, and with the list closed `↓` still goes to the first patron found.

Koha suggests patrons while someone types in the patron search and the checkout of its header (`PatronAutoComplete`, on at first): from the third character, up to ten, with card number, date of birth, address and branch. Elzevir does not bring that to the bar, where a patron's name could show on any screen and to accounts without the permission, and where a card is read. Date of birth and address stay on the record, where the opening is recorded: the patron list leaves them out for the same reason.

Tests: `crates/elzevir-store/tests/patron_names.rs` (who is suggested, by name alone; a patron of a branch out of sight, in `entries/suggestions.rs`), `crates/elzevir-web/src/bar_suggestions.rs` (scopes and texts that suggest nothing), `crates/elzevir/tests/entries/suggestions.rs` (through the server: titles, agents, subjects, variant forms, terms only for searching, no patron; the OPAC, without what is hidden; the search of patrons, for who may see them), `crates/elzevir/tests/opac_rules.rs` (no rule is given away, and what an exempt patron is suggested), `e2e/bar-suggestions.mjs` (keyboard, last answer, a simulated barcode reader in and out of the operation scopes), `e2e/patron-search-keys.mjs` (the list over the patrons found).
