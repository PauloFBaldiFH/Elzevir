# The library's own style

> Status: v0, item `W7-18` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md), with the block of HTML of the [page builder](page-builder.md), item 38. Decided in [ADR 0046](../../adr/0046-controlled-extension-points.md), items 7 to 9 (Paulo, 2026-12-24). It completes [appearance](appearance.md), whose checked choices stay the first way to change the face of the OPAC.

A library that has its own colors and letters, on its walls and on its site, wants the catalog to have them too. Koha lets it write any CSS (`OPACUserCSS`), which can also hide a fine, cover a button, or load a file from a server that then learns who reads what, and which breaks when Koha changes its pages. Here the library writes CSS over a **published list of parts**, the server reads it and writes it again from what it understood, and whatever is not in the lists is left out and told line by line.

## 1. Behavior

### Where it reaches

1. **The public pages only.** The home, the results, a record, the branches, the lists, the news and pages, the reading lists, the shelf, the most used titles, the titles asked for, the issues of a serial, the citation, and the pages that say that something was not found or was withdrawn. Each of these pages asks for the style by itself; a page that does not ask never has it.
2. **Never elsewhere.** The staff pages, the sign-in, the patron's account and everything in it, the forms that ask for data or consent, and the page of maintenance do not load it. The home has the sign-in panel in it: it is not a part (item 4), so no rule reaches it.
3. **A file of the server.** The style is served at `/library-style.css` and never written in the page, so the page security policy (`default-src 'self'`) stays as it is.

### What is written

4. **Parts.** A rule names one or more parts, separated by commas, each alone or with `:hover`. There are 22, listed in `library_style::PARTS` and on the page that writes the style, each with a sentence that says what it is: `page`, `header`, `site-name`, `footer`, `footer-link`, `home-heading`, `home-block`, `news-item`, `new-title-card`, `results-count`, `result-card`, `result-title`, `result-details`, `record-title`, `record-card`, `record-label`, `record-value`, `record-link`, `reading`, `reading-title`, `reading-heading`, and `reading-link`.
5. **A promise.** The server translates each name into what finds the part in its pages, so a change of the pages does not break a library's style. Taking a name away, or changing what it means, asks for a note in the release and a way for the old name to go on working.
6. **What has no name.** The availability of a copy, a content warning, a refusal, a form, a button, and the sign-in are in no part. Where one of them is drawn on a part, it keeps its own color, background, letters, and size, whatever the part was given.
7. **Properties.** By kind, and each part takes some of the kinds:
   - text: `color`, `font-family`, `font-size`, `font-style`, `font-weight`, `letter-spacing`, `line-height`, `text-align`, `text-decoration`, `text-transform`;
   - background: `background-color` (or `background` with a color), `background-image`, `background-position`, `background-repeat`, `background-size`;
   - border: `border` and its four sides, `border-radius`, `box-shadow`;
   - space: `margin`, `margin-top`, `margin-bottom`, `padding` and its four sides.
   The page takes the background alone, since what is written on it is of the other parts. The header takes no space, since it stays over the page while it scrolls.
8. **No way to hide or to cover.** No property takes a part out of its place, over another, or out of sight. The values have limits for the same reason: letters from 12 to 64 pixels, space from 0 to 64, borders to 8, a shadow at most 16 pixels away. The color of a text and of a background is opaque.
9. **No address outside.** An image is one the library sent, by its address `/media/{id}`. There is no `@import` and no `@font-face`: a font is one that the reader's computer has, and the list always ends with one that every browser has.
10. **`@media`.** With the theme (`prefers-color-scheme: light` or `dark`), the width of the page (`min-width`, `max-width`), or both with `and`. The theme follows the reader's choice on the page over the one of the system, as the pages do.

   The style is written again from what each value means, so no text of the library reaches the page as it was typed. A style has at most 64 KB.

### Writing it

11. **The page.** `GET /equipe/admin/estilo`, in the Portal hub, has the text, the parts with what each takes, and an example. "See it first" keeps what was typed as a draft, "Publish" shows it on the public pages from the next one opened, and "Take it off the pages" removes it.
12. **Permission.** Its own, `opac_style`, "Library's own style", which the appearance does not include ([staff profiles](../operations/staff-profiles.md), item 43v). Each change goes to `audit_log`, with the length of the style and not its text, and shows in the History of the appearance.
13. **What the page tells.** Every piece left out, with its line, what was written, and why. A **sample** in a frame, with every part, a warning and an availability, in the light and in the dark theme, with invented texts. And the parts that would be **hard to read**: the contrast of the text with what is behind it, in each theme, in each width a rule names, and under the pointer.
14. **It warns and does not refuse.** A contrast under 4.5 to 1 (WCAG 2.2, level AA), or a text over an image, is told in a sentence and can be published. When a style colors only one of the two themes, the other is compared too, which is where most mistakes are.
15. **History.** Each style published is kept, with who and when, up to 50. Opening one puts it back in the form, and nothing changes until it is published again. The text is kept as it was typed (`library_style.sql`), and read again each time the server starts, so a stricter reading reaches the styles of before. The images named by any of them are kept by the hourly run ([news and pages](news-and-pages.md), item 19).
16. **Nobody is locked out.** `/sem-estilo` opens the OPAC without the library's style in that browser, for a year, and `/com-estilo` brings it back. Both are at the foot of the pages while there is a style, and work typed in the address bar when the foot cannot be read. The answer is a cookie that says only that.

## 2. Edge cases

1. A rule that names a part and something that is not one applies to the part, and the other name is told.
2. `result-card .availability`, `*`, `body`, `:root`, `result-card::after` and `result-card:has(...)` are not parts, and nothing of their rules enters.
3. `</style><script>` in the text gives an empty style and one line told.
4. `u\72l(...)`, `@\69mport` and the other ways to disguise a name are read as the browser reads them, and refused by what they mean.
5. `font-size: 0`, `margin: -1rem` and `color: transparent` are left out.
6. A text that ends before its brace keeps what was complete, as a browser does.
7. Two people write at the same time: the second to send is told, with the text kept in the form.
8. An empty style published is no style.
9. A background made white with nothing said of the dark theme: the texts of the card are told for the dark theme.
10. A patron opens the account from a page with a style: the account has none.
11. Someone without the permission gets the page that explains the refusal.

## 3. Origin in Koha

`OPACUserCSS`, in `doc-head-close.inc`, written in the page after Koha's own styles, on every page of the OPAC, the account and the sign-in too. `opaclayoutstylesheet` and `OpacAdditionalStylesheet`, the address of a file.

## 4. Parity

`livre` (interface).

## 5. Deviations and choices

- Koha takes any CSS, on every page. Here a closed list, on the public pages (ADR 0046, alternative C).
- A Koha's `OPACUserCSS` does not come by itself: its selectors name Koha's pages. The switch lists it for review ([appearance](appearance.md), item 9).
- JavaScript of the library does not come (ADR 0046).

## 6. Out of this version

- Fonts sent by the library.
- A style per branch.
- The Koha style beside the editor for whoever is moving from Koha.
