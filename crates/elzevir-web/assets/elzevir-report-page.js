// SPDX-License-Identifier: GPL-3.0-or-later
// The page of the block editor (docs/specs/operations/reports.md, "Page of the block editor"
// and "Mistakes, result, and unsaved work"): opens the definition the form carries as blocks,
// says what is not finished, runs the blocks beside them, and puts them back in the form to be
// saved.
(() => {
  "use strict";

  const form = document.getElementById("report-editor");
  const board = document.getElementById("report-board");
  const said = document.getElementById("report-said");
  const list = document.getElementById("report-gaps");
  const result = document.getElementById("report-try");
  const carried = form.elements.definition;

  const focus = (node) => window.Blockly.getFocusManager().focusNode(node);

  /** Shows the blocks, or fails when they cannot be shown. */
  async function start() {
    const answer = await fetch(board.dataset.vocabulary);
    if (!answer.ok) throw new Error(`the blocks answered ${answer.status}`);
    const vocabulary = await answer.json();
    const editor = window.ElzevirReportEditor.start(board, vocabulary);
    if (carried.value) editor.show(JSON.parse(carried.value));
    return { editor, words: vocabulary.words };
  }

  /** What a block says before the places for others: "List each Item". */
  function firstLine(block) {
    const first = block.inputList.findIndex((input) => input.type === window.Blockly.inputs.inputTypes.STATEMENT);
    const inputs = first < 0 ? block.inputList : block.inputList.slice(0, first);
    const texts = inputs.flatMap((input) => input.fieldRow.map((field) => field.getText().trim()));
    return texts.filter(Boolean).join(" ");
  }

  /** What is not finished, on each block and in a list that leads to them. */
  function mistakes({ workspace }, words) {
    let marked = [];
    const say = ({ block, what }) => {
      const text = words[`gap-${what}`];
      const at = block && workspace.getBlockById(block);
      return { at, text, line: at ? words["gap-in"].replace("%1", text).replace("%2", firstLine(at)) : text };
    };
    return {
      get shown() {
        return !list.hidden;
      },
      show(gaps) {
        for (const block of marked) if (!block.disposed) block.setWarningText(null);
        const all = gaps.map(say);
        const texts = new Map();
        for (const { at, text } of all) if (at) texts.set(at, [...(texts.get(at) ?? []), text]);
        for (const [block, own] of texts) block.setWarningText([...new Set(own)].join("\n"));
        marked = [...texts.keys()];
        list.querySelector("ul").replaceChildren(
          ...all.map(({ at, line }) => {
            const item = document.createElement("li");
            const button = document.createElement("button");
            button.type = "button";
            button.textContent = line;
            button.addEventListener("click", () => {
              focus(at ?? workspace);
              if (at) workspace.centerOnBlock(at.id);
            });
            item.append(button);
            return item;
          }),
        );
        list.hidden = gaps.length === 0;
      },
    };
  }

  function work({ editor, words }) {
    const { workspace } = editor;
    const wrong = mistakes(editor, words);
    const opened = JSON.stringify(editor.read());
    const refused = form.dataset.unsaved === "true";

    /** The definition, or nothing after showing what is missing. */
    const finished = () => {
      const { definition, gaps } = editor.read();
      wrong.show(gaps);
      if (gaps.length === 0) return definition;
      said.textContent = "";
      list.querySelector("button").focus();
      return null;
    };

    let waiting = false;
    workspace.addChangeListener((event) => {
      if (event.isUiEvent || waiting) return;
      waiting = true;
      // After the editor put every block in step with the change.
      setTimeout(() => {
        waiting = false;
        const read = editor.read();
        form.dataset.unsaved = String(refused || JSON.stringify(read) !== opened);
        if (!wrong.shown) return;
        // The list may hold the focus only while the person is in it, not on the board.
        wrong.show(read.gaps);
        if (read.gaps.length === 0) said.textContent = form.dataset.sound;
      });
    });

    form.addEventListener("submit", (event) => {
      const definition = finished();
      if (definition) carried.value = JSON.stringify(definition);
      else event.preventDefault();
    });

    /** Runs a definition with the fields of a form, and shows what came of it. */
    let last = null;
    const run = async (definition, fields) => {
      last?.abort();
      const asking = (last = new AbortController());
      const body = new URLSearchParams(fields);
      body.set("csrf", form.elements.csrf.value);
      body.set("name", form.elements.name.value);
      body.set("definition", definition);
      result.setAttribute("aria-busy", "true");
      try {
        const answer = await fetch(result.dataset.address, { method: "POST", body, redirect: "error", signal: asking.signal });
        const part = await answer.text();
        // The server says nothing of a report it does not accept: the blocks allow none so far.
        if (!part) throw new Error(`the report answered ${answer.status}`, { cause: answer.status === 422 ? form.dataset.notAccepted : undefined });
        result.innerHTML = part;
        result.dataset.ran = definition;
      } catch (error) {
        if (asking.signal.aborted) return;
        console.error(error);
        const failed = document.createElement("p");
        failed.className = "codes-alert codes-refused";
        failed.tabIndex = -1;
        failed.autofocus = true;
        failed.textContent = error.cause ?? form.dataset.noAnswer;
        result.replaceChildren(failed);
      }
      result.removeAttribute("aria-busy");
      result.querySelector("[autofocus]")?.focus();
    };
    const runBlocks = () => {
      const definition = finished();
      if (!definition) return;
      const questions = result.querySelector(".report-questions");
      const fields = questions ? [...new FormData(questions), ["asked", "true"]] : [];
      run(JSON.stringify(definition), fields);
    };
    result.addEventListener("submit", (event) => {
      // The rows of a number, and a tool, go to a tab of their own, as the button says.
      if (["cell", "to"].includes(event.submitter?.name)) return;
      event.preventDefault();
      // Another page or another order is of the lines on the screen, not of the blocks as they
      // are now.
      if (event.target.matches(".report-questions")) runBlocks();
      else {
        const fields = new FormData(event.target);
        const { name, value } = event.submitter ?? {};
        // The form carries the order of now under the name the headings have.
        if (name) fields.set(name, value);
        run(result.dataset.ran, [...fields, ["asked", "true"]]);
      }
    });

    const does = { run: runBlocks, undo: () => workspace.undo(false), redo: () => workspace.undo(true) };
    for (const button of form.querySelectorAll("[data-does]")) button.addEventListener("click", does[button.dataset.does]);
    for (const button of form.querySelectorAll("button")) button.disabled = false;

    new ResizeObserver(() => window.Blockly.svgResize(workspace)).observe(board);
    // Not when the page starts elsewhere (a name to give, a refusal) or the person went there.
    // The browser gives the focus to what asks for it only when it first draws the page, which may
    // be after this: the blocks would take the focus from a refusal, for good.
    if (document.activeElement === document.body || document.activeElement.matches("[data-started]")) {
      const asks = document.querySelector(".report-studio [autofocus]");
      if (asks) asks.focus();
      else focus(workspace.getTopBlocks(true)[0] ?? workspace);
    }
  }

  start().then(work).catch((error) => {
    console.error(error);
    said.textContent = form.dataset.failed;
  });
})();
