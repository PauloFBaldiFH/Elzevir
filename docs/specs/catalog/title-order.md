# Ordering titles without the initial article (v0)

> Status: draft, item `W3-14` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), finding P2-BUS-01. Part 1: the key, the migration and the lists. Part 2: the index, the reports and the export. Criterion: **a list with titles in Portuguese, English and Spanish is ordered as a printed catalog, and the MARC round trip keeps the indicator**.

"O cortiço" stands under C in every printed catalog. Here it stood under O, because the sort key ([listing](listing.md), item 7) read the title from its first letter.

## 1. Behavior

1. **The key skips the initial article.** Every list ordered by title uses one function of the title, the characters to ignore and the languages of the Work. What is shown does not change: only the order.
2. **Where the number of characters comes from,** in this order:
   1. what a cataloguer said in the form, `0` included ("A to Z" stands under A);
   2. the count the source record brought, when it is not `0` and ends where a word begins;
   3. the initial articles of the first language of the Work that has a list here;
   4. none: the title is ordered from its first letter.
3. **A `0` from a source is not an answer.** MARC21 gives `0` both to a title without an article and to one nobody counted. In the records of the fixtures, each of the 15 different titles in Portuguese that begin with an article and bring `0` is of the second kind. The list of articles decides for them.
4. **A count that ends inside a word is not used** ("Seminário…" with `3`), nor one as long as the title or longer. The list of articles decides.
5. **The articles** are lists by language, in one place of the domain: Portuguese, English, French, Spanish and German. A language without a list has no article skipped, because "a" is a word in more languages than it is an article in.
6. **An article alone** ("O", "The") is the title, and is not skipped.
7. **Quotes and brackets before the article** do not hide it: "[O] cortiço" and "“O cortiço”" stand under C.
8. **The Hub** has its own count, from the uniform title (`130` first indicator, `240` second indicator). A Hub made from a stored Work takes the Work's. Without one, the language of the record that made the Hub decides only when that record has the same title: the language of a translation says nothing of the original ("As You Like It" in a Portuguese record keeps its "As"). What is decided is kept as the Hub's count, so its key does not change with each Work that joins it.
9. **Editing.** A title that changes forgets the count, which was of the old one, and the list of articles decides until somebody says another. A Work whose languages change gets its key again.
10. **Finding is not ordering.** The Hub a record joins, the duplicates and the covers are still found by the whole title: "O cortiço" and "Cortiço" are different titles.
11. **A link to a family** names the family (`/equipe/acervo?at=w12`, `h5` for a Hub) and not its title, because only the store knows where the title stands. When the family is no longer there, the listing opens at its first page.
12. **The migration** reads the counts again from the stored source records, for the titles that still are the record's, and puts every Work and Hub in order. The bin keeps the count of what it holds.

## 2. Origin in Koha, and the differences

- `Koha::SearchEngine::Elasticsearch` cuts the sort field by the indicator (`nonfiling_characters_indicator`), whatever it says: a wrong count cuts a word, and a `0` leaves the article.
- Items 2 to 4 go further, with the articles of the language. Ordering lists is an area of improvement, not of parity ([doc 04](../../architecture/04-decisions.md), §2). MARC export is a parity area: the indicator of a source record goes out as it came in.

## 3. Edge cases

1. A diacritic written as a character of its own in the source: the count was made on the source's characters and may end one short here. Item 4 decides.
2. "L'été": the article ends at the apostrophe, straight or curly.
3. "Los Angeles" in Spanish: item 2.1, the cataloguer says `0`.
4. A Work in two languages: the first with a list.
5. A source with a blank or non-numeric indicator: as `0`.
