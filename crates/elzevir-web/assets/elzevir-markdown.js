// SPDX-License-Identifier: GPL-3.0-or-later
// The Markdown bar of a text field (docs/specs/interface/page-builder.md, item 23).
// The server draws a hidden bar right before each Markdown textarea of a news item, a page
// or a block; this script shows the bars and makes each button write Markdown at the
// cursor, so the text is still plain Markdown that the person can read and change by hand.
// Typing goes through the browser's own "insert text" command where there is one, so
// Ctrl+Z undoes a button like any typing. Ctrl+B, Ctrl+I and Ctrl+K work in the field too.
// The bar is one tab stop: the arrow keys, Home and End move between its buttons.
// Bars in blocks the page editor adds later are shown by the class on the root element.

document.documentElement.classList.add("has-md-bar");

const KEYS = { b: "bold", i: "italic", k: "link" };

/** The textarea a bar writes into: the element right after it. */
const fieldOf = (bar) => {
  const field = bar.nextElementSibling;
  return field instanceof HTMLTextAreaElement ? field : null;
};

/** Writes `text` over the field's range [from, to] and selects [pick, pickEnd] in it. */
const write = (field, from, to, text, pick, pickEnd) => {
  field.focus();
  field.setSelectionRange(from, to);
  // execCommand keeps the browser's undo history; it is missing or refuses in some
  // browsers, and then setRangeText writes the text and the input event is sent by hand.
  let typed = false;
  try {
    typed = document.execCommand("insertText", false, text);
  } catch {
    typed = false;
  }
  if (!typed || field.value.slice(from, from + text.length) !== text) {
    field.setRangeText(text, from, to, "end");
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
  field.setSelectionRange(from + pick, from + pickEnd);
};

/** Wraps the selection in `mark`, or writes a sample word to type over. */
const wrap = (field, mark, sample) => {
  const { selectionStart: from, selectionEnd: to, value } = field;
  const chosen = value.slice(from, to);
  // Spaces stay outside the marks: "**word **" is not bold in Markdown.
  const lead = chosen.match(/^\s*/)?.[0] ?? "";
  const tail = chosen.slice(lead.length).match(/\s*$/)?.[0] ?? "";
  const inner = chosen.slice(lead.length, chosen.length - tail.length) || sample;
  const text = `${lead}${mark}${inner}${mark}${tail}`;
  const start = lead.length + mark.length;
  write(field, from, to, text, start, start + inner.length);
};

/** The whole lines the selection touches: [start, end] in the field's value. */
const linesOf = (field) => {
  const { selectionStart: from, selectionEnd: to, value } = field;
  const start = value.lastIndexOf("\n", from - 1) + 1;
  // A selection that ends right after a line break does not take the next line.
  const last = to > from && value[to - 1] === "\n" ? to - 1 : to;
  const next = value.indexOf("\n", last);
  return [start, next === -1 ? value.length : next];
};

/** Starts each touched line with the prefix `make(n)`, replacing an older one of `old`. */
const prefix = (field, make, old, sample) => {
  const [start, end] = linesOf(field);
  const lines = field.value.slice(start, end).split("\n").map((line) => line.replace(old, ""));
  // An empty single line gets a sample to type over; written lines are kept as they are.
  if (lines.length === 1 && !lines[0]) {
    const text = `${make(0)}${sample}`;
    write(field, start, end, text, make(0).length, text.length);
    return;
  }
  const text = lines.map((line, n) => `${make(n)}${line}`).join("\n");
  const caret = lines.length === 1 ? text.length : 0;
  write(field, start, end, text, caret, text.length);
};

/** Text that must stand as a paragraph of its own: blank lines before and after it. */
const block = (field, text, pick, pickEnd) => {
  const { selectionStart: from, selectionEnd: to, value } = field;
  const before = value.slice(0, from);
  const after = value.slice(to);
  const breaks = (before.match(/\n*$/)?.[0].length ?? 0);
  const gap = before ? "\n".repeat(Math.max(0, 2 - breaks)) : "";
  const trail = after ? "\n".repeat(Math.max(0, 2 - (after.match(/^\n*/)?.[0].length ?? 0))) : "";
  write(field, from, to, `${gap}${text}${trail}`, gap.length + pick, gap.length + pickEnd);
};

const HEADING = /^#{1,6}\s+/;
const LIST = /^(?:[-*+]|\d+[.)])\s+/;
const QUOTE = /^>\s?/;

const actions = {
  bold: (field, bar) => wrap(field, "**", bar.dataset.sampleText ?? "text"),
  italic: (field, bar) => wrap(field, "*", bar.dataset.sampleText ?? "text"),
  heading: (field, bar) => prefix(field, () => "## ", HEADING, bar.dataset.sampleHeading ?? "Heading"),
  subheading: (field, bar) => prefix(field, () => "### ", HEADING, bar.dataset.sampleHeading ?? "Heading"),
  list: (field, bar) => prefix(field, () => "- ", LIST, bar.dataset.sampleItem ?? "Item"),
  numbered: (field, bar) => prefix(field, (n) => `${n + 1}. `, LIST, bar.dataset.sampleItem ?? "Item"),
  quote: (field, bar) => prefix(field, () => "> ", QUOTE, bar.dataset.sampleText ?? "text"),
  link: (field, bar) => {
    const { selectionStart: from, selectionEnd: to, value } = field;
    const words = value.slice(from, to) || bar.dataset.sampleText || "text";
    const address = "https://";
    // The address is selected, to paste or type the real one over it.
    const text = `[${words}](${address})`;
    write(field, from, to, text, words.length + 3, words.length + 3 + address.length);
  },
  table: (field, bar) => {
    const column = bar.dataset.sampleColumn ?? "Column";
    const text = `| ${column} | ${column} |\n| --- | --- |\n|  |  |`;
    block(field, text, 2, 2 + column.length);
  },
  notice: (field, bar) => {
    // A GFM notice (item 31): "Note" is the kind written; the person may change the word to
    // TIP, IMPORTANT, WARNING or CAUTION. A selection becomes the notice's text.
    const { selectionStart: from, selectionEnd: to, value } = field;
    const chosen = value.slice(from, to).trim();
    const words = chosen || bar.dataset.sampleText || "text";
    const head = "> [!NOTE]\n> ";
    const text = `> [!NOTE]\n${words.split("\n").map((line) => (line ? `> ${line}` : ">")).join("\n")}`;
    if (chosen) block(field, text, text.length, text.length);
    else block(field, text, head.length, head.length + words.length);
  },
  image: (field) => {
    const box = document.querySelector(`[data-image-upload][data-target="${CSS.escape(field.id)}"]`);
    box?.querySelector('input[type="file"]')?.click();
  },
};

const run = (bar, name) => {
  const field = fieldOf(bar);
  const action = actions[name];
  if (field && action && !field.disabled && !field.readOnly) action(field, bar);
};

/** The bar's buttons; one of them is the bar's single tab stop. */
const tools = (bar) => [...bar.querySelectorAll("[data-md]")];

const prepare = (bar) => {
  if (bar.dataset.ready) return;
  bar.dataset.ready = "1";
  tools(bar).forEach((tool, n) => {
    tool.tabIndex = n === 0 ? 0 : -1;
  });
};

document.querySelectorAll(".md-bar").forEach(prepare);

document.addEventListener("click", (event) => {
  const tool = event.target instanceof Element ? event.target.closest(".md-bar [data-md]") : null;
  if (!(tool instanceof HTMLButtonElement)) return;
  const bar = tool.closest(".md-bar");
  if (bar) run(bar, tool.dataset.md ?? "");
});

// A pressed button keeps the field's selection: the mouse does not move the focus.
document.addEventListener("mousedown", (event) => {
  if (event.target instanceof Element && event.target.closest(".md-bar [data-md]")) event.preventDefault();
});

document.addEventListener("keydown", (event) => {
  const target = event.target;
  if (target instanceof HTMLTextAreaElement && (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey) {
    const bar = target.previousElementSibling;
    const name = KEYS[event.key.toLowerCase()];
    if (name && bar instanceof HTMLElement && bar.classList.contains("md-bar")) {
      event.preventDefault();
      run(bar, name);
    }
    return;
  }
  if (!(target instanceof HTMLButtonElement) || !target.matches(".md-bar [data-md]")) return;
  const bar = target.closest(".md-bar");
  if (!bar) return;
  prepare(bar);
  const list = tools(bar);
  const at = list.indexOf(target);
  const moves = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: list.length - 1 };
  if (!(event.key in moves)) return;
  event.preventDefault();
  const next = list[(moves[event.key] + list.length) % list.length];
  list.forEach((tool) => {
    tool.tabIndex = tool === next ? 0 : -1;
  });
  next?.focus();
});

// Blocks the page editor adds later get their bars ready when first focused.
document.addEventListener("focusin", (event) => {
  const bar = event.target instanceof Element ? event.target.closest(".md-bar") : null;
  if (bar instanceof HTMLElement) prepare(bar);
});
