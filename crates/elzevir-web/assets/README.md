# Static assets

| File | Source | License |
|---|---|---|
| `htmx-2.0.10.min.js` | npm `htmx.org@2.0.10`, `dist/htmx.min.js`, SHA-256 `71ea67185bfa8c98c39d31717c6fce5d852370fcdfd129db4543774d3145c0de` | 0BSD |
| `blockly/blockly-13.5.1.min.js` | npm `blockly@13.5.1`, `blockly_compressed.js`, SHA-256 `d5394de5a518af6e0200956ab7ecd2a64b58d86edb65a202c755c2ef54251445` | Apache-2.0 (`blockly/LICENSE`, served beside it) |
| `blockly/dropdown-arrow.svg`, `sprites.svg`, `handclosed.cur`, `handdelete.cur` | npm `blockly@13.5.1`, `media/` | Apache-2.0 |
| `blockly/blockly.css` | The rules of the same library, written by `e2e/blockly-style.mjs --write` and compared again by the browser test `report-blocks` | Apache-2.0 |
| `elzevir-report-blocks.js` | Elzevir: the block editor set up for the staff security policy (reports, "Block editor") | GPL-3.0-or-later |
| `elzevir-report-editor.js`, `elzevir-report-editor.css` | Elzevir: the blocks of a report, their way to a definition and back, and the box that finds a field (reports, "Blocks of a report") | GPL-3.0-or-later |
| `elzevir-report-page.js` | Elzevir: the page that opens a report as blocks and saves them (reports, "Page of the block editor") | GPL-3.0-or-later |
| `elzevir.css` | Elzevir | GPL-3.0-or-later |
| `elzevir-crossing.css` | Elzevir: what animates the crossing between a patron and the catalog, for the staff pages alone (interaction specification, section 24.4) | GPL-3.0-or-later |
| `elzevir-mark.svg` | Elzevir, from the Rust generator in `assets/assets/elzevir_assets_rust` | GPL-3.0-or-later |
| `elzevir-icon.svg` | Elzevir: the program icon (browser tab, Linux shortcut), drawn after Paulo's seal, from the same generator (`--only elzevir_app_icon`) | GPL-3.0-or-later |
| `elzevir-welcome-crab.svg` | Elzevir: the librarian crab on the staff sign-in page, from the same generator (`--only caranguejo_bibliotecario_recortado --svg-only`), with its comments removed and its text alternative in English | GPL-3.0-or-later |
| `elzevir-searching-crab.svg` | Elzevir: the crab with a magnifying glass on the pages that say nothing was found, traced into curves from the picture Paulo chose (2026-12-28); the generator in `assets/assets/elzevir_assets_rust` reads this file | GPL-3.0-or-later |
| `backdrops/*.svg` | Elzevir: the OPAC backgrounds, two masks each, painted by `elzevir.css` with the library's accent (appearance §1, items 15 to 18) | GPL-3.0-or-later |
| `elzevir-theme.js` | Elzevir: light/dark switch (interface §22) | GPL-3.0-or-later |
| `elzevir-staff.js` | Elzevir: staff header keyboard (interface §22) | GPL-3.0-or-later |
| `elzevir-opac.js` | Elzevir: OPAC home strip buttons (interface §23) | GPL-3.0-or-later |
| `elzevir-capture.js` | Elzevir: photographic intake in a new family | GPL-3.0-or-later |
| `elzevir-cords.js` | Elzevir: canvas cords, shared by the staff listing and the OPAC record | GPL-3.0-or-later |
| `elzevir-pile.js` | Elzevir: processing a pile of books, the mode and its strip (pile cataloging) | GPL-3.0-or-later |
| `elzevir-suggest.js` | Elzevir: suggestions under the top bar's field (bar suggestions) | GPL-3.0-or-later |
| `elzevir-sound.js` | Elzevir: the sounds of the desk, for the accounts that turned them on (account preferences, items 25 and 26) | GPL-3.0-or-later |
| `elzevir-shelf.js` | Elzevir: the readings of a live inventory, kept on the device until the server answers (inventory) | GPL-3.0-or-later |
| `elzevir-form.js` | Elzevir: index of a record form's groups and "go to field" (editing, items 64 to 68) | GPL-3.0-or-later |
| `elzevir-print.js` | Elzevir: live preview of the sheet form (labels §2, item 23) | GPL-3.0-or-later |
| `elzevir-label-design.js` | Elzevir: the label design editor's live preview and element moves (labels §3, item 49) | GPL-3.0-or-later |
| `elzevir-card-design.js` | Elzevir: the card design editor's live preview, element moves and unit changes (patron cards §2, item 26) | GPL-3.0-or-later |

Assets are compiled into the binary (`include_bytes!`); there is no CDN dependency.
