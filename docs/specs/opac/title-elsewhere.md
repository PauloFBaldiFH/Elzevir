# The same title in other places (v0)

> Status: v0, item `W4-11` (PR 7) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [search and record](search-and-record.md), [full text](full-text.md) and [appearance](../interface/appearance.md). Based on Koha 26.05.06.

A visitor finds the title, and every copy is on loan. Another library may have it, or a shop, or a digital collection.

## 1. Behavior

1. **On the record.** The page of a record has "Search elsewhere" among its tools, a menu with one link for each place the library chose. Each looks for the title and its first author there.
2. **A closed list**: WorldCat, Google Scholar, BookFinder, Open Library, Google Books and Internet Archive. A place enters by a change in Elzevir, with its address checked.
3. **Only by the click.** The page asks nothing of those places: no picture, no script. Who follows a link sends them the title, and the browser does not say which page it came from.
4. **A new library** starts with the first four, as a new Koha.
5. **Where it is set**: "Search elsewhere" on the Appearance page, with its permission and its History. With no place ticked, the menu is gone. A change shows at the next request.
6. A place is written by its own name in every language.

### Switching from Koha

7. The links of `OPACSearchForTitleIn` whose address is of a place on the list tick that place. When they are the four of a new Koha, nothing changes. An empty preference brings an empty choice.
8. A link to any other place is left out, and the report of the switch counts them, without the address.

## 2. Origin in Koha

- `OPACSearchForTitleIn` and `C4::Output::parametrized_url` (`{TITLE}`, `{AUTHOR}`, `{ISBN}`, `{ISSN}`, `{CONTROLNUMBER}`, `{BIBLIONUMBER}` and the OCLC number), in `opac/opac-detail.pl`.
- `OPACMySummaryHTML`, the same kind of links in a column of the patron's loans and reading history.

## 3. Deviations and choices

- **A list, not HTML.** Koha puts on the page what the library writes, which can be any script. Here nothing the library writes reaches the page as HTML.
- **Title and first author together** where the place has one field for everything. Koha sends only the title there.
- **In the account, by the record.** Koha repeats links in a column beside each loan. Here each title of the account leads to its record, whose tools have the places, the reference and the ways to carry it away; a column of links on every line would push the due date off a telephone's screen.

## 4. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
