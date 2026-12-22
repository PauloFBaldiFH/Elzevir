// SPDX-License-Identifier: GPL-3.0-or-later
// The list of cords in the canvas (docs/specs/catalog/cord-list.md, items 10 to 14;
// evolution roadmap item W3-07): `C` on a block opens its relations with the focus on the
// first; the arrows, `Home` and `End` go through them; `Enter` goes to the block at the
// other end, on the page or not; `Esc` returns to the block. The canvas keeps still behind
// the list, and an edit that was not sent is never lost by following a line. No step uses
// Tab or the pointer once the page is open, but the one that checks the link.
//
// The cords themselves say each role, and that one was not given (items 15 and 16); `E` on a
// line gives it, and the canvas is read again with it (items 17 to 20).
//
// Usage: node catalog-cords.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node catalog-cords.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

/** A MARC21 record from `[tag, data]` fields, data fields with indicators and subfields. */
function marcRecord(fields) {
  let directory = "";
  let body = "";
  for (const [tag, data] of fields) {
    const field = `${data}\x1e`;
    directory += tag + String(Buffer.byteLength(field)).padStart(4, "0") + String(Buffer.byteLength(body)).padStart(5, "0");
    body += field;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  const leader = String(total).padStart(5, "0") + "nam a22" + String(base).padStart(5, "0") + " a 4500";
  return Buffer.from(leader + directory + body + "\x1d");
}

/**
 * Fictional records: a Work with an author, an illustrator, a contributor of no given role
 * and a subject, with three Items; and enough Works of the same author for two pages of
 * its list and two pages of the listing.
 */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-cords-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const author = ["100", "1 \x1faAndrade, Lucia Ferraz\x1feauthor"];
  const records = [
    marcRecord([
      ["001", "e2ecords0"],
      author,
      ["245", "10\x1faCaminho da memoria"],
      ["650", " 4\x1faNavegacao"],
      ["700", "1 \x1faGusmao, Iris\x1feillustrator"],
      ["700", "1 \x1faQuadros, Davi"],
    ]),
  ];
  for (let number = 1; number <= 60; number += 1) {
    const two = String(number).padStart(2, "0");
    records.push(marcRecord([["001", `e2ecords${number}`], author, ["245", `10\x1faDiario ${two}`]]));
  }
  // One Work per browser, since each gives a role that stays.
  for (const name of browsers) {
    records.push(
      marcRecord([
        ["001", `e2eroles${name}`],
        ["100", "1 \x1faTelles, Nair\x1feauthor"],
        ["245", `10\x1faVozes ${name}`],
        ["651", " 4\x1faPorto Velho"],
        ["700", "1 \x1faQuadros, Davi"],
        ["700", "1 \x1faGusmao, Iris\x1feautora do prefacio e das notas de rodape"],
      ]),
    );
  }
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(records));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances WHERE title = 'Caminho da memoria'",
  );
  for (const barcode of ["000201", "000202", "000203"]) item.run(barcode);
  db.close();
  return dir;
}

async function serve(dir) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies"]);
  const base = await new Promise((resolve, reject) => {
    let output = "";
    const read = (chunk) => {
      output += chunk;
      const found = output.match(/listening on (http:\/\/\S+)/);
      if (found) resolve(found[1]);
    };
    server.stdout.on("data", read);
    server.stderr.on("data", read);
    server.on("exit", (code) => reject(new Error(`server exited ${code}: ${output}`)));
  });
  return { server, base };
}

/** Waits until `found` answers something, and returns it. */
async function until(page, found, what) {
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

/** The name of the block with the focus, or `undefined`. */
const focusedBlock = (page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    return active?.matches?.("[data-block]") ? active.dataset.block : undefined;
  });

/** The text of the line with the focus, or `undefined`. */
const focusedLine = (page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    return active?.matches?.("dialog[open] .cord-line, dialog[open] .cord-pages a") ? active.textContent.replace(/\s+/g, " ").trim() : undefined;
  });

async function check(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const press = (key) => page.keyboard.press(key);
  const dialog = page.locator("dialog.move-dialog");
  const isOpen = () => dialog.evaluate((element) => element.open);
  const closed = (what) => until(page, async () => !(await isOpen()), `${name}: ${what}`);
  const line = (start, what) =>
    until(page, async () => {
      const text = await focusedLine(page);
      return text?.startsWith(start) ? text : undefined;
    }, `${name}: ${what}`);
  const onBlock = (kind, what) =>
    until(page, async () => {
      const block = await focusedBlock(page);
      return block?.startsWith(kind) ? block : undefined;
    }, `${name}: ${what}`);
  /** The number of lines, read once the focus is in the list. */
  const lines = () => dialog.locator(".cord-line").count();

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  await page.goto(`${base}/equipe/acervo?q=caminho`);
  await page.locator("summary.family-row").first().focus();
  await press("g");
  await press("w");
  const work = await onBlock("obra-", "G W");

  // C lists the Work's relations, with the role of each, and says which was not given.
  await press("c");
  await line("written by Andrade, Lucia Ferraz · main entry · author", "C opens the list on its first line");
  assert.deepEqual(
    (await dialog.locator(".cord-line").allTextContents()).map((text) => text.replace(/\s+/g, " ").trim()),
    [
      "written by Andrade, Lucia Ferraz · main entry · author",
      "contribution Gusmao, Iris · illustrator",
      "contribution Quadros, Davi · role not given",
      "about Navegacao · topic",
      "edition Caminho da memoria",
    ],
    `${name}: the Work's relations`,
  );

  // The arrows stop at the ends; the canvas's keys do nothing here.
  await press("ArrowUp");
  await line("written by", "↑ stops at the first line");
  await press("ArrowDown");
  await line("contribution Gusmao", "↓ goes to the next line");
  await press("End");
  await line("edition", "End goes to the last");
  await press("ArrowDown");
  await line("edition", "↓ stops at the last line");
  await press("n");
  await press("e");
  await press("m");
  assert.equal(await page.locator(".record-form:visible").count(), 0, `${name}: no key of the canvas acts behind the list`);
  assert.ok(await isOpen(), `${name}: the list is still open`);
  await press("Home");
  await line("written by", "Home goes to the first");

  // Esc returns to the block; the family stays open.
  await press("Escape");
  await closed("Esc closes the list");
  assert.equal(await onBlock("obra-", "the focus back"), work, `${name}: Esc returns to the block`);

  // Enter follows a line, in the drawing's two directions: Work, Instance, Item, Instance.
  await press("c");
  await line("written by", "C again");
  await press("End");
  await press("Enter");
  const instance = await onBlock("instancia-", "Enter goes to the Instance");
  await press("c");
  await line("edition of Caminho da memoria", "C on an Instance");
  assert.equal(await lines(), 4, `${name}: its Work and three Items`);
  await press("ArrowDown");
  await line("item 000201 · Available", "an Item by its barcode and its signal");
  await press("Enter");
  await onBlock("exemplar-", "Enter goes to the Item's badge");
  await press("c");
  await line("item of Caminho da memoria", "C on an Item");
  await press("Enter");
  assert.equal(await onBlock("instancia-", "back to the Instance"), instance, `${name}: the Item's own Instance`);

  // A hidden column is shown again, and the focus of another block undone.
  await press("Enter");
  await until(page, () => page.locator(".card-instance.focused").count(), `${name}: the Instance in focus`);
  await page.evaluate(() => document.querySelector('button[data-toggle="auth"]').click());
  await page.locator(".card-work").first().focus();
  await press("c");
  await line("written by", "C with the Authorities hidden");
  await press("Enter");
  const author = await onBlock("autoridade-", "Enter shows the Authorities column again");
  assert.equal(await page.locator('button[data-toggle="auth"]').getAttribute("aria-pressed"), "true", `${name}: the column's button says so`);

  // An edit not sent stays: a line that leaves the page asks first.
  await page.locator(".card-work").first().focus();
  await press("e");
  const form = page.locator(".card-work .record-form").first();
  await until(page, () => form.isVisible(), `${name}: E opens the Work's form`);
  const field = form.locator('input[type="text"]:not([readonly])').first();
  await field.fill(`${await field.inputValue()} (e2e)`);
  await page.evaluate((block) => document.querySelector(`[data-block="${block}"]`).focus(), author);
  await press("c");
  await line("main entry of Caminho da memoria", "C on the author");
  await press("ArrowDown");
  await line("main entry of Diario 01", "the author's next Work");
  await press("Enter");
  await until(page, () => form.locator(".form-discard").isVisible(), `${name}: the question comes before leaving`);
  assert.match(await field.inputValue(), /\(e2e\)$/, `${name}: the typed value is still there`);
  assert.match(page.url(), /q=caminho/, `${name}: the page did not change`);
  await form.locator(".form-discard [data-action=discard]").click();

  // A long list goes page by page, inside the dialog.
  await page.evaluate((block) => document.querySelector(`[data-block="${block}"]`).focus(), author);
  await press("c");
  await line("main entry of Caminho", "the author's list");
  assert.equal(await lines(), 50, `${name}: 50 lines a page`);
  assert.match(await dialog.textContent(), /61 relationships, page 1 of 2/, `${name}: the total and the page`);
  await press("End");
  await line("Next page", "End reaches the link to the next page");
  await press("Enter");
  await line("main entry of Diario 50", "the next page starts on its first line");
  assert.ok(await isOpen(), `${name}: still in the dialog`);

  // A Work of another page of the listing: its family opens with the focus on the block.
  await press("ArrowDown");
  await line("main entry of Diario 51", "a Work outside the page");
  await press("Enter");
  await page.waitForURL(/at=w\d+/);
  const other = await onBlock("obra-", "the focus on the Work of the other page");
  assert.notEqual(other, work);
  const title = await page.locator(`[data-block="${other}"] .title-main`).textContent();
  assert.equal(title.trim(), "Diario 51", `${name}: the Work the line named`);

  // The block's link does what C does, and in a new tab it is a page with the same lines.
  const link = page.locator(`[data-block="${other}"] [data-action="cords"]`);
  await link.click();
  await line("written by Andrade", "the link opens the list");
  await press("Escape");
  await closed("Esc closes it");
  await page.goto(new URL(await link.getAttribute("href"), base).href);
  assert.equal(await page.locator("main .cord-line").count(), 2, `${name}: the page has the Work's two lines`);
  await page.locator("main .cord-line").last().click();
  await onBlock("instancia-", "a line of the page leads to the block");

  await context.close();
}

/** The roles on the cords, and one given by keyboard alone. */
async function checkRoles(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const press = (key) => page.keyboard.press(key);
  const dialog = page.locator("dialog.move-dialog");
  const line = (start, what) => until(page, async () => (await focusedLine(page))?.startsWith(start), `${name}: ${what}`);
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  await page.goto(`${base}/equipe/acervo?q=vozes+${name}`);
  await page.locator("summary.family-row").first().focus();
  await press("g");
  await press("w");
  const work = await until(page, () => focusedBlock(page), `${name}: G W`);
  const drawn = () => page.locator("svg.cords text").allTextContents();
  const broken = () => page.locator("svg.cords .cord-path.missing").count();

  // Each authority's cord says its role or its kind; a long one is cut, and a missing one is
  // said and drawn apart.
  const labels = await until(page, async () => {
    const texts = await drawn();
    return texts.includes("author") ? texts : undefined;
  }, `${name}: the labels of the cords`);
  for (const label of ["author", "no role", "place"]) assert.ok(labels.includes(label), `${name}: ${label} in ${labels}`);
  assert.ok(labels.some((label) => /^autora.*…$/.test(label)), `${name}: a long role is cut: ${labels}`);
  assert.equal(await broken(), 1, `${name}: one broken cord`);
  assert.equal(await page.locator("svg.cords .cord-path.dotted").count(), 1, `${name}: the subject's cord is dotted`);

  // E opens the field of the line; Esc closes it and leaves the list open.
  await press("c");
  await line("written by Telles", "the Work's list");
  await press("ArrowDown");
  await line("contribution Quadros, Davi · role not given", "the contributor of no given role");
  const role = dialog.locator(".cord-role[open] [name=papel]");
  await press("e");
  await until(page, () => role.evaluate((field) => field === document.activeElement), `${name}: E goes to the field`);
  await page.keyboard.type("tr");
  await press("Escape");
  await line("contribution Quadros", "Esc returns to the line");
  assert.ok(await dialog.evaluate((element) => element.open), `${name}: Esc in the field keeps the list open`);
  assert.equal(await dialog.locator(".cord-role[open]").count(), 0, `${name}: the field is closed`);

  // The LC relators are offered; a role too long is refused with what was typed kept.
  await press("F2");
  await until(page, () => page.locator('#lc-relators option[value="trl"]').count(), `${name}: the relators`);
  await role.fill("x".repeat(101));
  await press("Enter");
  await until(page, () => dialog.locator(".cord-role .field-error").count(), `${name}: the refusal beside the field`);
  assert.equal(await role.inputValue(), "x".repeat(101), `${name}: what was typed is kept`);
  await role.fill("trl");
  await press("Enter");
  await until(page, async () => (await focusedLine(page))?.startsWith("contribution Quadros, Davi · translator"), `${name}: the line says the role`);
  assert.match(await dialog.textContent(), /The role was saved\./, `${name}: and the list that it was saved`);

  // Closing the list reads the canvas again, on the block it was opened from.
  await press("Escape");
  await until(page, async () => (await broken()) === 0 && (await drawn()).includes("translator"), `${name}: the cord says the role`);
  assert.equal(await until(page, () => focusedBlock(page), `${name}: the focus after`), work, `${name}: the focus is on the Work`);

  // The public record keeps the kinds of link on one label, and no cord is drawn apart.
  await page.goto(`${base}/search?q=vozes+${name}`);
  const record = await page.locator('a[href^="/record/"]').first().getAttribute("href");
  await page.goto(new URL(record, base).href);
  // Its one label is drawn only where the font leaves room for it, so the cords are awaited.
  await until(page, () => page.locator("svg.cords .cord-path").count(), `${name}: the cords of the public record`);
  const open = await drawn();
  const said = await page.locator(".card-work").first().getAttribute("data-cord-label");
  assert.equal(said, "written by|contribution|contribution|about", `${name}: the kinds of link of the public record`);
  assert.ok(!open.includes("translator") && !open.includes("no role"), `${name}: no role on the public record: ${open}`);
  assert.equal(await page.locator("svg.cords :is(.missing, .dotted)").count(), 0, `${name}: the public cords as they were`);
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base);
      console.log(`${name}: every relation is read and followed by keyboard`);
      await checkRoles(name, browser, base);
      console.log(`${name}: the cords say each role, and one is given by keyboard`);
    } finally {
      await browser.close();
    }
  }
} finally {
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
