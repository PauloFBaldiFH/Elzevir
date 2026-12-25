# Showcases of what is borrowed and held (v0)

> Status: v0, item `W4-11` (PR 5) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: the Showcase block of the [page builder](../interface/page-builder.md) (item 33), the [cover carousel](cover-carousel.md), [policy choices](../operations/policy-choices.md) and [LGPD](../circulation/lgpd.md). Based on Koha 26.05.06.

What others read is the oldest advice a library gives. The count is made over everyone, and no title says who took it.

## 1. What is counted

1. **Two uses.** *Most borrowed*: the loans made, at the desk, on site, by SIP2 or by any other way, each once; a renewal is the same loan. *Most held*: the holds placed that wait, are set aside or were filled; a hold that was given up does not count.
2. **The period**: the last 1, 3, 6 or 12 months, by the day of the loan or of the hold.
3. **At least three people.** A title counts only when three patrons or more took part, so that one loan, or one person who takes the same book every week, reveals nobody. A loan that ended keeps its patron only when the patron keeps a reading history ([LGPD](../circulation/lgpd.md)); without a patron, each loan counts as one person. The numbers are shown nowhere: in a small town, a number that grows on the day someone leaves the library would tell what they took.
4. **Once a day.** The count is made when it is first asked for in the day and kept until the next. A loan never moves the order at once. Nothing is stored, and no table has it.

## 2. Where it shows

5. **The page.** `GET /popular`, "Most popular", exists when the library chooses it: `catalog.portal.popular_titles`, under Administration > What the public does not see, off in a new library as in a new Koha. The OPAC bar then links to it. Without the choice the address answers 404.
6. **What it lists**: the first 50 titles the public sees, as the results page draws them, with their covers and whether there is an available item. A hidden title is not there and its place is taken by the next one.
7. **Choosing.** Loans or holds, the period (three months at first) and the library: where the loan was made, or where the hold is picked up. With one library there is no such choice. A value the page does not know shows the page as it starts.
8. **In the showcases.** "Most borrowed" and "Most held", each with its period, are sources of the Showcase block, whether the library has the page or not: whoever writes the page chooses. The rules of the block hold: a title needs a cover and a usable item. "See all" leads to the page, when the library has it.
9. In the document of a page the source is `{"kind": "borrowed", "months": 3}` or `{"kind": "held", "months": 3}`.
10. With no title the page says so, and the showcase is left out for readers, as any other.

## 3. Switching from Koha

11. `OpacTopissue` on brings the page; off leaves it out.

## 4. Edge cases

1. One patron borrows a book eight times: it is not counted. Two others borrow it once: it counts, with ten loans.
2. Three loans ended with no patron kept may be of the same person: nobody can know it any more, the visitor included.
3. The last day of the period is a day that the month does not have: the count starts on the last day of that month.
4. A title is deleted during the day: it leaves the page at once, because the index no longer has it.

## 5. Origin in Koha

- `opac-topissues.pl` and `C4::Circulation::GetTopIssues`, preference `OpacTopissue`.

## 6. Deviations and choices

- **The loans of the period.** Koha's page counts all the loans a title ever had, among the titles *catalogued* in the last months. A reader who asks for "the last 3 months" means the loans.
- **A minimum of people, and no number.** Koha shows any title with one loan or more, with its count.
- **Holds.** Koha has them in a staff report alone.
- **No filter by item type.** The page has one short list; the search has the facets.
- "Who took this also took" is not here on purpose: it would cross the readings of people.

## 7. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
