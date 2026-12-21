# Report Studio phase R0: block editor proof

Phase R0 of the Report Studio roadmap ([ADR 0027](../../adr/0027-compiled-report-queries.md)) asks whether Blockly can be the block editor before any editor code is written. Three criteria were set: it works under the staff Content Security Policy as it is, its size is acceptable, and a report can be built from start to end with the keyboard, in Brazilian Portuguese. This record holds what was run and what it showed. No product code or dependency was added; the editor itself is phase R3.

The proof class is **N2 for the three criteria as scripted**. It says nothing at N4: no person used the editor, and no screen reader was run (see "What this proof does not show").

## What was tested

- **Library.** Blockly 13.5.1 from the npm registry (`npm pack blockly@13.5.1`), Apache-2.0, with no run-time dependencies. Apache-2.0 is compatible with GPLv3; it joins the dependency check with the pull request that adds it.
- **Page.** One HTML page with no inline script or style, loading `blockly_compressed.js`, the `pt-br` message file, a script that declares six report blocks (the report itself, a column, a comparison, "all of", "has some ... where", and a run-time question) with Portuguese labels, and a style sheet.
- **Policy.** A local server sent every response with the header the staff interface sends when no cover host is configured (`DEFAULT_POLICY` in `crates/elzevir-web/src/security.rs`):

  ```text
  Content-Security-Policy: default-src 'self'; frame-ancestors 'none'; form-action 'self'
  ```

- **Browser.** Chromium 158 headless through Playwright, on 2026-12-21. Violations were collected from the page's `securitypolicyviolation` events and from console errors.

## Criterion 1: the staff policy

| Configuration | Violations | Result |
|---|---|---|
| Blockly as it ships (`Blockly.inject` with default options) | 2 `style-src-elem`: Blockly adds two `<style>` elements, its common rules (23,220 characters) and the renderer's (2,182) | The editor loads but is unusable: the toolbox is laid out in the page flow and the workspace grows to 1,104 px in a 520 px box |
| `css: false`, with the same rules served as a style sheet file | 1 `style-src-elem`: the renderer still adds its own `<style>` | Usable, with one refused style on every load |
| The above, with a renderer whose constants add no `<style>` | After the first block is drawn, `img-src` violations: the Zelos renderer draws the arrow of every dropdown field from a `data:` image | Usable, dropdown arrows missing |
| The above, with the arrow read from the served file `media/dropdown-arrow.svg` | **0**, through the whole keyboard journey below | Works |

The working configuration needs no change to the policy. It is 11 lines:

```js
class QuietConstants extends Blockly.zelos.ConstantProvider {
  constructor() {
    super();
    this.FIELD_DROPDOWN_SVG_ARROW_DATAURI = '/blockly/media/dropdown-arrow.svg';
  }
  injectCSS_() {}
}
class QuietRenderer extends Blockly.zelos.Renderer {
  makeConstants_() { return new QuietConstants(); }
}
Blockly.blockRendering.register('quiet', QuietRenderer);
```

with `css: false` in the options and Blockly's rules (25,437 bytes, read once from the `<style>` elements of a page with no policy, with the renderer's class name replaced) in a style sheet of Elzevir's own.

Other things checked in the bundle: it has one `data:` address (that arrow), no `eval`, no `new Function`, and no `setAttribute("style", …)`. Blockly positions elements through the style object in script, which the policy allows.

The cost of this route: `injectCSS_` is a protected method and the arrow is a renderer constant, so an upgrade of Blockly must rerun this proof. The R3 browser test that fails on any policy violation is that rerun.

## Criterion 2: size

| File | Bytes | Gzip |
|---|---|---|
| `blockly_compressed.js` (the whole library; Elzevir declares its own blocks, so `blocks_compressed.js` is not needed) | 649,810 | 181,575 |
| `msg/pt-br.js` | 57,023 | 11,323 |
| `msg/en.js` | 49,992 | 10,246 |
| Blockly's style rules, as a file | 25,437 | 5,444 |
| `media/sprites.svg`, `dropdown-arrow.svg`, three cursors | 3,634 | — |

For comparison, the largest script the staff interface serves today is `elzevir-catalog.js` at 153,462 bytes, `htmx` is 51,238, and the Studio's own `elzevir-reports.js` is 42,441. Blockly is 4.2 times the largest and would be loaded only by the Studio editor page.

Two facts of the web layer matter here, read in `crates/elzevir-web/src/assets.rs`: assets are served uncompressed, and with `Cache-Control: public, max-age=3600`. So the editor page costs about 730 KB on its first opening in each hour, on a local network. That is acceptable for a page an analyst opens, not for a desk page; if it is not, compressing assets is a separate change that helps every page. The scripts are compiled into the binary, which grows by the same 0.7 MB.

## Criterion 3: keyboard, in Portuguese

A Playwright script drove the page with key presses only, starting from a button before the editor, and asserted the saved definition after each part. Blockly 13 has keyboard navigation on by default; nothing was configured.

| Keys | What happened (focus role and label as exposed to assistive technology) |
|---|---|
| `Tab`, `Tab`, `Tab` | Toolbox (`treeitem`, `Relatório`), block list, workspace (`figure`, `0 stacks of blocks`). A live region says: `Use the arrow keys to navigate. Press Alt + Shift + A to toggle screenreader accessibility mode.` |
| `T`, `→`, `Enter`, `Enter` | Opens the toolbox, moves to the first block, inserts it in move mode (announced: `Mantenha pressionada a tecla Ctrl e use as teclas de seta para se mover livremente, depois pressione Enter para confirmar a posição.`), confirms |
| `→`, `↓` | To the first field (`button`, `dropdown: exemplares`), then to the columns slot (`figure`, `End Listar, exemplares, colunas`) |
| `T`, `→`, `↓`, `Enter`, `Enter` | Inserts the column block **into the slot that had focus** (announced: `Moving coluna, título inside Listar, …`) |
| `→`, `Enter`, `↓`, `Enter` | Opens the column's choices (`listbox`), picks the next one; the field reads `dropdown: autor principal` |
| `↓`, `↓`, `T`, `↓`, `→`, `Enter`, `Enter` | To the condition slot (`onde`), second toolbox category (`Condições`), inserts the comparison there |
| `→` ×3, `Enter`, `Ctrl+A`, typing, `Enter` | To the text field (`Edit text: 869`), edits it to `869.3` |
| `Ctrl+Z` | Undoes the text edit (asserted) |
| `←` ×3, `Delete` | Back to the comparison block, deletes it (asserted) |
| `W`, `Tab`, `Tab` | Workspace, the close button of Blockly's hint, then the button after the editor: no keyboard trap |

The definition built without a mouse, as Blockly saves it (identifiers and positions left out):

```json
{"type":"report_list","fields":{"ENTITY":"item","SORT":"title","DIR":"asc","LIMIT":50},
 "inputs":{"COLUMNS":{"block":{"type":"report_column","fields":{"FIELD":"author"}}},
           "WHERE":{"block":{"type":"report_compare","fields":{"FIELD":"call_number","OP":"starts","VALUE":"869.3"}}}}}
```

The run ended with 0 policy violations and 0 console errors.

**Finding: the accessibility text is not translated.** The labels above mix languages: `Empty`, `has inputs`, `0 stacks of blocks`, `Moving … inside …`, `dropdown:`, `Edit text:`, `Begin stack`, and `End` are English in the `pt-br` file. Of its 705 messages, 262 carry the English text, and they are concentrated exactly in what version 13 added for the keyboard and screen readers: all the announcements, labels of inputs and fields, and the shortcut names. Some belong to stock blocks Elzevir will not use (the mathematics, logic, and list blocks account for 35, and part of the 51 input labels name inputs of those blocks). The rest, between 150 and 230 messages, must come from Elzevir: phase R3 sets `Blockly.Msg` from the Fluent files in both languages, which is also where the glossary check (`cargo xtask check-terms`) can see them.

## Verdict

1. **Policy: passes**, with `css: false`, Blockly's rules as a style sheet file, and the 11-line renderer above. No change to the staff policy.
2. **Size: acceptable for the editor page only.** 0.7 MB uncompressed, loaded by one page.
3. **Keyboard: passes** as scripted in Chromium: a report with a column, a condition, a changed choice, and an edited value was built, undone, and deleted with keys alone, and focus leaves the editor.
4. **Portuguese: not as shipped.** Between 150 and 230 keyboard and screen reader messages must be supplied by Elzevir. This is known work for R3, not a reason against the library.

With this proof in hand, Paulo chose Blockly 13 for the editor on 2026-12-21 ([ADR 0027](../../adr/0027-compiled-report-queries.md), "Decisions on the open questions").

## What this proof does not show

- **No screen reader was run.** The roles, labels, and announcements above are what the page exposes; how NVDA or Orca reads them, and whether a librarian can follow them, needs a person. Blockly's own page states support for NVDA, JAWS, Narrator, VoiceOver, and ChromeVox ([Blockly accessibility](https://www.blockly.com/accessibility)); nobody verified it here.
- **Firefox was not run.** The container has Chromium only. R3's browser test runs in both, as the repository's CI does.
- **No real report model.** The six blocks were written by hand. In R3 the blocks are generated from the report model, and long lists of fields (an Item has about forty) need a search in the dropdown, which was not tried.
- **Touch and small screens** were not tried.

## How to repeat it

The proof files are not in the repository, because nothing in the product uses them yet. To repeat: unpack `blockly@13.5.1`, serve it and a page as described under "What was tested" from any local server that adds the policy header to every response, and drive it with the key sequence in the table, checking `securitypolicyviolation` events at the end. Phase R3 turns this into a browser test in `e2e/` against the real page.
