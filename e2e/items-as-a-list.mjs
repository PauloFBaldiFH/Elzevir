// SPDX-License-Identifier: GPL-3.0-or-later
// The Items of a search as a list (docs/specs/catalog/items-as-a-list.md; evolution roadmap
// item W3-17): reached from the search of titles by keyboard, picked over two pages, sent to
// the item batches and to the labels, a whole search sent as a batch, and the file. Then the
// call numbers of a collection longer than one part (docs/specs/catalog/call-number.md,
// section 42): stopped, gone on with, read whole, and one result of it. At last the change of
// the numbers by a profile (section 45): reviewed, confirmed, undone, all by keyboard.
//
// Usage: node items-as-a-list.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node items-as-a-list.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-staff-password";
const LIST = "/equipe/acervo/exemplares";
const BOOKS = 60;
const barcode = (n) => `C${String(n).padStart(3, "0")}`;

function marcRecord(n) {
  const fields = [["001", `copy${n}\x1e`], ["245", `10\x1faSynthetic listed book ${n}\x1e`]];
  // The first book has what a call number needs.
  if (n === 1) fields.splice(1, 0, ["082", "04\x1fa340\x1f223\x1e"], ["100", "1 \x1faFictitious, Author\x1e"]);
  let directory = "";
  let body = "";
  for (const [tag, data] of fields) {
    directory += tag + String(Buffer.byteLength(data)).padStart(4, "0") + String(Buffer.byteLength(body)).padStart(5, "0");
    body += data;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  return Buffer.from(`${String(total).padStart(5, "0")}nam a22${String(base).padStart(5, "0")} a 4500${directory}${body}\x1d`);
}

/** Sixty books with one copy each; the copies 5, 6 and 7 are damaged. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-items-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "ana", "--admin", "--cataloguing"], { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } });
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(Array.from({ length: BOOKS }, (_, at) => marcRecord(at + 1))));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT INTO branches (id, name) VALUES (1, 'Branch 1'); INSERT INTO circulation_policies (id, name) VALUES (1, 'Policy 1')");
  const add = db.prepare("INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id, damaged, price_cents) SELECT id, ?1, 1, 1, 1, ?2, ?3 FROM instances WHERE title = ?4");
  for (let n = 1; n <= BOOKS; n += 1) add.run(barcode(n), n >= 5 && n <= 7 ? 1 : 0, n * 100, `Synthetic listed book ${n}`);
  db.close();
  // Built again when the server starts, so that it knows the copies' statuses.
  rmSync(join(dir, "index"), { recursive: true });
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

const count = (page) => page.locator(".items-found-count").textContent();
const box = (page, n) => page.getByLabel(`Pick ${barcode(n)}`, { exact: true });

/** The profile every Item takes: the class and the letters of the author. */
async function profile(page, base) {
  const to = `${base}/equipe/admin/catalogo/chamada`;
  await page.goto(`${base}/equipe/admin/catalogo`);
  await page.locator("#staff-bar").waitFor();
  await helped(page, page.locator("#table-preview > summary"), "To install a table");
  await helped(page, page.locator("#call-new > summary"), "how a call number is made");
  const csrf = await page.locator('input[name="csrf"]').first().getAttribute("value");
  const form = { csrf, row_version: "1", name: "Main", action: "create", scope: "*", scheme: "ddc", method: "letters", mark: "none", shelf: "library", edition: "never", copy: "never", layout: "{class};{notation}", separator: " " };
  const made = await page.request.post(to, { form, headers: { origin: base }, maxRedirects: 0 });
  assert.equal(made.status(), 303, await made.text());
}

/** 2,300 more copies of the first book, the last 200 without a call number. */
function grow(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2300)
    INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id, call_number)
    SELECT instances.id, 'D' || i, 1, 1, 1, CASE WHEN i <= 2100 THEN '869.3 A848d' END
    FROM n JOIN instances ON instances.title = 'Synthetic listed book 1' ORDER BY i`);
  db.close();
}

/** The help of the screen by keyboard: its procedure, and the focus back after it. */
async function helped(page, from, says) {
  await from.focus();
  await page.keyboard.press("Alt+i");
  await page.locator("#staff-help").getByText(says).waitFor();
  await page.keyboard.press("Escape");
  await page.locator("#staff-help").waitFor({ state: "hidden" });
  assert.ok(await from.evaluate((field) => field === document.activeElement), `${says}: the focus is back`);
}

/** The switch to the Items of one's own branch (docs/specs/catalog/listing.md, item 23b), by
 * keyboard, with a second branch only while it is looked at. */
async function checkOwnBranch(page, base, dir, name) {
  const change = (sql) => {
    const db = new DatabaseSync(join(dir, "elzevir.db"));
    db.exec(sql);
    db.close();
  };
  const own = page.locator("#own-items");
  const elsewhere = page.locator(".items-elsewhere:visible");
  await page.goto(`${base}/equipe/acervo?q=synthetic`);
  await page.locator("a.facet-items").waitFor();
  assert.equal(await own.count(), 0, `${name}: one branch has nothing to switch`);
  change(`INSERT INTO branches (id, name) VALUES (2, 'Branch 2');
    INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, 'E' || id, 2, 2, 1 FROM instances`);
  await page.reload();
  const titles = await page.locator("ol.families > li.family").count();
  assert.equal(await elsewhere.count(), 0, name);
  for (const [says, others] of [["Show only the items of my branch", titles], ["Show the items of every branch", 0]]) {
    assert.equal(await own.textContent(), says, name);
    await own.focus();
    await page.keyboard.press("Enter");
    await page.waitForFunction((before) => document.querySelector("#own-items")?.textContent !== before, says);
    assert.match(page.url(), /acervo\?q=synthetic#own-items$/, name);
    assert.equal(await page.locator("ol.families > li.family").count(), titles, `${name}: no title is left out`);
    assert.equal(await elsewhere.count(), others, name);
    // Tab goes on from the switch, not from the top of the page.
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Tab");
    assert.equal(await page.evaluate(() => document.activeElement?.id), "own-items", `${name}: the focus is at the switch`);
  }
  change("DELETE FROM items WHERE home_branch = 2; DELETE FROM branches WHERE id = 2");
}

async function checkCallNumbers(page, base, name) {
  const counted = (code) => page.locator(`[data-code="${code}"]`);
  const status = page.locator(".call-audit-status");
  const said = page.locator(".call-audit-said");
  const go = page.locator(".call-audit-go");
  const rows = page.locator(".call-audit-table tbody tr");
  await page.goto(`${base}${LIST}`);
  await page.locator(".items-found-whole a", { hasText: "Check call numbers" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/exemplares\/conferencia/);
  assert.equal(await status.textContent(), "Items read: 1,000. Still to read: 1,360.", name);

  // Stopped while a part is on its way, then gone on with: nothing is counted twice.
  let release;
  const held = new Promise((resolve) => { release = resolve; });
  await page.route(/apos=/, async (route) => { await held; await route.continue().catch(() => {}); }, { times: 1 });
  await go.focus();
  await page.keyboard.press("Enter");
  await go.filter({ hasText: "Stop" }).waitFor();
  await page.keyboard.press("Enter");
  await said.filter({ hasText: "Stopped." }).waitFor();
  release();
  assert.equal(await status.textContent(), "Items read: 1,000. Still to read: 1,360.", name);
  await page.keyboard.press("Enter");
  await said.filter({ hasText: "All the items were read." }).waitFor();
  assert.equal(await status.textContent(), "Items read: 2,360. Still to read: 0.", name);
  assert.equal(await counted("").locator("span").textContent(), "2,360", name);
  assert.equal(await counted("missing").locator("span").textContent(), "260", name);
  assert.equal(await rows.count(), 1000, name);
  assert.match(await page.locator(".call-audit-more").textContent(), /first 1,000 items/, name);
  assert.ok(await go.isHidden(), `${name}: nothing is left to read`);

  // One result of a collection read whole is read whole too, and its file has it all.
  await counted("missing").click();
  await page.waitForURL(/resultado=missing#tudo/);
  await said.filter({ hasText: "All the items were read." }).waitFor();
  assert.equal(await rows.count(), 260, name);
  const [download] = await Promise.all([page.waitForEvent("download"), page.locator("section a[download]").click()]);
  assert.equal(readFileSync(await download.path(), "utf8").trim().split("\r\n").length, 261, name);

  // The Items of the collection picked here open as a list, where their numbers are kept.
  await profile(page, base);
  await page.goto(`${base}/equipe/acervo/exemplares/conferencia`);
  const every = page.locator(".call-audit-page");
  await helped(page, every, "a different number may be right");
  await every.focus();
  await page.keyboard.press("Space");
  assert.ok(await rows.nth(999).locator("input").isChecked(), `${name}: every item shown is picked`);
  await rows.nth(3).locator("input").uncheck();
  assert.ok(await every.evaluate((box) => box.indeterminate), name);
  await page.getByRole("button", { name: "Open the picked items as a list" }).press("Enter");
  await page.waitForURL(/lote\/conferencia/);
  await page.locator(".call-audit-counts button", { hasText: "All items: 999" }).waitFor();
  await page.getByLabel("Pick D1", { exact: true }).focus();
  await page.keyboard.press("Space");
  await helped(page, page.getByRole("button", { name: "Keep these numbers" }), "a different number may be right");
  await page.getByRole("button", { name: "Keep these numbers" }).press("Enter");
  await page.getByRole("status").filter({ hasText: "Numbers kept from now on: 1." }).waitFor();
  assert.equal(await page.locator(".call-audit-kept").count(), 1, name);

  // The change of the numbers, by keyboard: the review, the batch and its undoing.
  const number = async (box) => (await page.getByLabel(box, { exact: true }).getAttribute("value")).split(" ").slice(1).join(" ");
  const old = await number("Pick D2");
  for (const item of ["Pick D1", "Pick D2"]) {
    await page.getByLabel(item, { exact: true }).focus();
    await page.keyboard.press("Space");
  }
  await page.getByRole("button", { name: "Use the numbers of the profile…" }).press("Enter");
  await page.waitForURL(/numeros\/revisao/);
  await page.getByRole("heading", { name: "1 item stays as it is" }).waitFor();
  await page.setViewportSize({ width: 390, height: 800 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name}: the review fits a phone`);
  await page.setViewportSize({ width: 1280, height: 800 });
  await helped(page, page.getByRole("button", { name: "Change 1 number" }), "review each change");
  await page.getByRole("button", { name: "Change 1 number" }).press("Enter");
  await page.waitForURL(/numeros\/\d+\?feito=1/);
  await page.getByRole("status").filter({ hasText: "Done." }).waitFor();
  assert.equal(await page.locator("tbody tr").count(), 1, name);

  // The label the batch left to replace: printed, told, and asked again by keyboard.
  const batch = page.url();
  await page.getByRole("link", { name: "1 label to replace" }).press("Enter");
  await page.waitForURL(/etiquetas\/trocar\?lote=/);
  const whole = page.getByLabel("Pick every item shown");
  await helped(page, whole, "still has the old label");
  await whole.focus();
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Print the labels…" }).press("Enter");
  await page.waitForURL(/etiquetas\/impressao\?de=trocar&item=\d+$/);
  await page.getByRole("link", { name: "Back to the labels to replace" }).press("Enter");
  await page.waitForURL(/etiquetas\/trocar$/);
  await page.getByRole("link", { name: "To replace: 1", exact: true }).waitFor();
  await page.setViewportSize({ width: 390, height: 800 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name}: the labels fit a phone`);
  await page.setViewportSize({ width: 1280, height: 800 });
  const told = async (button, said, shown) => {
    await whole.focus();
    await page.keyboard.press("Space");
    await page.getByRole("button", { name: button }).press("Enter");
    await page.getByRole("status").filter({ hasText: said }).waitFor();
    await page.getByRole("link", { name: shown, exact: true }).press("Enter");
    await page.locator('nav [aria-current="true"]', { hasText: shown }).waitFor();
  };
  await told("Leave for later", "1 label left for later.", "Left for later: 1");
  await told("The new label is on the book", "1 label replaced.", "Replaced: 1");
  await told("Put back among the ones to replace", "1 label is among the ones to replace.", "To replace: 1");
  await page.goto(batch);
  await page.locator("details summary", { hasText: "Undo this batch" }).press("Enter");
  await page.getByRole("button", { name: "Undo for 1 item" }).press("Enter");
  await page.waitForURL(/feito=2/);
  assert.match(await page.locator("tbody tr").first().textContent(), new RegExp(`${old}[^]*Got its old number back`), name);
  await page.getByRole("link", { name: "Changes to call numbers" }).press("Enter");
  await page.waitForURL(/numeros$/);
  assert.match(await page.locator("tbody tr").first().textContent(), /Undone; 1 of 1 items had changed/, name);

  await page.setViewportSize({ width: 390, height: 800 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name}: fits a phone`);
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    const context = await browser.newContext({ locale: "en-US", viewport: { width: 1280, height: 800 }, acceptDownloads: true });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(`${base}/equipe/login`);
    await page.fill("#login", "ana");
    await page.fill("#password", password);
    await page.click("form.login button[type=submit]");
    await page.waitForURL(`${base}/equipe`);

    await checkOwnBranch(page, base, dir, name);
    // From the search of titles, by keyboard.
    await page.goto(`${base}/equipe/acervo?q=synthetic`);
    await page.locator("a.facet-items").focus();
    await page.keyboard.press("Enter");
    await page.waitForURL(/exemplares\?q=synthetic/);
    assert.match(await page.locator(".items-found-status").textContent(), /60 items · page 1 of 2/, name);
    // The browser may give the autofocus a moment after the page has loaded.
    await page.waitForFunction(() => document.activeElement?.getAttribute("name") === "q", null, { timeout: 10_000 }).catch(() => {});
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("name")), "q", `${name}: the words have the focus`);
    const toBatch = page.locator('.items-found-actions button[type="submit"]').first();
    assert.ok(await toBatch.isDisabled(), `${name}: nothing is picked yet`);

    // Two on this page by keyboard, one on the next, and the order turned in between.
    await box(page, 5).focus();
    await page.keyboard.press("Space");
    await box(page, 9).check();
    assert.equal(await count(page), "2 picked", name);
    await page.locator('nav a[rel="next"]').click();
    await page.waitForURL(/pagina=2/);
    assert.equal(await count(page), "2 picked", name);
    await box(page, 55).check();
    await page.locator("th a", { hasText: "Price" }).click();
    await page.waitForURL(/ordem=price/);
    assert.equal(await count(page), "3 picked", name);
    assert.ok(await box(page, 5).isChecked(), `${name}: the pick is seen again in another order`);

    // The item batches read the three, and nothing has changed yet.
    await toBatch.click();
    await page.waitForURL(/exemplares\/lote\?/);
    const listed = (await page.locator('textarea[name="list"]').inputValue()).split("\n").sort();
    assert.deepEqual(listed, [5, 9, 55].map(barcode), name);
    await page.goBack();
    assert.equal(await count(page), "3 picked", `${name}: going back keeps what was picked`);
    await page.locator(".items-found-actions button", { hasText: "Print" }).click();
    await page.waitForURL(/etiquetas\/impressao\?/);
    assert.equal(new URL(page.url()).searchParams.getAll("item").length, 3, name);

    // Another search starts with nothing picked, and goes whole to a batch and to a file.
    await page.goto(`${base}${LIST}?f=item_status%3Adamaged`);
    assert.ok(await page.locator(".items-found-count").isHidden(), name);
    await page.locator(".items-found-page").check();
    assert.equal(await count(page), "3 picked", name);
    await page.locator(".items-found-clear").click();
    assert.equal(await page.locator('td input[name="item"]:checked').count(), 0, name);
    const [download] = await Promise.all([page.waitForEvent("download"), page.locator(".items-found-whole a[download]").click()]);
    const rows = readFileSync(await download.path(), "utf8").trim().split("\r\n");
    assert.equal(rows.length, 4, `${name}: ${rows.join(" / ")}`);
    assert.match(rows[1], /^C005,.*,Damaged,,5\.00,$/, name);
    await page.locator(".items-found-whole a").first().click();
    await page.waitForURL(/exemplares\/lote\?/);
    assert.equal(await page.locator('textarea[name="list"]').inputValue(), [5, 6, 7].map(barcode).join("\n"), name);
    grow(dir);
    await checkCallNumbers(page, base, name);
    assert.deepEqual(errors, [], name);
    console.log(`${name}: Items picked over two pages and two orders, and a whole search, reach the batches, the labels and the file; 2,360 call numbers checked in parts`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit").catch(() => {});
    rmSync(dir, { recursive: true, force: true });
  }
}
