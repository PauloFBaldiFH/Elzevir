# Page builder

> Status: v0, task 9.13 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9). The study and its seven decisions were approved by Paulo on 2026-12-06; the storage decision is [ADR 0011](../../adr/0011-page-block-documents.md). Based on [news and pages](news-and-pages.md) (task 9.1, parts a to d) and [appearance](appearance.md) (part e2), which stay valid for everything this specification does not change. Part a: friendly addresses, drafts, a publication window and where a page is linked. Part b: the block document, with the Text and Hero blocks, and the editor without scripts. Part c: the editor with scripts and the live preview. Part d: the Links and Cards blocks. Part e: the Columns block and notices in Markdown. Part f: blocks in the site areas. Part g: the Showcase block, which absorbs part b of task 9.12. Part h: the OPAC search finds pages. Part i: the history of a page. Criterion: **every page and block written in 9.1 shows as before, and a librarian builds a page from blocks, by mouse, touch or keyboard alone, without any style or script reaching the reader from the content**.

A small library has one person, often not a designer, who wants a page for the opening hours, a page for the reading club, a home page that points to its services. Markdown already gives them safe formatted text. What they lack is structure: a banner with a button, a row of service buttons, cards with the address and the hours, a strip of new books. The page builder gives that structure as a short list of typed blocks, each with a small form, that the server checks and draws with Elzevir's own templates and design tokens. There is no free HTML, no free color, no style or script written by the library, and no editor library: the page security policy (`default-src 'self'`) stays as it is.

Every example in this specification and in its tests is fictional. Nothing from any library's own pages enters the product, its seeds, fixtures or screenshots.

## 1. Behavior

### Addresses, drafts and links (part a)

1. **Address.** A page has an **address name** (`slug`): 1 to 80 characters among `a` to `z`, `0` to `9` and `-`, not starting or ending with `-`, without `--`, and not made of digits only, so that `/page/12` is always a page number. A new page gets it from its title: letters lose their accents by Unicode decomposition (`unicode-normalization`, already in the workspace), letters are lowered, every other run of characters becomes one `-`, and the result is cut at a word under 80 characters; a title that leaves nothing gives `page-{id}`. A name already used by another page gets `-2`, `-3` and so on. The form shows the name and lets the librarian change it; a name typed by hand that breaks a rule, or that another page uses, is refused with the reason. News and blocks have no address name.
2. **Page addresses.** An OPAC page is at `/page/{slug}` and a staff page at `/equipe/pagina/{slug}`. `/page/{id}` and `/equipe/pagina/{id}` answer `301 Moved Permanently` to the page's current address, so links written before this task keep working. When a page's address name changes, the old name is kept as a former name of that page and answers `301` to the new one; a former name taken by another page belongs to that page from then on. Removing a page removes its former names, which then give 404.
3. **State.** A page is a **draft** or **published**. A new page starts as a draft; the form has "Save" and "Publish", and a published page has "Return to draft". A draft is never shown to readers, on the OPAC or the staff interface, nor linked from a home, a footer, a button or the search; the editor's preview and "View" (item 8) show it to whoever has the news and pages permission.
4. **Window.** A page may have a first day and a last day, both optional, by the library's calendar day as for news ([news and pages](news-and-pages.md), item 3); a last day before the first is refused. A page is thus, on a given day, **draft**, **scheduled** (published, first day after today), **published**, or **expired** (published, last day before today). Only a published page within its window is shown; otherwise its addresses give 404 to readers, as Koha does for news (deviation in section 5).
5. **Where it is linked.** A page has two independent choices, both shown as boxes to tick:
   - **Home list**: it is listed under the board of the home of its interface ([news and pages](news-and-pages.md), items 14 and 15), as every page is today;
   - **Footer links**: it is listed in a row of links at the foot of every OPAC page, above the footer blocks ([appearance](appearance.md), item 10), in the order of item 16 there. The footer is drawn the same for every reader, so only an OPAC page for every branch can be ticked here, as for footer blocks (appearance, item 11).
   With neither ticked the page is **standalone**: it is reached only by its address, a button or the search. The OPAC bar gets no menu, since it is already full on a 390-pixel phone. The OPAC has a footer when it has a footer block or a footer link.
6. **Stored.** A migration rebuilds `contents`, as migration 112 did, since SQLite cannot change a `CHECK`. A page gains `slug` (unique among pages, required for a page, absent for news and blocks), `state` (`draft` or `published`, required for a page), `on_home` and `in_footer` (`0` or `1`, pages only), and the window in the existing `published_on` and `expires_on` columns, which become optional for pages and stay required (publication) for news. Every content gains `format` (item 10) with part b, in the migration that brings block documents. A new table keeps former address names (`slug` unique, the page, with removal following the page). Every existing page becomes **published**, keeps no window, is ticked for the home list and not for the footer, and gets an address name from its title by item 1, in the order of its number, so no reader sees a change.
7. **Commands.** `content.save` carries the new fields, still with `row_version`; `content.publish` and `content.unpublish` change only the state, with the version they read. Each goes to `audit_log`. The news and pages permission writes, publishes and removes: there is no separate publishing permission.
8. **Staff list.** `GET /equipe/conteudo` shows three tabs, **News**, **Pages** and **Site areas** (the area entries were called "Home page blocks"; pt-BR `Áreas do site`), each a link `?tab=news|pages|areas` so the page works without scripts, with "News" first. The Pages tab has, for each page: the title, which opens the form, and under it the OPAC or staff address with a "Copy address" button; the status (draft, scheduled, published, expired) in the pill of the news statuses, with a draft tone of its own; where it is linked, as chips ("Home list", "Footer links", or "Standalone"); the branch; who changed it last and when; and "View" (the page as the reader sees it, or the preview for a draft) and "Duplicate" (a new draft with the same content, the title followed by " (copy)" and a new address name). The News tab gets the same "Show expired" box as Koha's list, unticked by default, and so does the Pages tab. A box filters each tab by title as one types, on the server with the same words without scripts. The filter is `?q=`: every word typed must start a word of the title, compared without accents, case or punctuation; "Show expired" is `?expiradas=1`, and the Site areas tab has none, since its entries have no window. "View" is on news items too; a draft, a scheduled or an expired one opens `/equipe/conteudo/{id}/ver`, the staff reading page with a note on why readers do not see it. "Duplicate" (`POST /equipe/conteudo/{id}/duplicar`, pages only) keeps the text, the window, the links, the interface and the branch, shortens the title when the copy's would pass 250 characters, and opens the copy's form with "A draft copy was made". Saving, publishing, returning to draft and removing go back to the tab of the content changed.
9. **Where to find it.** The page form shows, beside the address, one sentence that says how the page reaches readers: "Readers find this page at {address}, in the home list and in the footer links" (or the parts that apply, or "only by its address, a button or the search" for a standalone page), and, once buttons exist (part b), "To link it from a button, choose the destination Page › {title}." A draft says "Readers do not see this page until it is published."

### The block document (part b)

10. **Format.** A content is written either in **Markdown** (`format = 'markdown'`, every content written in 9.1, and every news item) or as **blocks** (`format = 'blocks'`, pages and site area entries only). With blocks, `body` holds a JSON document that the server reads into a typed value with unknown fields refused, never into free text: `{"v": 1, "blocks": [ ... ]}`. The database checks `json_valid(body)` for that format. Version `1` is the only one; a later version comes with a migration that rewrites stored documents, so the reader never meets two shapes.
11. **Limits.** A document has 1 to 40 blocks and at most 200,000 characters of Markdown in all its texts together, the limit of a Markdown text today; every other field has its own limit below, so the stored document is bounded too. A block of Columns holds no other block of Columns. Every limit below is checked when the document is saved, and the refusal names the block by its number and type and the field ("Block 3, Links, item 2: the address must start with https://"), with what was typed kept. The form that sends a document is limited to 1 MiB and 4,000 fields.
12. **Destinations.** A button, a link item or a card link has one destination, of these kinds:
    - **Page**: a page, by its number; drawn at its current address. A page that is a draft, outside its window, for another interface or another branch than the reader's, or removed, leaves the button or item out for that reader, and the editor marks it "destination unavailable".
    - **News**: `/news`.
    - **Catalog search**: 1 to 256 characters of search words, drawn as `/search?q=` with the words encoded.
    - **Patron account**: `/conta`.
    - **Path of this site**: a path that starts with one `/`, by the same-site rule of [news and pages](news-and-pages.md), item 9, at most 2,000 characters.
    - **Outside address**: `https`, `http`, `mailto` or `tel`, at most 2,000 characters, with no space or control character, and with a host for `http` and `https`. It is drawn with `rel="noopener noreferrer"` and a small "leaves the site" icon with its text for screen readers.
    Each button, link item and card link also says whether it opens **in the same tab** (the default) or **in a new tab** (Paulo, 2026-12-06). One that opens in a new tab is drawn with `target="_blank"`, `rel="noopener noreferrer"`, and a small icon with the text "opens in a new tab" for screen readers.
    Any other address is refused when the document is saved, unlike Markdown links, which become their text (item 9 there): a librarian who typed a button wants it to work. The rule is checked again when the page is drawn.
13. **Images.** A block image is an image the server keeps ([news and pages](news-and-pages.md), items 17 to 19), written in the document as `"/media/{id}"`. A number with no image is refused when the document is saved. Since the hourly run finds images by their `/media/{id}` addresses in `body`, images in a block document are kept and cleaned up as in Markdown, with no change.
14. **Text block.** One Markdown text of 1 to 200,000 characters, within the document's limit (item 11), drawn by the rules of [news and pages](news-and-pages.md), item 9.
15. **Hero block.** A banner at the top of a page or area:
    - a title of 1 to 120 characters and a subtitle of 0 to 240;
    - an optional background image, with its **focus** (top, center or bottom) and a **tone** (accent, dark or light) that lays a layer of the library's checked colors over the image so that the text keeps a contrast of at least 4.5:1;
    - a **height**, compact or tall;
    - 0 to 2 buttons, each a label of 1 to 40 characters and a destination; the first is drawn as the main button.
    It is stored as `{"type": "hero", "title": "...", "subtitle": "...", "tone": "dark", "height": "tall", "buttons": [{"label": "...", "to": {"kind": "page", "page": 12}, "new_tab": true}]}`, with `subtitle`, `buttons` and `new_tab` left out when empty or false; the other destinations are `{"kind": "news"}`, `{"kind": "search", "words": "..."}`, `{"kind": "account"}`, `{"kind": "path", "path": "/..."}` and `{"kind": "outside", "address": "https://..."}`. The accent tone uses the accent's checked pair, the dark tone a fixed dark pair in both themes, and the light tone the accent's soft tint with the theme's text color. The editor offers every page in its destination list, and marks a page that readers of the page being edited do not see today (a draft, outside its window, or of the other interface) as "destination unavailable".
    With a background image, the text and buttons sit on an opaque panel of the tone's own color (the surface color for the light tone, whose tint is translucent in the dark theme), so their contrast is the tone's checked pair whatever the image shows; a test reads the tokens. The image is stored as `"image": "/media/{id}"` with `"focus": "top"`, `"center"` or `"bottom"`, both left out without an image; the form takes the address, filled by "Add image" or typed, and any other text is refused. The store refuses a document whose image it no longer keeps, naming the block.
    The background image is decoration: it is drawn as an image element with an empty text alternative, behind the text, with `object-fit`, since the page security policy refuses inline styles and `background-image` could not be set per page without them. When the first block of a page is a Hero, its title is the page's first-level heading and the page's own title is used only for the browser tab and the lists.
16. **Drawing.** Every block is drawn by the server from its own template, shared by the OPAC, the staff pages and the preview. Every value is escaped; every choice (tone, focus, height, style, ratio, icon) is an enumerated value that becomes a class (`pb-hero pb-tone-accent pb-focus-top`); no block writes a `style` attribute or a `script` element. The block styles live in `elzevir.css` and use the design tokens, so they follow the light and dark themes and the library's accent ([appearance](appearance.md), item 3). A page drawn from blocks has the block headings at the second level, and Markdown headings inside a block start at the second level as today.
17. **Compatibility.** Every content written in 9.1, and every one the Koha switch brings, stays in Markdown and is drawn as before. A Markdown page or area entry has "Convert to blocks", which wraps the whole text into one Text block, so nothing is lost; there is no way back to Markdown, which could lose blocks. News stay in Markdown: they are short announcements, and their excerpt on the board ([news and pages](news-and-pages.md), item 11) reads their text.
18. **Editor without scripts.** The form of a page in blocks shows the blocks in order, each a group of fields with its number, type, and the buttons "Move up", "Move down", "Duplicate" and "Remove", and between blocks "Add block" with a choice of type. These buttons send the form to the same address with the operation; the server applies it to what was typed and draws the form again, without saving. Only "Save" and "Publish" write. The preview (`POST /equipe/conteudo/previa`) takes a document as it takes a Markdown text today. The form names each block's fields `block-{n}-type`, `block-{n}-text` (Text), `block-{n}-title`, `block-{n}-subtitle`, `block-{n}-tone`, `block-{n}-height`, `block-{n}-image` and `block-{n}-focus` (Hero), `block-{n}-heading` and `block-{n}-style` (Links), and each button or item slot's fields `block-{n}-button-{k}-label`, `-kind` (`page`, `news`, `search`, `account`, `path` or `outside`), `-page`, `-text` (the words, path or address), `-newtab` (`1` when ticked), and for Links `-description` and `-icon`; a slot whose label, page, text and description are all empty is no button. A Hero shows its two slots; a Links block shows one empty slot after its items, at least three slots and at most twelve. The button pressed `op` (`up-{n}`, `down-{n}`, `duplicate-{n}`, `remove-{n}`, `add-{n}` with the type in `add-type-{n}`, where `add-0` puts the block first, or `convert`), and a form with any other block field, an unknown type, tone, height, focus or destination kind, or an unknown button gets 400. A move past an end changes nothing; a duplicate or an addition past 40 blocks is refused with the form kept. The form's first submit button is a hidden "Save", so `Enter` in a field saves rather than pressing a block button. In part b only pages take blocks, and the database refuses a document in any other content; site area entries take them with part f.

### The editor with scripts (part c)

19. **Layout.** On a wide screen the editor has two columns: the blocks on the left and the live preview on the right. On a screen under 700 pixels it has one column and a switch "Edit | Preview". It uses the staff bar, tones and controls of the other staff pages.
20. **Blocks.** Each block is a row with a drag handle, its type icon, its type and a summary (the start of its title or text), "Move up" and "Move down", and a "More" menu with "Duplicate" and "Remove". One block is open at a time, with its fields inside it; opening another closes the first, keeping what was typed. "Remove" takes the block away at once and offers "Undo" for ten seconds.
21. **Moving.** A block moves in three ways that give the same result:
    - "Move up" and "Move down", always visible, so every move needs neither a mouse nor a drag;
    - `Alt+↑` and `Alt+↓` on a focused block, which keep the focus on it;
    - dragging by its handle, with the mouse or by touch, written with Pointer Events, since the HTML drag and drop does not work well with touch; a line shows where the block will land, and the list scrolls near its edges.
    Each move is announced to screen readers ("Hero moved to position 2 of 5").
22. **Adding.** "Add block", between blocks and after the last, opens a menu of the block types, each with its icon and one line that says what it is for. The new block opens with its first field focused.
23. **Text fields.** A Markdown field has a small bar: bold, italic, heading 2, heading 3, list, numbered list, link, quote, table, notice (item 31) and image ("Add image", [news and pages](news-and-pages.md), item 17). Each wraps the selection in Markdown or inserts a short sample; `Ctrl+B`, `Ctrl+I` and `Ctrl+K` do bold, italic and link. The bar appears also in the Markdown form of news, pages and area entries. There is no visual text editor: the preview shows the result.
24. **Live preview.** The preview is drawn by the server with the reader's templates and the library's accent, 400 ms after the last change, and keeps its scroll position. It switches between a phone width (390 pixels) and the full width, and between light and dark, without changing the staff page's theme.
25. **Leaving.** `Esc` closes an open menu, then an open block. A form with changes not saved asks before the page is left; a version that changed meanwhile is refused on saving and keeps what was typed ([news and pages](news-and-pages.md), item 7).
26. **Weight.** The editor is one script of Elzevir's own (`elzevir-pages.js`), loaded only on the content form, with no library, under 25 KB unminified.

### Links and Cards (part d)

27. **Links block.** A row or grid of service buttons:
    - an optional heading of 0 to 120 characters;
    - a **style**: buttons (a row that wraps), tiles (a grid with icon, label and description) or list (one per line, with description);
    - 1 to 12 items, each a label of 1 to 60 characters, a description of 0 to 160 (tiles and list), an optional icon (item 29) and a destination (item 12).
    - tiles are drawn as the module tiles of the staff home, in the same grid; each item, as a Hero button, may open in a new tab, with the mark of item 12;
    - an item whose destination the reader may not see (a draft page, another branch's page) is left out, and a block with no item left is not drawn; the editor marks such an item "Destination unavailable";
    - it is stored as `{"type": "links", "heading": "...", "style": "buttons" | "tiles" | "list", "items": [{"label": "...", "description": "...", "icon": "place", "to": {destination}, "new_tab": true}]}`, where an empty heading or description, no icon and a same-tab item are left out.
28. **Cards block.** 1 to 6 information cards, with an optional heading of 0 to 120 characters. A card is either:
    - **written**: an optional icon, a title of 1 to 80 characters, a Markdown text of 0 to 2,000 characters (for example opening hours as a list), and an optional link with a label of 1 to 40 characters and a destination; or
    - **a branch's contact**: a branch, drawn with its name, address, phone, e-mail and website from the branch registry when the page is drawn, so a change there shows everywhere; a field the branch does not have is left out, and the phone and e-mail become `tel:` and `mailto:` links.
29. **Icons.** The icons come from a fixed list in `elzevir-icons.svg`, never from an upload: the existing book, calendar, clock, news, lists, repository, search and patrons icons, and new ones for place, phone, e-mail, wireless network, computer, form, accessibility and children. Each icon has a Fluent name shown in the choice.

### Columns and notices (part e)

30. **Columns block.** Two cells side by side, with a **ratio** (half and half, wide left, or wide right). Each cell is either a Markdown text of 1 to 20,000 characters, or an image with a description of 1 to 250 characters (its text alternative) and an optional caption of 0 to 250. On a screen under 700 pixels the cells stack, left first.
31. **Notices in Markdown.** Every Markdown text, news included, reads the notices of GitHub Flavored Markdown: a quote that starts with `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or `[!CAUTION]` is drawn as a notice box with a class for its kind and a visible label in the interface language ("Note", "Warning" and so on), using pulldown-cmark's option for them. This changes item 9 of [news and pages](news-and-pages.md): any other quote stays a quote.

### Site areas (part f)

32. **Blocks in areas.** An entry of the OPAC home or staff home area ([appearance](appearance.md), item 10) may be written in blocks, with every block type. An entry of the OPAC footer may be written in blocks with Text and Links only, since the footer is on every page. The sign-in areas stay in Markdown. An area entry has no title on screen and no state: it shows while it exists, as today. The staff tab and its "+ Area entry" button take the place of the "Home page blocks" table and "+ Block"; the place choice is unchanged.

### Showcase (part g)

33. **Showcase block.** A strip of covers from the catalog, which is the carousel of task 9.12 placed in a page or area (9.12, part b, moves here). It has a heading of 1 to 120 characters, a **source** and a **count** of 4 to 24 (12 by default):
    - **new titles**: the source of task 9.12, part a;
    - **public list**: a public list of task 9.8, in its own order;
    - **digital collection**: the published deposits of a digital collection of task 9.11, newest first;
    - **saved search**: a saved search of task 9.10, part c, in its own sort.
    A source that does not exist yet is not offered. The strip shows only titles that the OPAC shows, with a stored cover and a usable copy, as 9.12 requires, read through the search port with the OPAC's visibility, and kept in memory until the next commit of the index, so a busy home does not query it on each visit. It ends with "See all", which opens the source. It is drawn without scripts as a row that scrolls with snapping; with scripts it gains previous and next buttons and the arrow keys; it never moves by itself, and it follows reduced motion. A source that gives no title leaves the block out for readers and shows "No titles to show" in the preview.

### Search (part h)

34. **Pages in the OPAC search.** Published OPAC pages within their window are searched by the OPAC's search: their title and the plain text of their Markdown and blocks (as in the board excerpt, item 11 there) are indexed in a Tantivy index of their own, beside the catalog's, with the same accent folding, so they never change the catalog's counts, facets or sort. The index is written after each content change by the writer's effect, and built again from the database when it is missing or its schema changed, as the catalog index is. On `/search` in the catalog scope, with search words, a box "Library pages" above the results lists up to 3 matching pages the reader may see (item 12 there for branches), each with its title, link and first 160 characters; with no match, no box. This changes item 10 of [news and pages](news-and-pages.md): news, drafts, staff pages and area entries are still not searched.

### History (part i)

35. **History.** Each save keeps the page's previous content (title, format, body) as a version, with its author and time, up to 20 versions per page; the oldest goes first. The form lists them with "View" and "Restore", which puts a version back into the form, to be saved as usual. Removing a page removes its history.

### The Koha switch (parts a and f)

36. **Pages from Koha.** Each page the switch brings ([news and pages](news-and-pages.md), item 20) gets an address name by item 1, in the order of Koha's ids, is published, and is ticked for the home list as today. Area entries and news come as today.
37. **Old Koha addresses.** `GET /cgi-bin/koha/opac-page.pl?page_id={n}` answers `301` to the page that came from Koha page `n` (by `koha_keys`, kind 7), and `GET /cgi-bin/koha/opac-main.pl?news_id={n}` to the news item that came from news `n`; an unknown number, or a content the reader would not see, gives 404. A Markdown link in a converted text whose address is such a Koha path to a content that came in the same switch is written as the new address; others stay, and the redirect answers them.

## 2. Edge cases

1. Titles `Horário de funcionamento`, `Ação Cultural!!` and `2026` give `horario-de-funcionamento`, `acao-cultural` and `page-{id}` (digits only are refused); a second `Horário de funcionamento` gives `horario-de-funcionamento-2`.
2. A typed address name `Horário`, `-a`, `a--b`, `123` or one used by another page is refused with the reason and the form keeps what was typed.
3. A page renamed from `regras` to `regras-de-emprestimo` answers `/page/regras` with 301 to the new name; another page may then take `regras`, and from then on `/page/regras` is that page.
4. `/page/{id}` of a draft, of a page that expired yesterday or starts tomorrow, of a staff page, or of another branch's page gives 404 to a reader, and never a 301 that would reveal its name.
5. A page whose window ends today is shown today and hidden tomorrow; days are civil days in the library's time zone.
6. A page for one branch cannot be ticked for the footer links: refused with the reason.
7. A button whose page is later returned to draft disappears for readers and is marked "destination unavailable" in the editor; publishing the page brings it back.
8. A button with `javascript:alert(1)`, `data:text/html,x`, `//other.example`, `/\other.example`, `https://` (no host) or an address with a tab is refused on save with the block and field.
9. A document with an unknown field, an unknown block type, a 41st block, a 13th link, Columns inside Columns, or `"v": 2` is refused; a hand-made request does not get further than the form does.
10. A Text block with `<script>alert(1)</script>` shows that text escaped; no page drawn from any block contains a `style` attribute or a `script` element from the content (a test checks every block type).
11. A Hero with an image and the dark tone keeps a contrast of at least 4.5:1 between its text and the layer in both themes (a test reads the tokens, as for the accents).
12. An image number in a block that no longer exists is refused on save; an image used only in a block is not removed by the hourly run.
13. "Convert to blocks" on a Markdown page of 200,000 characters gives one Text block with the same text, and the page is drawn the same.
14. Moving the first block up, or the last down, does nothing and announces nothing; dragging a block onto itself does nothing.
15. Two librarians edit the same page; the second to save is refused because the version changed, and keeps the whole document as typed.
16. Without scripts, "Move down" on block 2 of 4 draws the form with blocks 1, 3, 2 and 4 and saves nothing until "Save".
17. A branch contact card for a branch with no phone shows no phone line; changing the branch's address changes the card on the next view.
18. A Showcase on a public list that becomes private, or is removed, shows nothing to readers and "No titles to show" in the preview.
19. A search for `horario` finds the page `Horário de funcionamento`; a draft, an expired page, a staff page and another branch's page are not found; the catalog's count for the same words does not change.
20. `opac-page.pl?page_id=99` for a page Koha had but the switch left behind gives 404; `opac-page.pl?page_id=abc` gives 404.

## 3. Origin in Koha

- `Koha::AdditionalContents` and `tools/additional-contents.pl` (the list by category with location, library, number, dates and author, the "Page URL" column with OPAC and staff links, "Show expired", preview, "New entry"), `koha-tmpl/intranet-tmpl/prog/en/modules/tools/additional-contents.tt`.
- `opac/opac-page.pl` and `tools/page.pl` (pages by `page_id`, checked by category, branch and location, never by date), `opac/opac-main.pl` (`news_id`).
- Koha has no block builder: it offers TinyMCE or a CodeMirror HTML editor, and libraries link pages by writing HTML into `OpacNav` blocks. Elzevir takes the list, the links and the preview, and leaves the free HTML.

## 4. Parity

`livre` (interface), like [news and pages](news-and-pages.md). Nothing here is proved against the oracle, apart from what 9.1 already proved. The redirects of item 37 are tested with the Koha ids that 9.1d keeps (`koha_keys`, kind 7) and the recorded contents dump of 9.1d; no new recording is needed. Each part is checked in the real binary with fictional pages, on desktop and phone, in light and dark, with screenshots in its PR; part c has a browser test of moving by buttons, keys and drag.

## 5. Deviations and choices

- Koha addresses pages by number (`opac-page.pl?page_id=`); Elzevir by a name, with the numbers and Koha's old addresses redirected.
- Koha shows a page whatever its dates; Elzevir hides a page that is a draft or outside its window.
- Koha does not search its pages; Elzevir's OPAC search finds published OPAC pages in a box of their own (item 34), since a reader who searches "opening hours" expects the page.
- Koha's editor writes HTML; Elzevir's blocks are typed values drawn by its own templates, so the page security policy needs no exception.
- The OPAC bar has no menu of pages; the home list and the footer links take its place on narrow screens.
- One permission writes and publishes, as in Koha (`tools.edit_additional_contents`).
- The address name is chosen by the library; the routes keep Elzevir's existing prefixes (`/page`, `/equipe/pagina`).

## 6. Out of this version

- Blocks in news, in the sign-in areas, or in a place of the record page (Koha `record_display`).
- A visual text editor, free colors, fonts, spacing or custom classes.
- Video and embedded content from other sites, which the page security policy refuses.
- Several languages per page ([news and pages](news-and-pages.md), item 21).
- A menu of pages in the OPAC bar, and pages per branch in the footer.
- Drafts and windows for site area entries.
- Search of staff pages from the staff search.
