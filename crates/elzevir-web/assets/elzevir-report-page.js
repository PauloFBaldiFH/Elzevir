// SPDX-License-Identifier: GPL-3.0-or-later
// The page of the block editor (docs/specs/operations/reports.md, "Page of the block editor"):
// opens the definition the form carries as blocks, and puts the blocks back in it to be saved.
(() => {
  "use strict";

  const form = document.getElementById("report-editor");
  const board = document.getElementById("report-board");
  const said = document.getElementById("report-said");
  const save = form.querySelector("button");
  const carried = form.elements.definition;

  /** Shows the blocks, or gives back nothing when they cannot be shown. */
  async function start() {
    const answer = await fetch(board.dataset.vocabulary);
    if (!answer.ok) throw new Error(`the blocks answered ${answer.status}`);
    const editor = window.ElzevirReportEditor.start(board, await answer.json());
    if (carried.value) editor.show(JSON.parse(carried.value));
    return editor;
  }

  const focus = (node) => window.Blockly.getFocusManager().focusNode(node);

  start().then(
    (editor) => {
      form.addEventListener("submit", (event) => {
        const { definition, gaps } = editor.read();
        if (gaps.length === 0) {
          carried.value = JSON.stringify(definition);
          return;
        }
        event.preventDefault();
        said.textContent = form.dataset.gaps;
        const block = gaps.map((gap) => gap.block && editor.workspace.getBlockById(gap.block)).find(Boolean);
        focus(block ?? editor.workspace);
      });
      save.disabled = false;
      // Not when the page starts elsewhere (a name to give, a refusal) or the person went there.
      if (document.activeElement === document.body) focus(editor.workspace.getTopBlocks(true)[0] ?? editor.workspace);
    },
    (error) => {
      console.error(error);
      said.textContent = form.dataset.failed;
    },
  );
})();
