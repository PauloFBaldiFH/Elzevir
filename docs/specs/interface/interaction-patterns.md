# Interaction patterns and keyboard grammar for the staff interface

> Status: **proposed** for roadmap item `T-DOC-03` (decision F-08 of the v7.5 audit, approved by Paulo on 2026-12-19). It awaits Paulo's approval in this pull request. Item `W1-5a` starts only after this document is on `main`.

This is the interaction contract for every staff module. The [interaction specification](../../UI_BIBFRAME_INTERACTION_SPEC.md) stays the contract for the catalog (listings, search, cataloging, the item grid, merging); the other modules (Circulation, Patrons, Serials, Acquisitions, Reports, Administration) had none. The twelve patterns below hold for all of them, and the catalog already follows most of them: for each pattern, "Reference" names the screen that sets the example.

The ten interaction questions of the Definition of Done in `CLAUDE.md` refer to these patterns. Each pattern names the roadmap items of [doc 03](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) that bring existing screens to it. A new or changed screen follows the patterns from the start; screens no wave touches are brought to them by the conformance track (`T-CONF-01`), whose report says where each screen stands ([screen conformance](screen-conformance.md)).

## 1. The twelve patterns

### 1.1 List

1. Every list shows the true count ("50 of 120"), a sort order, and pages or "show more", with the state in the address. A list by name follows the order of [names](names.md).
2. Rows are selected with `↓` and `↑` and opened with `Enter`.
3. An empty list says the next step.
4. A row leads to the record, and going back returns the list as it was.
5. The response is bounded by the page, not by the size of the database.
6. A list that comes whole on its page needs nothing of its own: from 10 rows on, `assets/elzevir-staff.js` says how many lines it has and sorts it by any heading, with the order in the address (`por`). It leaves alone a list in pages, one the server sorts, a table to fill in, and the result of a report.
7. A list whose order the person does not choose says that order beside the total, marked `data-order`. A whole table whose order means something, as a tree of funds, carries the words in `data-fixed-order`. A register written as a list or as one form after another carries them in `data-listed`: from 10 lines on, the script says how many there are and in which order. The line that adds another has the class `registry-new` and does not count.

Reference: the catalog listing. Check: a test per list with more rows than the page shows the total, reaches the second page, and reproduces it from the address. Items: `W1-20` (patron search), `W1-16`, and every list a wave touches.

### 1.2 Filter

1. Filters are removable chips above the list, reflected in the address, with the count updated.
2. The branch filter comes filled with the active branch of the session and can be removed.
3. A saved search is an address with a name.

Reference: facets and saved searches of the catalog. Items: `W2-02` (active branch), `W2-23`.

### 1.3 Act in batch

Five steps, always in this order:

1. Select. The selection survives paging.
2. Preview, with the count and what will be refused.
3. Confirm, with the number on the button.
4. Result row by row, with the reason of each refusal.
5. Undo, when the data allows it.

Reference: the item batch. Items: `W2-17`, `W2-22`, `W2-23`, `W3-05`.

### 1.4 Preview

1. The preview calls the same function as the write, in rehearsal mode. What the preview accepts, the write accepts; what one refuses, the other refuses.
2. The preview says how many records change and shows a sample.

Reference: import. Check: a property test in which, for generated inputs, the preview and the write agree. Items: the impact preview of a policy choice (`W1-8a`) and of an authority (`W3-08`).

### 1.5 Confirm

1. A confirmation is asked only for what changes data in a way that is hard to reverse, or in quantity.
2. It says, in one sentence of fixed form, what changes, how much, and whether it can be undone.
3. The button repeats the verb and the number ("Delete 3 items").
4. The initial focus is on "Cancel".
5. No confirmation is triggered or answered by a barcode scan.

Items: `W1-19` (scan after a refusal with confirmation), `W3-04` (merging).

### 1.6 Undo

1. After a write, the result offers "Undo" when the command has an inverse.
2. When it has none, the confirmation **before** the write says so.
3. The catalog has three levels of undo (`W3-03`, [undoing the last change](../catalog/undo.md)). The other modules have the first level wherever an inverse exists: receiving, which already has it; a check-in done by mistake; a payment recorded wrongly, by reversal.
4. An undo is a new command. History is never rewritten.

Items: `W2-34`, `W3-03`, `W3-06`.

### 1.7 History

1. Every entity the staff changes has "History": who, when, and what, in the language of the screen, and for a change, from which value to which.
2. One frame for every entity: that of the history of the bibliographic record ([history](../catalog/history.md)).
3. For an entity with patron data, reading the history requires the permission for it, and the read is itself recorded.

Item: `W1-15`.

### 1.8 Refuse by rule

1. Four parts, in this order: the fact; the value in force; the source of the rule (which rule or choice, at which scope); the next step, with the date or the value that resolves it.
2. When an override exists, the refusal says who may grant it.
3. The text comes from the same resolution that decided ([ADR 0021](../../adr/0021-single-policy-resolution.md)). It is not computed again to explain.

Reference: the desk refusal, which already states the fact and sometimes the value. Items: `W1-14`, `W1-8a`, `W1-8c`.

### 1.9 Refuse by permission, and not found

1. The answer is a page in the staff frame, with the top bar working: what the screen does, which permission it asks for, which profiles of the library have it, and a way out.
2. "Not found" says what was looked for and offers the search.
3. The answer never reveals that an entity exists when the account may not see it.

Item: `W1-2`.

### 1.10 Version conflict

1. One behavior everywhere: what the person typed is kept.
2. The screen says who saved before and when, and shows the difference field by field.
3. It offers "keep mine", "take theirs" and, when the fields do not collide, "join".
4. When the "other person" is the same account sending the same request again, the screen says the operation was already done.
5. An operation that was done answers with a redirect to its page, so reloading never sends it again ([operating by code](../catalog/barcode-scan.md), items 30 and 31).
6. A form of the staff interface leaves once. While it is on its way, a second click or a second `Enter` with the same content is not sent; a form that says something else by then is another operation and goes. The button is marked busy meanwhile. The form may be sent again when the page comes back, on `Esc`, when the answer was a file, and after half a minute whatever happened, so that a failure of the network never leaves a screen that does not answer. `assets/prefetch.js` does it for every form that posts: a new screen has nothing to add. A desk that reads codes keeps each reading instead ([operating by code](../catalog/barcode-scan.md)), and what must not be doubled even by a page sent again hours later also names its sending ([orders](../acquisitions/orders.md), item 29).
7. A record without a version of its own still refuses to be saved over. Its form carries the mark of what it showed (`elzevir_app::read_mark::ReadMark`), and the writer compares it with what is stored, in the same transaction as the change. When someone else changed it meanwhile, nothing is saved, the screen says so, and the form comes back with what was typed. It keeps the first mark, so sending it again is refused again: the person opens the record anew to see what it is now. A form that holds several records, as the days of each category on the "Notices" screen, has one mark for each, and what the person left alone is not written, so changes to different records are both kept. A command that comes without a mark, from the switch or a tool, is not refused. Items 2 and 3 are still to come for these forms.

Items: `W1-2` (the repeated confirmation), `W2-07`.

### 1.11 Pending draft

1. Every form with more than one editable field warns before losing what was typed: on leaving, on closing, on switching blocks. `assets/prefetch.js` does it for every staff form that writes, from the first thing typed: a new screen has nothing to add. A form whose own script asks is marked `data-unsaved`; one with nothing worth asking for, `data-keeps-nothing`; a form with one field that should ask anyway, `data-warn-unsaved`.
2. It never discards in silence. This holds for `Esc`, for links, and for the top bar.

Reference: catalog and import. Items: every form a wave touches; `W2-05` for the service in progress.

### 1.12 Operate by barcode

This holds for every screen that receives scans in sequence: the top bar, the patron card, the check-in desk, the item grid, receiving of orders and of serial issues, inventory, and transfers.

1. After any response, the focus is in an empty input field.
2. A refused barcode leaves the field and goes to a result line, with the actions of that line.
3. The focus does not rest on a button while the screen waits for a barcode.
4. The next scan never confirms a pending exception; it dismisses it.
5. Each scan produces one result line, the most recent on top, with the count of the sequence.
6. Scanning the same barcode twice in a row is not an error: the second line says it was done a moment ago.
7. The server answers within the performance budget of the roadmap.
8. Success and refusal differ by icon, text, and color, and by sound when the account turned it on.
9. The screen works without script, with one page per scan. With it, a desk's form carries `data-earlier-readings` and its field `data-scan`: the script then shows each answer in the place of the desk and keeps the lines of the readings before ([barcode-scan.md](../catalog/barcode-scan.md), items 32 to 34).
10. A list of codes, one per line, is the same as reading them one by one: one result line per code, in the order of the list; a refusal does not stop the next code; the limit is said before anything is done; and a paste alone does nothing until `Enter` ([barcode-scan.md](../catalog/barcode-scan.md), items 21 to 29).

Check: the browser scripts in `e2e/` with a simulated scanner, including scans in a burst. Items: `W1-19` (rules 1 to 4), `W2-01` (the complete form, with the result strip), `W2-18`, `W3-17`, `W3-20`, `W3-22`.

## 2. Keyboard grammar

One key, one meaning, in the whole system.

| Key | Single meaning | Note |
|---|---|---|
| `/` | Go to the top bar | Inside a long catalog form, go to the field, because the bar stays on `Alt` plus letter |
| `Alt` + letter | Scope or global operation of the top bar | |
| `Enter` | Open, confirm the field, go down in the grid | Never confirms an exception |
| `Ctrl+Enter` | Save the form, the block, or the batch | |
| `Esc` | One level out | Never discards a draft in silence |
| `Esc` twice | End the service in progress | Only on the patron card with nothing open. The first says so; never drops what was typed (interaction specification, §24.4, item 5) |
| `F2` | Edit what is in focus | Block, cell, patron record |
| `F4`, `F7`, `F8`, `F9` | Actions of the service in progress: renew, choose the due date, receipt, receive payment | Only on the patron card |
| `F7` | Supplement or special issue | Only when receiving serials by the cover |
| `↑` `↓` `←` `→` | Move the focus in lists, grids, and blocks | |
| `Space` | Mark the row | `Ctrl+Space` when the focus lives in a field |
| `Ctrl+D` | Copy the cell above | In every grid |
| `Alt+↑` / `Alt+↓` | Reorder the row | In a long form, outside a row, the previous or next group; `Alt+PgUp` and `Alt+PgDn` do it from anywhere |
| `N` | New, in a list | Outside text fields |
| `C` | The relationships of the block in focus, as a list | On the catalog canvas and on every [relation map](relation-map.md), outside text fields |
| `?` | Shortcuts of this screen | Outside text fields; generated from the screen registry |
| `Alt+Z` | Compact and full | On every screen that has both modes |

Six rules:

1. **A letter alone only outside a text field.** Where the focus lives in a field (patron card, top bar, desk), shortcuts are `Alt` plus letter or function keys.
2. **No shortcut without a visible hint.** The button shows the key. The `?` help lists only what works on that screen.
3. **No advertised shortcut without effect.** Once the screen registry exists (`W1-5a`), its check fails when the help lists a key that no handler treats.
4. **Everything done with the mouse can be done with the keyboard.** The acceptance script of each journey runs without the mouse.
5. **Every page starts with the focus somewhere.** In this order: the part of the page the address names; what the page asks for with `autofocus`; the first refused field; the message that says what was refused or done; the part marked `data-start`, on a page whose first field is not where the work begins; on an operation, its first text field; the main heading. From the heading, `Tab` enters the page and the letters of the screen still work. `assets/prefetch.js` does it for every staff page, also when only the content of the page was exchanged, and it never takes the focus from where a script or the person put it.
6. **Every page has a way back in its content.** Above the content, a line names the hub of the screen and the nearest screen above it: the one it says it comes from in the registry (`from`), or else the one whose address its own continues. The server draws it from the registry for every staff page that links to neither, so a new screen has nothing to add. A screen the account may not open is left out.

The catalog keeps its own shortcuts ([interaction specification](../../UI_BIBFRAME_INTERACTION_SPEC.md), §13): `E`, `M`, `G` then a letter, and `Ctrl+N` for a new block. They are letters outside text fields or catalog operations, and none of them gives a key of the table above a second meaning. Where both documents name a key, the meaning is the same.

Two risks are checked before a key is fixed on a screen: `Alt` plus letter combinations that the browser or the system use for menus, and living together with screen readers. The check in two browsers and one screen reader is part of the acceptance of the item that introduces the key, and its result is recorded here.

## 3. Outside this document

- The ten hubs, the names, and the end of "coming soon" markers: the interaction specification, §22, items 13 and 18 (`T-DOC-04`).
- The first scan in the top bar already executing, and the active branch of the session: `T-DOC-05`.
- The "service in progress" pointer: `T-DOC-06`.
- The glossary of approved terms and `check-terms`: [glossary](glossary.md) (`W1-5c`).
