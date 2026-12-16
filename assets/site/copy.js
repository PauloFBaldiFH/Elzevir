// SPDX-License-Identifier: GPL-3.0-or-later

// Copy buttons of the command boxes on the landing page. Each button is
// written in the page with the `hidden` attribute and its texts in the page's
// own language, so nothing dead shows where scripts do not run or the browser
// has no clipboard API. This module only reveals the buttons and answers a
// press: it copies the command and says so on the button and, for a screen
// reader, in the status line of the box group.

// How long the button says what happened before it reads "Copy" again.
const FEEDBACK_MS = 2000;

/**
 * Selects the command's text, so one keystroke copies it when the browser
 * refused to write to the clipboard.
 */
function selectCommand(code) {
  const selection = window.getSelection();
  if (!selection) {
    return;
  }
  const range = document.createRange();
  range.selectNodeContents(code);
  selection.removeAllRanges();
  selection.addRange(range);
}

/** Wires one command box: its `<code>`, its button and the shared status line. */
function setUpCommand(box) {
  const code = box.querySelector("code");
  const button = box.querySelector("button.copy");
  if (!code || !button) {
    return;
  }
  const status = box.closest(".commands")?.querySelector('[role="status"]') ?? null;
  const idleLabel = button.textContent;
  let resetTimer = 0;

  const show = (label, state) => {
    button.textContent = label;
    button.dataset.state = state;
    if (status) {
      status.textContent = label;
    }
    window.clearTimeout(resetTimer);
    resetTimer = window.setTimeout(() => {
      button.textContent = idleLabel;
      delete button.dataset.state;
      if (status) {
        status.textContent = "";
      }
    }, FEEDBACK_MS);
  };

  button.addEventListener("click", () => {
    navigator.clipboard.writeText(code.textContent).then(
      () => show(button.dataset.copied ?? idleLabel, "copied"),
      () => {
        selectCommand(code);
        show(button.dataset.failed ?? idleLabel, "failed");
      },
    );
  });
  button.hidden = false;
}

if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
  for (const box of document.querySelectorAll(".command")) {
    setUpCommand(box);
  }
}
