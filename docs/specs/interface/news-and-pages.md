# News and pages

> Status: v0, task 9.1 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, gap G6, inventory item A25). Part a: the content, its permission and the staff editor. Part b: news and pages on the OPAC and the staff home. Part c: images kept by the server. Part d: the Koha switch of `additional_contents`. Part e (appearance: logo, colors, home page blocks and the new titles strip) has its own specification, [appearance](appearance.md). Based on the [noticeboard](noticeboard.md), which stays as it is. Criterion: **the 16 rows of the oracle copy arrive as news and pages, or are listed with the reason, and expired and future news are hidden as in Koha for the same day**.

The library publishes news (dated announcements, such as a holiday closing or a new service) and pages (lasting texts, such as the loan rules or the opening hours) without writing code. The noticeboard keeps its short notes without a title or dates; news and pages are a separate kind of content, with a title, a formatted text and, for news, the days it is visible.

**What the oracle copy has** (counted on 2026-12-05, counts only): 16 rows in `additional_contents`, all with one `default` text: 2 news (one for the OPAC, one for the staff), 8 pages (3 for the OPAC, 3 for both, 2 for the staff) and 6 HTML blocks. No row has a branch; both news are published with no expiry. Two pages carry 29 images written into the HTML (`data:`, up to 6.8 MB per page), and four carry 89 images from other sites; one page has a frame and three have tables. The longest text, without its markup, has 81,234 characters.

## 1. Behavior

### The content (part a)

1. **Kinds.** A content is either a **news item** or a **page**.
2. **Fields.** Every content has the fields below; its title and text may also be written in other languages ([the language of each visitor](../opac/language.md), item 16):
   - a title of 1 to 250 characters, with spaces at the ends trimmed and no control characters;
   - a text of 1 to 200,000 characters in Markdown (item 9), with spaces at the ends trimmed;
   - an audience: the staff interface, the OPAC, or both (Koha's `staff_only`, `opac_only` and `staff_and_opac`);
   - a branch, or every branch (Koha's empty `branchcode`);
   - a position, empty or a whole number from 1 to 9,999, which orders contents before their dates (item 16);
   - the staff account that changed it last, and when, in the library's time zone.
3. **Dates of a news item.** A news item has a publication day, which the form fills with today, and may have an expiry day. It is visible from the publication day to the expiry day, both included, by the library's calendar day. An expiry before the publication is refused. A page has no dates: it is visible while it exists, as in Koha.
4. **Status.** On a given day a news item is **scheduled** (publication after today), **published**, or **expired** (expiry before today). The staff list shows the status; the OPAC and the staff home show only published news.
5. **Limit.** The institution holds at most **5,000 contents**. The next one is refused with a message.
6. **Permission.** Writing news and pages needs a new permission, **news and pages** (Koha `tools.edit_additional_contents`). Migration 108 gives it to every account and profile that has administration, so no one loses what they could do, as with the split of 8.1b ([staff profiles](../operations/staff-profiles.md), item 10). `elzevir init` and `elzevir add-staff` give it along with administration. The Koha switch gives it to whoever Koha lets edit additional contents (staff profiles, item 17).
7. **Commands.** `content.save` creates a content or changes one with the version it read (`row_version`); a version that changed meanwhile is refused, and the form keeps what was typed. `content.remove` removes one, with its version. Both go to `audit_log` with the person who ran them. A branch that does not exist is refused.
8. **Staff pages.**
   - `GET /equipe/conteudo` lists news and pages in two tables. A news row has the title, audience, branch, publication and expiry days and the status; a page row has the title, audience, branch and its OPAC or staff address. Each title opens the form. "+ News" and "+ Page" open an empty form.
   - `GET /equipe/conteudo/nova?kind=news|page` and `GET /equipe/conteudo/{id}` open the form; `POST /equipe/conteudo` creates, `POST /equipe/conteudo/{id}` saves, and `POST /equipe/conteudo/{id}/remover` removes, after a second click. Every `POST` carries the session CSRF token.
   - The form has a **Preview** button that shows the text as the reader will see it, rendered by the server with the same rules (`POST /equipe/conteudo/previa`, an HTML fragment).
   - Every page needs the news and pages permission: without it, 403. An unknown content gives 404, and an unknown `kind` gives 400.
   - The staff bar links the list from the administration menu for whoever has the permission.

### Calendar closure suggestion (IA10a)

On the News tab, staff with both the news and pages and the circulation policy permissions
can choose a branch, a first day and an optional last day. The existing
new-news GET accepts `closure_branch`, `closed_from` and `closed_through`.
It requires an active session and current grants, and only reads data.
Keep the ordinary new form independent of the calendar.

- The first day must be today or later in the library time zone. Check
  every date of the inclusive interval, at most 31 days, against the branch
  calendar. A missing branch, open exception, open day or invalid range
  cannot produce a proposal. Never infer a reopening date.
- Use the branch name only in the plain title. Localized body text uses
  dates alone. No holiday titles, internal notes, patron data, generated
  markup or provider calls. Start with the selected branch and OPAC,
  publication today, expiry on the last closure day.
- Show an editable suggestion and identify the calendar as its source.
  Use the normal Preview, Cancel and Save actions. The suggestion is a
  snapshot. Ask the editor to verify it before saving. Require a review checkbox in this initial
  form so Enter cannot publish an untouched suggestion by accident.
  This is an interaction safeguard. Only the normal
  authorized CSRF-protected save can publish. Neither preparation nor
  preview creates a record or alters the calendar.

### The text (part a)

9. **Markdown.** The text is CommonMark with tables, strikethrough and the notices of GitHub Flavored Markdown ([page builder](page-builder.md), item 31). The server turns it into HTML when a page is built, with these rules, so the stored text can never bring a script or a style into a page:
   - HTML written in the text is shown as text, never as markup;
   - a link keeps its address only when it is `http`, `https`, `mailto` or `tel`, or a path of the same site (it starts with one `/`); any other link becomes its text alone;
   - an image is shown only when its address is a path of the same site, such as an image the server keeps (part c); otherwise it becomes a link to the address with the image's description, since the page security policy loads images only from the server itself, and an outside image would tell a third party who reads the page;
   - a heading in the text starts at the second level (`#` is `<h2>`), since the page's own title is the first.
10. **Search.** In Koha neither the OPAC nor the staff search finds news or pages. Since task 9.13, part h, the OPAC search finds published OPAC pages and shows them in a "Library pages" box above the results ([page builder](page-builder.md), item 34); news, drafts, staff pages and area entries are still not searched.

### Where they appear (part b)

11. **On the noticeboard.** Published news are shown on the home page's noticeboard ([noticeboard.md](noticeboard.md)), as notes of their own, before the library's notes. A news note has the "News" type, its title, its publication day and the first 280 characters of its text as plain text (Markdown marks removed, cut at a word, with "…" when cut), and "Read" opens the whole news item. It never shows the author. On the OPAC, the board shows up to 6 published news whose audience includes the OPAC, in the order of item 16, then its OPAC notes as before; "All news" beside the board's title opens `/news` when there is at least one. The fixed welcome note appears only when there are neither news nor notes. News are written in their own form (items 1 to 8), never through the note form, and the board's limit of 50 notes does not count them.
12. **Branch.** A news item or page of one branch is shown only to a signed-in patron of that branch (their home branch). A content for every branch is shown to everyone. This is Koha's rule with `OPAC_BRANCH_DEFAULT` unset.
13. **News pages.** `GET /news` lists every published OPAC news item the reader may see (items 11 and 12), with its whole text. `GET /news/{id}` shows one. A news item that is scheduled, expired, for the staff only or for another branch gives 404.
14. **OPAC pages.** `GET /page/{id}` shows a page whose audience includes the OPAC, for the reader's branch (item 12); otherwise 404. Under the board, the OPAC home links every page the reader may see, in the order of item 16; with none, the list is left out. Elzevir's OPAC has no footer, so the home is where pages are found.
15. **Staff.** The staff home's noticeboard shows, before the notes, up to 6 published news whose audience includes the staff interface, as in item 11, whatever the staff member's branch; "Read" opens `GET /equipe/noticia/{id}`, and "Edit" opens the news form for whoever has the news and pages permission. Under the board, the staff home links every page whose audience includes the staff interface. `GET /equipe/pagina/{id}` shows such a page to every staff member, whatever their branch. Both staff pages give 404 for what the staff home would not show.
16. **Order.** Contents with a position come first, by position; then the rest. Within each group, news go from the latest publication day to the earliest, pages by title; equal ones by their number, the earliest first. This is Koha's order (`number`, then `published_on` descending); Koha leaves equal rows to the database, and the oracle's MySQL returns them in the order they were written, which the recorded proof of section 4 checks.

### Images (part c)

17. **Upload.** The form has "Add image": the server keeps a PNG, JPEG, GIF or WebP image of up to 5 MiB, recognised by its first bytes, never by its name or the type the browser declares, and the form adds `![Image description](/media/{id})` to the text where the cursor is, with the description selected so it can be typed over. SVG and anything else are refused, since SVG can carry a script, and so is an image that declares more than 10,000 pixels on a side or 40 million in all, the limit of the [covers](../catalog/covers.md), since a small file can hold one that no phone can open. The institution keeps at most 10,000 images. `POST /equipe/conteudo/imagem` takes the image and the form token, needs the news and pages permission, and answers JSON: `{"markdown": "..."}`, or `{"error": "..."}` with 413 for a file too big and 422 for another kind of file or a full store. Without JavaScript the button is not shown.
18. **Serving.** `GET /media/{id}` answers the image with its media type, `X-Content-Type-Options: nosniff` and a cache of one year (an image never changes; a new upload is a new image). An image is the same for the OPAC and the staff interface, and it needs no session, like the page that shows it. An unknown image gives 404. A picture that only [restricted pages](../opac/restricted-pages.md) show follows them (item 5 there).
19. **Kept once.** An image is kept by its SHA-256, so the same image uploaded twice is kept once and gets the same address. The server's hourly run removes an image that no content mentions (`/media/{id}` in any text, or in an earlier version of a page, [page builder](page-builder.md), item 35) and that was uploaded more than a day ago, so an image uploaded into a form not yet saved survives. The images are kept in the database, so the backup carries them.

### The Koha switch (part d)

20. **What comes.** `switch-from-koha` and `migrate-koha` read `additional_contents` and `additional_contents_localizations`, after the branches and staff accounts. Category `news` becomes news and `pages` becomes pages, when the location is `staff_only`, `opac_only` or `staff_and_opac`. The publication and expiry days, branch and author come along; the author is the staff account made from the patron in `borrowernumber` (by its login), or none. The position comes from `number`: Koha allows 0 and negative numbers, which sort first, so when the lowest number that comes is below 1 every number is moved up by the same amount until it is 1, which keeps Koha's order; a number above 9,999 becomes 9,999. The Koha `id` is kept at the edge (`koha_keys`, kind 7, migration 110), never in the content.
21. **Language.** The switch brings one text for each content, its main one ([the language of each visitor](../opac/language.md), item 16): the localization in the language given with `--lang` (`en` or `pt-BR`; the system's, as for `elzevir init`, without it) when there is one, else `default`, else the first by language code. The texts of the other languages come beside it (that specification, item 25), and the report counts those that do not.
22. **HTML to Markdown.** Koha stores HTML from its editor. The switch reads it as a browser does (entities, unclosed paragraphs, items and cells) and turns paragraphs, line breaks, bold, italics, links, lists, headings, block quotes, horizontal rules, tables and images into Markdown; anything else keeps its text, such as `details`, `span` and `font`. Text that Markdown would read as a mark stays text: `*`, `_`, `[`, `]`, `<`, `|`, `~`, `` ` `` and `\` are escaped everywhere, and `#`, `>`, `-`, `+`, `=` and `1.` only where they would start a block. A link keeps its address when it is `http`, `https`, `mailto`, `tel` or a path of the same site, and becomes its text otherwise. An image written into the HTML (`data:`, base64) becomes an image the server keeps (part c) when it is a PNG, JPEG, GIF or WebP of up to 5 MiB; an `http` or `https` image becomes a link with its description, by item 9; any other image leaves its description. Scripts, styles, frames, objects, forms, `svg`, `math` and `template` are dropped with their content, and every attribute but a link's address and an image's address and description. The report counts what was dropped, by kind, without copying any content.
23. **What stays behind.** Category `html_customizations` (OPAC blocks such as `OpacMainUserBlock` and `opacheader`) comes as home page blocks or is listed by [appearance](appearance.md), item 13. Location `slip` (news printed on the checkout slip) is outside this version. A news item without a publication day, or that expires before it, is left behind, since Koha never shows it. So is a row whose branch did not come, and one whose text is empty or longer than 200,000 characters once turned into Markdown. A row with an empty title takes the first 80 characters of its text. Each row left behind is counted in the report by category and location, with the reason.
24. **Again.** Running `migrate-koha` again replaces the contents that came from Koha (by Koha id) and leaves the ones the library wrote in Elzevir; an image already kept is not kept twice (item 19). The contents and their images are written in one command, so a refusal (more than 5,000 contents or 10,000 images) writes none.

## 2. Edge cases

1. A title of 251 characters, an empty text, a position of 0 or 10,000, and a 5,001st content are refused with the field and the reason.
2. A news item whose expiry is today is still visible today and hidden tomorrow; one published tomorrow is hidden today. Days are civil days in the library's time zone, never UTC.
3. Two staff members open the same news item; the second to save is refused because the version changed, and keeps what they typed.
4. `<script>alert(1)</script>` in the text appears as that text, escaped; `[x](javascript:alert(1))` shows `x` without a link; `![logo](https://example.org/a.png)` becomes a link.
5. A branch removed after its news were written is refused by the database, since a content refers to it.
6. A signed-in patron of branch A does not see branch B's news on the home page or by `/news/{id}`.
7. Removing a content that someone else removed first gives 404.
8. An image of 5 MiB and one byte, a text file renamed `.png`, and an SVG are refused with the reason.
9. The switch of a dump without `additional_contents` (Koha older than 24.05) reports zero rows and does not fail.
10. A news text of 1,000 characters shows on the board as its first words up to 280 characters, ending in "…"; one of 280 characters or fewer shows whole, without it. Markdown marks, links and images leave only their text in the excerpt.
11. A seventh published OPAC news item is not on the board but is on `/news`.
12. A PNG renamed `.jpg` is kept as a PNG; a JPEG sent with the type `image/svg+xml` is kept as a JPEG; an SVG named `.png` is refused.
13. An image removed from the only text that mentioned it stays for a day, then goes; a removed image's address gives 404.
14. A Koha page of 6.8 MB, most of it images written into the HTML, comes as a short Markdown text and its images, each kept once; a value of a dump larger than 16 MiB is refused with its place in the file.
15. Koha numbers 0 and 1 come as positions 1 and 2; a news item expiring before its publication day and a row for the checkout slip stay behind, counted.
16. `<p>2026. Ano</p>` stays a paragraph, not a list; `<a href="javascript:x()">clique</a>` leaves `clique`; `<script>` and `<iframe>` leave nothing.

## 3. Origin in Koha

- `Koha::AdditionalContents::search_for_display` and `get_public_query_search_params` (visibility by `published_on`, `expirationdate`, location, branch and language, and the order), `Koha::AdditionalContent::translated_content` (the localization or `default`), `Koha::AdditionalContent::is_expired`.
- `tools/additional-contents.pl` (the editor, with permission `tools.edit_additional_contents`), `opac/opac-main.pl` and `opac-main.tt` (news on the OPAC home, `news_id`), `opac/opac-page.pl` and `tools/page.pl` (pages, which check location and branch but not dates).
- Tests: `t/db_dependent/Koha/AdditionalContents.t`.

## 4. Parity

`livre` (interface). The visibility of news by day (items 3, 12 and 16) follows Koha and is proved on the oracle in part d: for the same day, the news the OPAC home shows in Koha and in Elzevir are the same, in the same order. The proof is recorded: on the oracle, inside a transaction undone at the end, fictional news with every case of days, positions, locations and branches are added; Koha's `search_for_display` gives the order the OPAC and staff homes show, and the rows are dumped as SQL. A test switches that dump into Elzevir and finds the same news in the same order, for the same day (`crates/elzevir-store/tests/data/koha-contents-oracle.sql`).

## 5. Deviations and choices

- Koha shows a news item by its id (`opac-main.pl?news_id=`) even when it is scheduled or expired. Elzevir answers 404, so a news item is never public before its day.
- Koha stores HTML; Elzevir stores Markdown and renders it with the rules of item 9, so no content can carry a script, as the page security policy requires.
- Koha keeps a text per language, and so does Elzevir ([the language of each visitor](../opac/language.md), items 16 to 21).
- Elzevir refuses an expiry before the publication; Koha accepts it and never shows the news.

## 6. Out of this version

- The OPAC branch selector (`OpacNewsLibrarySelect`).
- The RSS feed of news (`opac-news-rss.pl`) and the author's name on the OPAC (`NewsAuthorDisplay`).
- News on the checkout slip (`slip`).
- Fetching outside images into the server during the switch; they stay links (item 22).
