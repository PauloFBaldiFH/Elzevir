// SPDX-License-Identifier: GPL-3.0-or-later
// The desk without a server (docs/specs/circulation/offline.md, section 7), by keyboard, in
// Chromium and Firefox: the pages of the window with its commands played by this script. The
// commands themselves have their tests in desktop/src.
//
// Usage: node desktop-desk.mjs [browser ...]
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { dirname, extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

import * as playwright from "playwright";
const names = process.argv.length > 2 ? process.argv.slice(2) : ["chromium", "firefox"];
const root = join(dirname(fileURLToPath(import.meta.url)), "..", "desktop");
const types = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" };
const policy = JSON.parse(await readFile(join(root, "tauri.conf.json"), "utf8")).app.security.csp;

const server = createServer(async (request, response) => {
  const path = normalize(new URL(request.url, "http://ui").pathname);
  try {
    const body = await readFile(join(root, "ui", path === "/" ? "index.html" : path));
    response.writeHead(200, { "content-type": types[extname(path)] ?? "text/html", "content-security-policy": policy });
    response.end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));

const ftl = await readFile(join(root, "locales", "en.ftl"), "utf8");
const texts = Object.fromEntries([...ftl.matchAll(/^(desk-[\w-]+) = (.*)$/gm)].map(([, key, value]) =>
  [key, value.replace(/\{ \$(\w+) \}/g, "{$1}")]));

// The window's side, in the page: a journal that takes 60 ms to write.
function play(texts) {
  const journal = { operations: [], last: 0, upto: 0, running: false, refuse: null, open: null, sent: [], answer: null };
  window.journal = journal;
  const view = (more = {}) => ({
    operations: journal.operations.map((done) => ({ ...done })),
    unread: 0,
    handed: journal.operations.length > 0 && journal.operations.every((done) => done.number <= journal.upto),
    erasable: journal.operations.some((done) => done.number <= journal.upto),
    number: null,
    already: false,
    ...more,
  });
  const commands = {
    bar_open: ({ changes }) => {
      journal.tell = (message) => changes.onmessage(message);
      return { view: "web", running: false, update: null, kept: false, language: "en", desk: texts,
        labels: { show_panel: "Panel", show_catalog: "Catalog", dismiss: "Dismiss", close_cancel: "Cancel", server_stopped: "Stopped" } };
    },
    show_desk: () => null,
    show_web: () => null,
    journal_open: () => { if (journal.open) throw journal.open; return view(); },
    journal_set_aside: () => { journal.open = null; return view(); },
    journal_record: ({ typed }) => {
      if (journal.refuse) throw journal.refuse;
      const { amount, ...act } = typed;
      if (amount) act.cents = Math.round(Number(amount.replace(",", ".")) * 100);
      journal.operations.push({ number: ++journal.last, at: "2026-12-07T10:30:15", act });
      return view({ number: journal.last });
    },
    journal_undo: ({ number }) => {
      journal.operations = journal.operations.filter((done) => done.number !== number);
      return view();
    },
    journal_save: () => { journal.upto = journal.last; return view(); },
    journal_send: ({ branch }) => {
      journal.sent.push(branch);
      if (journal.answer.step === "branch" && branch !== null) return { step: "confirm" };
      return { ...journal.answer, view: view() };
    },
    journal_erase: () => {
      journal.operations = journal.operations.filter((done) => done.number > journal.upto);
      journal.last = journal.upto = 0;
      for (const done of journal.operations) done.number = ++journal.last;
      return view();
    },
  };
  let callbacks = 0;
  window.__TAURI_INTERNALS__ = {
    transformCallback: () => ++callbacks,
    unregisterCallback: () => {},
    invoke: async (name, args) => {
      if (name.startsWith("journal_")) await new Promise((resolve) => setTimeout(resolve, 60));
      return commands[name](args);
    },
  };
}

async function walk(name) {
  const browser = await playwright[name].launch();
  const page = await browser.newPage({ viewport: { width: 1100, height: 720 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (error) => errors.push(`${error}`));
  await page.addInitScript(play, texts);
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  const focused = () => page.evaluate(() => document.activeElement.id);
  const recorded = (count) => page.waitForFunction((count) => window.journal.operations.length === count
    && document.querySelectorAll("#desk-rows tr").length === count, count);
  const scan = async (text) => { await page.keyboard.type(text); await page.keyboard.press("Enter"); };

  await page.getByRole("button", { name: "Work without the server" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement.id === "desk-card");
  await page.getByText(texts["desk-none"]).waitFor();

  // A card, then Items one after the other, faster than the disk writes.
  await scan("0042");
  assert.equal(await focused(), "desk-barcode");
  for (const item of ["39001", "39002", "39003", "39004"]) await scan(item);
  await recorded(4);
  assert.deepEqual(await page.evaluate(() => window.journal.operations.map((done) => [done.act.card, done.act.barcode])),
    [["0042", "39001"], ["0042", "39002"], ["0042", "39003"], ["0042", "39004"]]);
  assert.equal(await page.locator("#desk-barcode").inputValue(), "");
  assert.match(await page.locator("#desk-said").textContent(), /^Recorded: Checkout · 0042 · 39004$/);

  // F2 is the next patron: the card before is gone.
  await page.keyboard.press("F2");
  assert.equal(await focused(), "desk-card");
  assert.equal(await page.locator("#desk-card").inputValue(), "");

  await page.keyboard.press("F3");
  assert.equal(await focused(), "desk-barcode");
  assert.equal(await page.locator("#desk-card").isVisible(), false);
  await scan("39001");
  await recorded(5);

  await page.keyboard.press("F4");
  await scan("0042");
  assert.equal(await focused(), "desk-amount");
  await scan("10,50");
  await recorded(6);
  assert.equal(await page.locator("#desk-rows tr").first().locator("td").nth(3).textContent(), "10.50");

  // What was not recorded stays on the screen, and the next one goes on.
  await page.keyboard.press("F3");
  await page.evaluate(() => { window.journal.refuse = "The disk is full."; });
  await scan("39009");
  const failure = page.locator("#desk-failures p");
  await failure.waitFor();
  assert.match(await failure.textContent(), /^Not recorded: Return · 39009\. The disk is full\./);
  await page.evaluate(() => { window.journal.refuse = null; });
  await scan("39002");
  await recorded(7);
  assert.equal(await failure.count(), 1);
  await failure.getByRole("button", { name: "Dismiss" }).click();
  assert.equal(await failure.count(), 0);
  assert.equal(await focused(), "desk-barcode");

  await page.getByRole("button", { name: "Undo: Return · 39002" }).click();
  await recorded(6);
  assert.match(await page.locator("#desk-said").textContent(), /^Undone: Return · 39002$/);

  // Nothing is erased before a file, nor without the answer.
  await page.locator("#desk summary").click();
  const erase = page.locator("#desk-erase");
  assert.equal(await erase.isVisible(), false);
  await page.locator("#desk-save").click();
  await erase.waitFor();
  assert.equal(await page.locator("#desk-saved").isVisible(), true);
  await page.keyboard.press("F3");
  await scan("39005");
  await recorded(7);
  assert.equal(await page.locator("#desk-saved").isVisible(), false);
  await erase.click();
  assert.equal(await focused(), "desk-erase-no");
  await page.keyboard.press("Enter");
  assert.equal(await page.evaluate(() => window.journal.operations.length), 7);
  await erase.click();
  await page.locator("#desk-erase-yes").click();
  await recorded(1);
  assert.equal(await page.locator("#desk-rows tr").first().locator("td").nth(3).textContent(), "39005");

  // Sending waits for a server, asks for the branch once, and leaves the rest to its page.
  const send = page.getByRole("button", { name: "Send to the server" });
  const bar = page.locator("#notice");
  const tell = (event) => page.evaluate((event) => window.journal.tell(event), event);
  assert.equal(await send.isDisabled(), true);
  assert.equal(await page.locator("#desk-wait").isVisible(), true);
  await tell({ kind: "server", running: true });
  await page.evaluate(() => { window.journal.answer = { step: "sign_in" }; });
  await send.click();
  await page.waitForFunction((text) => document.querySelector("#notice").textContent === text, texts["desk-sign-in"]);
  await tell({ kind: "view", view: "web" });
  await page.evaluate(() => {
    window.journal.answer = { step: "branch", branches: [{ id: 1, name: "Central", selected: false }, { id: 2, name: "North", selected: true }] };
  });
  await page.getByRole("button", { name: texts["desk-send-again"] }).click();
  await page.waitForFunction(() => document.activeElement.id === "desk-branch");
  assert.equal(await page.locator("#desk-branch").inputValue(), "2");
  await send.click();
  await page.waitForFunction((text) => document.querySelector("#notice").textContent === text, texts["desk-confirm"]);
  assert.deepEqual(await page.evaluate(() => window.journal.sent), [null, null, 2]);
  await recorded(1);
  await page.evaluate(() => { window.journal.operations = []; });
  await tell({ kind: "received", text: "It has them.", view: { operations: [], unread: 0, handed: false, erasable: false } });
  assert.equal(await bar.textContent(), "It has them.");
  await recorded(0);
  assert.equal(await send.isDisabled(), true);

  // With the server back and nothing to send, the way in goes; without a server it returns.
  assert.equal(await page.locator("#desk-open").isVisible(), false);
  await tell({ kind: "server", running: false });

  // F12 leaves; a journal without its key says so and offers to begin another.
  await page.keyboard.press("F12");
  assert.equal(await page.locator("#desk").isVisible(), false);
  await page.evaluate(() => { window.journal.open = { text: "It cannot be read.", unreadable: true }; });
  await page.locator("#desk-open").click();
  await page.getByRole("button", { name: texts["desk-set-aside"] }).click();
  await page.waitForFunction(() => window.journal.open === null);
  await page.keyboard.press("F12");
  await page.evaluate(() => { window.journal.open = { text: "No password store.", unreadable: false }; });
  await page.locator("#desk-open").click();
  await failure.waitFor();
  assert.equal(await failure.getByRole("button").count(), 1);

  // Every field and button has a name.
  for (const role of ["textbox", "button", "radio"]) {
    for (const one of await page.getByRole(role).all()) assert.notEqual((await one.evaluate((node) =>
      node.getAttribute("aria-label") || node.textContent || node.labels?.[0]?.textContent || "")).trim(), "");
  }
  assert.deepEqual(errors, []);
  await browser.close();
  console.log(`desk: ${name} ok`);
}

try {
  for (const name of names) await walk(name);
} finally {
  server.close();
}
