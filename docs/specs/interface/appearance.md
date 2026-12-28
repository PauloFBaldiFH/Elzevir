# Appearance

> Status: v0, task 9.1, part e, of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, gap G6, inventory item A25). Part e1: the library's name, logo and color. Part e2: the home page blocks that Koha's HTML customizations fill. The welcome on the staff sign-in page was added on 2026-12-06 (item 14). The OPAC background and the browser icon were added on 2026-12-21, at Paulo's request (items 15 to 21). The strip of new titles moved to task 9.12 (cover carousel) on 2026-12-06: the oracle copy's carousel is drawn by Koha Nexus, not by Koha. Based on [news and pages](news-and-pages.md), whose editor, images and switch the blocks reuse. Criterion of 9.1: **the 16 rows of the oracle copy arrive as news, pages and home page blocks, or are listed with the reason**.

Elzevir serves libraries of every size, many of them small, with one person who is not a designer and a slow connection. So the library changes its face without writing CSS, HTML or code: it gives its name, sends its logo, picks one color from a short list, and writes its home page blocks in the same Markdown as news and pages. Every color on the list was checked for contrast in the light and dark themes, so no choice can make the OPAC hard to read. Nothing here is specific to one library: the product ships with no name, logo, color or text of any institution.

## 1. Behavior

### Name, logo and color (part e1)

1. **What the library sets.** The institution has one appearance:
   - a **name**, empty or 1 to 80 characters, with spaces at the ends trimmed and no control characters;
   - a **logo**, empty or an image the server keeps (item 4);
   - an **accent**, one of the colors of item 3, *teal* by default;
   - a **background** of the OPAC pages, *dots* by default (items 15 to 18);
   - a **browser icon**, empty or an image the server keeps (items 19 to 21);
   - the **languages of the OPAC** ([language](../opac/language.md), item 15);
   - what **search engines** are told ([found by search engines](../opac/found-by-search-engines.md), items 10 to 12).
2. **Where it shows.**
   - The OPAC bar and the staff bar show the logo and the name in place of Elzevir's mark and name, linking to their home as before. With a name and no logo, the name shows alone; with a logo and no name, the logo shows with the name "Elzevir" as its text alternative; with neither, the bars stay as they are. A long name is cut with "…" on a narrow screen, and its whole text stays in the link's title.
   - The browser tab reads "page · name" in both interfaces, and "page · Elzevir" without a name.
   - The browser tab shows the browser icon; without one, the logo; without either, Elzevir's mark (item 19).
   - The accent colors the OPAC only: its links, buttons, search field and the home carousel ([cover carousel](../opac/cover-carousel.md), task 9.12). The staff interface keeps its domain tones (catalog, circulation, patrons, administration), which tell a staff member where they are.
3. **Accents.** The list is fixed: *teal*, *blue*, *indigo*, *violet*, *rose*, *orange*, *amber*, *green* and *graphite*. Each is a set of design tokens (`--elzevir-color-primary`, `--elzevir-color-primary-text` and the catalog tone with its soft and border shades) with a light and a dark value, written once in `elzevir.css`. A test reads them there and checks, in both themes, a contrast of at least 4.5:1 (WCAG 2.2, level AA, for normal text) between the accent and every page background it is drawn on, between the text on an accent button and the button, and between the accent and its soft shade. A color the library would type freely could fail this, so there is no free color.
4. **Logo.** The form has "Send logo": the server keeps a PNG, JPEG, GIF or WebP image of up to **1 MiB**, recognised by its first bytes, as the images of news and pages ([news and pages](news-and-pages.md), items 17 and 18), and served at the same `/media/{id}` address. The limit is lower than theirs because the logo is loaded with every page, and many readers come from a phone on a slow connection. SVG is refused, since it can carry a script. "Remove logo" takes it away. The bars draw it at most 40 pixels high and 200 wide, keeping its proportions. The hourly run that removes unused images (item 19 there) keeps the logo, the background image and the browser icon.
5. **Permission and commands.** Changing the appearance needs **portal and appearance** ([staff profiles](../operations/staff-profiles.md), item 43d) (Koha `parameters.manage_sysprefs`). `appearance.save` sets the name and accent with the version it read (`row_version`); a version that changed meanwhile is refused, and the form keeps what was chosen. `appearance.logo` keeps an image and makes it the logo, in one command; `appearance.remove_logo` takes it away. Each goes to `audit_log` with the person who ran it.
6. **Staff page.** `GET /equipe/admin/aparencia` shows the form: the name, the accents as a group of choices, each with a sample of its color and its name, the current logo with "Send logo" and "Remove logo", and a preview of the OPAC bar. `POST /equipe/admin/aparencia` saves the name and accent, `POST /equipe/admin/aparencia/logo` takes the logo file (`multipart/form-data`) and `POST /equipe/admin/aparencia/logo/remover` removes it. Every `POST` carries the session CSRF token. Without administration every one of them gives 403. The staff bar links the page from the administration menu for whoever has administration.
7. **Stored once.** The appearance is one row of the `appearance` table (migration 111). A server reads it when it starts and again after each change, so every page shows the current one without reading the database on each request.

### OPAC background

15. **Drawings.** The background of the OPAC pages is one of a fixed list of drawings: *dots* (the grid of dots the OPAC always had, the default), *plain* (no drawing), *waves*, *shelf* (two shelves of books), *reading* (books, glasses, cups and lamps in line), *letters*, *leaves*, *stars* (constellations), *hills*, *tiles* (after Portuguese tiles), *contours* (map lines), *aurora* (soft patches of color) and *confetti*. Each is painted with the library's accent (item 3) and a second hue taken from it, in the light and dark themes, so the background follows the color the library picked. The files are part of the binary, at most 25 KB each, and the browser keeps them. The staff interface keeps its dots: the background, as the accent, belongs to the OPAC.
16. **The library's own image.** The form has "Send background": a PNG, JPEG, GIF or WebP picture, recognised by its first bytes, of up to **12 MiB**, at least 600 pixels on its shorter side and at most 10,000 on a side and 40 million in all, read from its header before it is decoded. So a photo from a phone can be sent as it is. Sending it also chooses it. The library can go back to a drawing and keep its image for later, or take it away with "Delete background image", which brings the last chosen drawing back. SVG is refused, since it can carry a script.
17. **Kept small.** The server draws the picture again, upright and with its longer side at most 1920 pixels, as a JPEG (or a PNG when it has transparency), and keeps only that one, with the images of news and pages. So the page stays light on a slow connection, the place and the device a phone writes in its photos are never published, the backup carries it, and its `/media/{id}` address changes with the image. It fills the window behind the page, cut at the edges to keep its proportions, and is dimmed in the dark theme.
18. **Reading.** No text of the OPAC lies on a drawing or an image. With any background other than *dots* and *plain*, the content of each page sits on a sheet of the theme's own page color, fully opaque; on the home each block has its own sheet, and so has the footer. So the contrast of item 3 holds over every drawing and every photo. The background does not move, is not read by screen readers, and is left out in print and in the forced colors mode of the system.

### Browser icon

19. **Apart from the logo.** The library may send an image for the browser tab alone, the same for the OPAC and the staff interface. Without one, the tab shows the logo, and without a logo Elzevir's icon: a seal with the color and teeth of the crab's head and, cut out of it, the E of the Elzevir lettering (`elzevir-icon.svg`, Paulo, 2026-12-28). The seal is the icon of the program everywhere the system asks for one: the browser tab, the tray, the Linux shortcut and the desktop window. The crab stays as the mark beside the name in the bars (item 2). A logo is often wide and cannot be read at 16 pixels, which is why the icon is a choice of its own.
20. **File.** The form has "Send icon": a PNG, JPEG, GIF or WebP picture, recognised by its first bytes, of up to **5 MiB**, at least 16 pixels on its longer side, with the limits of pixels of item 16. The server draws it again as a square PNG of at most 256 pixels, whole and in the middle over a transparent ground, so any picture of the library works. "Delete icon" takes it away.
21. **Commands and page.** `appearance.background` chooses a drawing or the kept image, with the version it read, and is refused when the version changed or when there is no kept image. `appearance.background_image` keeps an image and chooses it; `appearance.remove_background_image`, `appearance.icon` and `appearance.remove_icon` do what they say. Each needs the permission of item 5, goes to `audit_log`, without the bytes of the image, and shows in the History of the appearance. The page `GET /equipe/admin/aparencia` gains the groups "OPAC background", with a small sample of each choice painted in the chosen color, and "Browser icon". `POST /equipe/admin/aparencia/fundo` chooses, `POST …/fundo/imagem` and `POST …/icone` take a file (`multipart/form-data`), and `POST …/fundo/imagem/remover` and `POST …/icone/remover` take it away, each with the session CSRF token. A refusal says the size found and the size accepted. Four columns of the `appearance` row keep the choices: `background`, `background_image_id`, `background_image_shown` and `icon_id`.

### The Koha switch (part e1)

8. **Name.** `switch-from-koha`, which reads Koha's preferences, takes Koha's `LibraryName`, which Koha shows in the OPAC bar and title, as the name: `<br>` and `<p>` tags become spaces, as Koha does before showing it, runs of spaces become one, and the result is cut to 80 characters at a word; empty or absent leaves the name as it was. `migrate-koha` reads no preferences and leaves the appearance as it is. `LibraryName` also keeps feeding the OAI-PMH repository name, as before ([koha-sysprefs](../migration/koha-sysprefs.md)).
9. **What is listed for review.** Koha has no logo or color setting: libraries draw them with their own CSS (`OPACUserCSS`, `IntranetUserCSS`, `opaclayoutstylesheet`), script (`OPACUserJS`, `IntranetUserJS`) or an outside image (`OpacFavicon`, `IntranetFavicon`). None of these is carried over, since Elzevir's pages load no style, script or image from outside the server. When one is not empty, the report says so by name, without copying its value, so the library picks its logo, color, background and icon in Elzevir; the values stay in `[koha_legacy]` as today.

### Home page blocks (part e2)

10. **What a block is.** A block is a third kind of content, beside news and pages ([news and pages](news-and-pages.md), items 1 to 9): it has a title, a Markdown text with the same rules (or, in the home areas and the footer, blocks: [page builder](page-builder.md), item 32), a branch, a position and its author, and no days. In place of an audience it has a **place**, which also decides the interface it belongs to:
    - **OPAC home**, shown on the OPAC home page under the noticeboard (Koha `OpacMainUserBlock`, `OpacNav`, `OpacNavBottom` and `OpacNavRight`);
    - **OPAC footer**, shown at the foot of every OPAC page (Koha `opaccredits`); Elzevir's OPAC has a footer only when it has such a block, or something else to put there, such as the link to its branches ([branches](../opac/branches.md), item 10);
    - **OPAC sign-in**, shown in the patron sign-in panel, on the home and on the sign-in page (Koha `OpacLoginInstructions`);
    - **OPAC while closed for maintenance**, in place of the text of that page (Koha `OpacMaintenanceNotice`; [maintenance](../opac/maintenance.md), item 3);
    - **OPAC search without a result**, shown under a search that found nothing, with the words searched where the text has `{words}` (Koha's preference `OPACNoResultsFound`; [searches without a result](../opac/searches-without-result.md), items 23 to 26); Markdown only;
    - **staff home**, shown on the staff home under the noticeboard (Koha `IntranetmainUserblock`);
    - **staff sign-in**, shown on the staff sign-in page (Koha `StaffLoginInstructions`).
    - **routing slip**, printed on the routing slip of a serial issue (Koha `RoutingListNote`; [routing lists](../serials/routing-lists.md), item 13), with the blocks for every branch and those of the slip's branch; Markdown only. Migration 194 adds it.
    Migration 112 rebuilds `contents` with the kind `block` and its `place`; the database refuses a block without a place, a place on a news item or page, and a block whose audience is not its place's interface.
11. **Shown.** Each place shows its blocks in the order of item 16 there: those with a position first, by position, then the earliest written. A block shows its text alone, as Koha never shows a block's title; the title names it in the staff list. A block of one branch follows item 12 there on the OPAC home: it is shown only to a signed-in patron of that branch. The staff home shows the blocks of every branch, as it does with news. The footer and the two sign-in places are drawn the same for every reader (the footer is on every page, cached ones included, and the sign-in places have no signed-in person), so they show only blocks for every branch, and a block of one branch is refused there (edge case 12). The server keeps those places, and the search without a result, which follows the same rule, in memory and reads them again after every change of a content.
12. **Editor.** Blocks are written in the news and pages editor, with the same permission, preview and images: the list has a third table, "Home page blocks", with each block's title, place and branch, and "+ Block" opens an empty form whose place replaces the audience and dates. The 5,000-content limit counts them.
13. **The Koha switch.** Category `html_customizations` comes as blocks when its location is one of item 10, with the conversion of item 22 there. Koha's blocks have a publication day and maybe an expiry day; Elzevir's have none, so a block comes only when Koha shows it on the day of the switch (published on or before it, not expired before it), and the others are listed with "a block Koha does not show today". A block of one branch for the footer or a sign-in place is listed, by item 11. Koha orders blocks by number and then by the latest publication day; with no days to keep, each block that comes without a number gets the next position of its place in that order, so the order Koha shows survives (item 11), and the report counts them. The other locations, such as `opacheader` (Elzevir draws its own bar, item 2), `OpacCustomSearch`, `OpacMoreSearches`, `OPACResultsSidebar`, `OpacMySummaryNote`, `OpacLibraryInfo`, `OpacSuggestionInstructions`, `OpacSuppressionMessage`, `ArticleRequestsDisclaimerText`, `CatalogConcernHelp`, `CatalogConcernTemplate`, `CookieConsentBar`, `CookieConsentPopup`, `ILLModuleCopyrightClearance`, `PatronSelfRegistrationAdditionalInstructions`, `SCOMainUserBlock`, `SelfCheckHelpMessage`, `SelfCheckInMainUserBlock`, `StaffReportsHome` and the other staff module homes, are listed in the report by location, with "no place in Elzevir yet". On the oracle copy, of its 6 blocks the staff home block, one footer block and one staff sign-in block come; the two that expired in October and an OPAC sign-in block with no text are listed.

### Staff sign-in page

14. **Welcome.** The staff sign-in page (`GET /equipe/login`) greets the staff before the form. Its bar is the staff bar's brand row alone: the library's logo and name (item 2), "Staff area", a link to the catalog and the theme switch. It has **no search row**, since nothing is searched before signing in, and the OPAC's search, scopes and accent stay off this page. Under the bar a card shows, in this order: Elzevir's librarian crab (an image served by the binary, `/static/elzevir-welcome-crab.svg`, drawn as decoration with an empty text alternative), the heading "Welcome to the staff area", one line saying what the area is for, the staff sign-in blocks (item 10), the refusal of the last attempt, if any, and the username and password form. The heading and line are interface text in Fluent, the same for every library; a library that wants its own words writes a staff sign-in block. The crab stays whatever logo the library sends, because the logo already shows in the bar. The OPAC sign-in page and the patron sign-in panel keep the OPAC bar with its search.

## 2. Edge cases

1. A name of 81 characters, a name with a line break, and an accent not on the list are refused with the field and the reason; an empty name is accepted and brings Elzevir's name back.
2. A logo of 1 MiB and one byte, an SVG, and a text file renamed `.png` are refused with the reason; a PNG renamed `.jpg` is kept as a PNG.
3. Two administrators open the appearance; the second to save is refused because the version changed.
4. The logo is never removed by the hourly run, even when no text mentions it; a logo replaced by another is an unused image again, and goes with the next hourly run once it was uploaded more than a day before.
5. A name with `<script>` shows as that text, escaped, in the bars and the tab.
6. A staff member without that permission gets 403 on every appearance page, and the administration menu does not link it.
7. A Koha `LibraryName` of 120 characters comes cut at a word under 80; one of spaces leaves the name empty.
8. A dump with `OPACUserCSS` and `OPACUserJS` set reports both by name and copies neither value into the report.
9. A block for the OPAC footer appears at the foot of the home, a record page and the search results; with no footer block and nothing else to put there, the OPAC has no footer.
10. A branch block for the OPAC home is hidden from a visitor and from a patron of another branch, and shown to a patron of its branch.
11. A Koha `opacheader` block is listed, not brought; a Koha `OpacNavRight` block comes as an OPAC home block; a Koha block that expired yesterday or starts tomorrow is listed.
12. A footer or sign-in block for one branch is refused in the form with the reason and the typed text kept; from Koha it is listed.
13. A footer block with `<script>` shows that text, escaped, on every OPAC page and never on the staff pages.
14. The staff sign-in page has no search field, scope or OPAC accent, with or without a library logo; the OPAC sign-in page keeps its search field. A refused sign-in shows the crab, the welcome and the reason above the form, with the typed username kept.

15. A background of 599 pixels on its shorter side, one of 10,001 on a side, one of 12 MiB and one byte, an SVG and a damaged file are refused, the sizes with the value found; what was chosen stays.
16. The kept image is chosen in a form made by hand when there is none: refused with the reason.
17. The background image shown is deleted: the drawing chosen before it comes back.
18. An icon is sent, then deleted, on a library with a logo: the tab shows the icon, then the logo; the bar shows the logo all along.
19. The hourly run keeps the background image even while a drawing is chosen, and the icon; a replaced one goes with the next run once it was uploaded more than a day before.
20. On a phone, the sheet leaves a narrow margin of the background at its sides; a record page, the results, the sign-in and an error page all have the sheet.

## 3. Origin in Koha

- `LibraryName` in `C4::Auth::get_template_and_user` (`LibraryNameTitle`) which turns `<br>` and `<p>` into spaces, and `masthead.inc` (the OPAC bar) and `html_helpers.inc` (the title).
- `OPACUserCSS`, `OPACUserJS`, `opaclayoutstylesheet`, `OpacFavicon`, `IntranetUserCSS`, `IntranetUserJS` and `IntranetFavicon` in `installer/data/mysql/mandatory/sysprefs.sql`, and their use in `doc-head-close.inc` and `opac-bottom.inc`.
- The HTML customization locations in `koha-tmpl/intranet-tmpl/prog/en/includes/html-customization-help.inc`, and their use in `opac-main.tt` (`AdditionalContents.get` with `location`), `opac-bottom.inc` (`opaccredits`), `auth.tt` (`StaffLoginInstructions`) and `intranet-main.tt` (`IntranetmainUserblock`).

## 4. Parity

`livre` (interface). The name, logo and color are an area where Elzevir improves on Koha (doc 03, §1): they are not proved against the oracle. The blocks are proved on the oracle, recorded as in news and pages: inside a transaction undone at the end, 15 fictional HTML customizations with every case of location, branch, number and days are added, and Koha's `search_for_display` gives, for each location, the blocks shown to a visitor and to a patron of a branch on that day. A test switches that dump into Elzevir on the same day and finds, for each Koha location, the same blocks in the same order within its Elzevir place; the staff home shows what Koha shows a librarian of that branch (`crates/elzevir-store/tests/data/koha-blocks-oracle.sql`). The report lists every row left behind, as the 9.1 criterion asks.

## 5. Deviations and choices

- Koha's library styles its OPAC with CSS and script it writes into preferences. Elzevir offers a checked list of colors and a logo instead, and loads no style or script the library writes, so the page security policy holds and every page stays readable. A checked style for the public pages is card `W7-18` (Paulo, 2026-12-24, [ADR 0046](../../adr/0046-controlled-extension-points.md)).
- Koha's HTML customizations are HTML; Elzevir's blocks are Markdown, as news and pages.
- Koha shows the blocks per language; Elzevir keeps one text per block, as news and pages ([news and pages](news-and-pages.md), item 21).
- The staff interface keeps its domain tones whatever the accent: they mark the module, not the library.
- Koha's blocks have days; Elzevir's have none, so the switch brings those Koha shows on its day and keeps Koha's order by positions (item 13).
- Koha shows a branch's `opaccredits` and `OpacLoginInstructions` to a patron of that branch; Elzevir's footer and sign-in places show only blocks for every branch (item 11).
- Koha's staff sign-in page shows Koha's logo above the form; Elzevir's greets the staff with its librarian crab and a welcome, and keeps the library's logo in the bar (item 14).
- Koha shows `IntranetmainUserblock` by the librarian's signed-in branch; Elzevir's staff home shows every branch's blocks, as with news ([news and pages](news-and-pages.md), item 15).
- Koha draws `OpacNav`, `OpacNavBottom` and `OpacNavRight` in side columns of its own; Elzevir's OPAC home has one place for them under the board, so they come there.

- Koha has one address for each interface's icon (`OpacFavicon` and `IntranetFavicon`), on any server; Elzevir keeps one image for both, on its own server.

## 6. Out of this version

- A background per branch or per page, a moving background, and a photo repeated as a pattern.
- An `.ico` file as the icon: every browser in use reads PNG.

- A free color, a font choice, or a style editor.
- A logo per branch, and a different name for the staff interface.
- The block locations listed in item 13, and blocks with days.
