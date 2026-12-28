// SPDX-License-Identifier: GPL-3.0-or-later
// Changing one property in many records from the list of titles
// (docs/specs/catalog/record-batches.md, items 26 to 33; evolution roadmap item W3-05): the
// bar of the selection opens the page with the records chosen; the property, the action and
// the value are given by keyboard in the fields of the record form; the preview writes
// nothing and takes the focus; what is typed after it takes it away; a record changed
// meanwhile writes nothing and brings the new count; the result is a page of its own;
// leaving with something typed asks first; and a batch found in the list is undone by its
// number, but for the record corrected by hand since. A change is kept as a template and used again
// (items 42 to 44).
//
// Usage: node record-batch.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node record-batch.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const titles = ["Caderno do rio", "Mapa da serra", "Roteiro da ilha"];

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

/** Three fictional books of one publisher, written in two ways. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-record-batch-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const record = (title, index) =>
    marcRecord([
      ["001", `e2ebatch${index}`],
      ["245", `10\x1fa${title}`],
      ["260", `  \x1fb${index === 2 ? "Editora Azul" : "Ed. Azul"}`],
    ]);
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(titles.map(record)));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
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

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  const answer = page.locator(".record-batch-answer");
  const seen = (scope, text, what) => scope.getByText(text).first().waitFor({ timeout: 15000 }).catch(() => assert.fail(`${name}: ${what}: "${text}"`));
  // The browser gives the focus (`autofocus`) as it draws the page, which may be after the
  // field is there: whether the focus comes, not whether it is there already.
  const focused = (matches) => page
    .waitForFunction((selector) => document.activeElement?.matches(selector), matches)
    .then(() => true, () => false);
  const publishers = (db) => db.prepare("SELECT publisher FROM instances ORDER BY id").all().map((row) => row.publisher);

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // Three titles selected, and the bar opens the page with them.
  await page.goto(`${base}/equipe/acervo`);
  for (const title of titles) await page.locator("li.family", { hasText: title }).locator("input.family-select").check();
  await page.locator("a.selection-record-batch").focus();
  await page.keyboard.press("Enter");
  await seen(page.locator("main"), "3 Instances", "the records chosen");
  assert.ok(await focused("#batch-what"), `${name}: the focus is on the property`);

  // The property, then the action, then the text, by keyboard.
  await page.selectOption("#batch-what", "instance.provisionActivity.agent");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  // The script of the page runs once it is read, before its `load`: wait for that, and not for
  // the first field to be on the page.
  await page.waitForURL(/what=instance\.provisionActivity\.agent/);
  await page.locator('input[name="how"][value="replace"]').check();
  assert.ok(await page.locator(".record-batch-values").isHidden(), `${name}: the fields of another action are out of sight`);
  await page.getByRole("button", { name: "Continue" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/how=replace/);
  // An Enter pressed before the scripts of the page run loses nothing (item 33).
  const slow = await context.newPage();
  let release;
  const held = new Promise((resolve) => { release = resolve; });
  await slow.route(/\/static\/elzevir-(catalog|record-batch)\.js/, async (route) => {
    await held;
    await route.continue();
  });
  const address = page.url();
  await slow.goto(address, { waitUntil: "commit" });
  await slow.locator("#batch-find").fill("Ed. Azul");
  await slow.locator("#batch-with").fill("Editora Azul");
  await slow.keyboard.press("Enter");
  await slow.waitForTimeout(300);
  assert.equal(slow.url(), address, `${name}: an early Enter does not leave the page`);
  assert.equal(await slow.locator("#batch-find").inputValue(), "Ed. Azul", `${name}: what was typed stays`);
  release();
  await slow.locator(".record-batch-values button[type=submit]:enabled").waitFor();
  await slow.locator("#batch-with").press("Enter");
  await slow.locator(".record-batch-answer").getByText("2 records will change").first().waitFor();
  await slow.close();
  await page.bringToFront();
  assert.ok(await focused("#batch-find"), `${name}: the focus is on the first field`);
  await page.keyboard.type("Ed. Azul");
  await page.keyboard.press("Tab");
  await page.keyboard.type("Editora Azul");
  await page.keyboard.press("Enter");
  await seen(answer, "2 records will change", "the preview");
  await seen(answer, "1 is already right", "the one already right");
  assert.ok(await focused("#record-batch-preview"), `${name}: the focus is on the preview`);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  assert.deepEqual(publishers(db), ["Ed. Azul", "Ed. Azul", "Editora Azul"], `${name}: the preview writes nothing`);

  // Typing again takes the preview away.
  await page.locator("#batch-with").press("End");
  await page.keyboard.type("!");
  assert.equal(await answer.locator("button").count(), 0, `${name}: no preview of what is no longer typed`);
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Enter");
  await seen(answer, "2 records will change", "the preview again");

  // Someone changes one of the records: nothing is written, and the new count comes.
  db.exec("UPDATE instances SET row_version = row_version + 1 WHERE title = 'Mapa da serra'");
  await answer.getByRole("button", { name: "Change 2 records" }).click();
  await seen(answer, "Nothing was changed", "the record that moved");
  assert.deepEqual(publishers(db), ["Ed. Azul", "Ed. Azul", "Editora Azul"], `${name}: nothing was written`);

  // Confirmed, the page of the batch opens.
  await answer.getByRole("button", { name: "Change 2 records" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/registros\/lote\/\d+$/);
  await seen(page.locator("main"), "2 records changed", "the result");
  assert.deepEqual(publishers(db), ["Editora Azul", "Editora Azul", "Editora Azul"], `${name}: the two changed`);

  // A subject of the Works, in the rows the record form has for it.
  await page.goto(`${base}/equipe/acervo`);
  await page.locator("a.selection-record-batch").click();
  await page.selectOption("#batch-what", "work.subject");
  await page.getByRole("button", { name: "Continue" }).click();
  await page.waitForURL(/what=work\.subject/);
  await page.locator(".record-batch-values .row-add").first().click();
  await page.locator('.record-batch-values .form-row input[type="text"]').first().fill("Viagens");

  // Leaving with something typed asks first.
  let asked = 0;
  page.once("dialog", (dialog) => {
    asked += 1;
    void dialog.dismiss();
  });
  await page.locator("header a:visible").first().click({ noWaitAfter: true });
  for (let tries = 0; asked === 0 && tries < 50; tries += 1) await page.waitForTimeout(100);
  assert.equal(asked, 1, `${name}: leaving asks first`);
  await page.getByRole("button", { name: "See what changes" }).click();
  await seen(answer, "3 records will change", "the subject");
  await seen(answer, "Viagens", "what the subject becomes");

  // The change is kept as a template, by keyboard; a name in use offers to replace the other.
  const keep = answer.locator("details.record-template");
  await keep.locator("summary").focus();
  await page.keyboard.press("Enter");
  await keep.locator("#template-name").fill("Viagens");
  await page.keyboard.press("Enter");
  await seen(keep, "Template saved.", "the template");
  await keep.locator("#template-name").press("Enter");
  await seen(keep, "There is a template “Viagens” already.", "the name in use");
  assert.ok(await focused(".record-template-replace"), `${name}: the focus is on the button that replaces`);
  await page.keyboard.press("Enter");
  await seen(keep, "Template saved.", "the template replaced");
  await answer.getByRole("button", { name: "Change 3 records" }).click();
  await page.waitForURL(/\/registros\/lote\/\d+$/);
  await seen(page.locator("main"), "3 records changed", "the subject added");
  const subjects = db.prepare("SELECT count(*) AS total FROM work_subjects").get().total;
  assert.equal(subjects, 3, `${name}: each Work has the subject`);

  // The template does the same to records chosen anew: here, all are right already.
  await page.goto(`${base}/equipe/acervo`);
  await page.locator("a.selection-record-batch").click();
  await page.selectOption("#batch-template", { label: "Viagens" });
  await page.locator(".record-batch-template button").click();
  // The page comes back with the template in the form; the one before has the same button.
  await page.waitForURL(/[?&]modelo=\d+/);
  await page.getByRole("button", { name: "See what changes" }).focus();
  await page.keyboard.press("Enter");
  await seen(answer, "No record will change", "the template used");
  assert.equal(await answer.locator("details.record-template").count(), 0, `${name}: a template is not saved again`);

  // The first batch, the last of a list that begins with the newest, is undone by keyboard; a
  // record corrected by hand since stays, and is named.
  db.exec("UPDATE instances SET publisher = 'Outra', row_version = row_version + 1 WHERE title = 'Mapa da serra'");
  await page.getByRole("link", { name: "Changes in many records" }).click();
  await seen(page.locator("main"), "2 batches", "the list");
  await page.locator("tbody th a").last().focus();
  await page.keyboard.press("Enter");
  await page.getByRole("link", { name: "Undo this batch…" }).focus();
  await page.keyboard.press("Enter");
  await seen(page.locator("main"), "1 record goes back", "what undoing does");
  assert.ok(await focused("main form button"), `${name}: the focus is on the button`);
  await page.keyboard.press("Enter");
  await seen(page.locator("main"), "Undone by admin", "the batch undone");
  await seen(page.locator("main"), "Records that stayed as they were", "the one that stayed");
  assert.deepEqual(publishers(db), ["Ed. Azul", "Outra", "Editora Azul"], `${name}: only what the batch had written went back`);
  assert.deepEqual(errors, [], `${name}: no script error`);
  db.close();
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: a property changes in the records chosen, only as the preview said`);
  } finally {
    await browser.close();
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
