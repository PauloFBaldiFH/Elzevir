// SPDX-License-Identifier: GPL-3.0-or-later
// The live inventory at the shelf (docs/specs/catalog/inventory.md, section 6; evolution
// roadmap item W3-17): a shelf of 200 books read with the barcode reader alone, the network
// dropped in the middle and the page loaded again while readings wait, and two people on
// one range. A `keydown` that is not of a reading fails the run.
//
// Usage: node shelf-inventory.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node shelf-inventory.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-staff-password";
const SHELF = "/equipe/acervo/inventario/estante";
const BOOKS = 202;
// Two that are not on the shelf.
const GONE = [170, 171];
const LINE = ".shelf-lines .shelf-line";
const barcode = (n) => `B${String(n).padStart(4, "0")}`;

function marcRecord(n) {
  const fields = [["001", `shelf${n}\x1e`], ["245", `10\x1faSynthetic shelf book ${n}\x1e`]];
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

/** A library of two cataloguers whose shelf goes from `869.001` to `869.202`; the book 150
 * stands where the 50 does, and the book 160 was lost. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-shelf-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  for (const [login, ...rights] of [["ana", "--admin", "--cataloguing"], ["rui", "--cataloguing"]]) {
    execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", login, ...rights], { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } });
  }
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(Array.from({ length: BOOKS }, (_, at) => marcRecord(at + 1))));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT INTO branches (id, name) VALUES (1, 'Branch 1'); INSERT INTO circulation_policies (id, name) VALUES (1, 'Policy 1')");
  const add = db.prepare("INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id, call_number, lost) SELECT id, ?1, 1, 1, 1, ?2, ?3 FROM instances WHERE title = ?4");
  for (let n = 1; n <= BOOKS; n += 1) {
    add.run(barcode(n), `869.${String(n).padStart(3, "0")}`, n === 160 ? 1 : 0, `Synthetic shelf book ${n}`);
  }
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

async function until(page, found, what) {
  const deadline = Date.now() + 20000;
  for (;;) {
    if (await found().catch(() => false)) return;
    if (Date.now() > deadline) {
      const seen = await page.evaluate(() => [...document.querySelectorAll(".shelf-counts, .shelf-waiting, .shelf-line:first-child")].map((one) => one.textContent).join(" | ")).catch(() => "a page still loading");
      assert.fail(`timed out waiting for ${what}: ${seen}`);
    }
    await page.waitForTimeout(50);
  }
}

/** A signed-in person with a barcode reader and nothing else in the hands. */
async function person(browser, base, login) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1024, height: 768 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", login);
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  return {
    context,
    page,
    scan: async (code) => { await page.keyboard.type(code); await page.keyboard.press("Enter"); },
    line: (code) => page.locator(LINE, { hasText: code }),
    counts: (text) => until(page, async () => (await page.locator(".shelf-counts").textContent()) === text, text),
  };
}

/** Opens a session of the call numbers `869` and gives its address. */
async function opened(page, base) {
  await page.goto(`${base}${SHELF}`);
  await page.fill("[name=call_number_from]", "869");
  await page.locator(".shelf-sessions .inventory-form button[type=submit]").click();
  await page.waitForURL(/estante\/\d+$/);
  return page.url();
}

function readings(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db.prepare("SELECT session_id, barcode FROM inventory_readings ORDER BY session_id, number").all();
  const seen = db.prepare("SELECT count(*) AS n FROM items WHERE last_seen IS NOT NULL").get().n;
  db.close();
  return { rows, seen };
}

/** The shelf of 200 books, with the network down for a while. */
async function wholeShelf(name, browser, base, dir) {
  const { context, page, scan, line, counts } = await person(browser, base, "ana");
  const address = await opened(page, base);
  const order = Array.from({ length: BOOKS }, (_, at) => at + 1).filter((n) => n !== 150 && !GONE.includes(n));
  order.splice(50, 0, 150);
  const started = Date.now();
  for (const n of order.slice(0, 60)) await scan(barcode(n));
  await counts("Books read: 60 · Need attention: 1");
  // The line of the 51 names the 150, which is the one out of its place.
  const wrong = await line(barcode(51)).textContent();
  assert.ok(wrong.includes("It was read after 869.150 (Synthetic shelf book 150). It goes between 869.050 (Synthetic shelf book 50) and 869.052 (Synthetic shelf book 52)"), `${name}: ${wrong}`);

  // The network drops: reading goes on, and the page says that they wait.
  await context.setOffline(true);
  for (const n of order.slice(60, 120)) await scan(barcode(n));
  await until(page, async () => (await page.locator(".shelf-waiting").textContent()).startsWith("Readings waiting on this device: 60."), "the 60 that wait");
  assert.equal(await page.locator(".shelf-line-waiting").count(), 60, name);
  // Loaded again before the server is reached again: they are still there.
  await page.route("**/leitura", (route) => route.abort());
  await context.setOffline(false);
  await page.reload();
  assert.equal(await page.locator(".shelf-line-waiting").count(), 60, name);
  assert.equal(readings(dir).rows.length, 60, name);
  await page.unroute("**/leitura");
  await counts("Books read: 120 · Need attention: 1");
  await until(page, () => page.locator(".shelf-waiting").isHidden(), "nothing waiting");

  for (const n of order.slice(120)) await scan(barcode(n));
  await counts("Books read: 200 · Need attention: 2");
  const seconds = ((Date.now() - started) / 1000).toFixed(0);
  assert.ok((await line(barcode(160)).textContent()).includes("lost"), name);
  assert.ok(await page.evaluate(() => document.activeElement?.matches("#shelf-barcode") && document.activeElement.value === ""), `${name}: the field is ready`);
  const kept = readings(dir);
  assert.deepEqual(kept.rows.map((row) => row.barcode), order.map(barcode), `${name}: every reading once, in order`);
  assert.equal(kept.seen, 200, name);
  // With the shelf read, the person leaves with the list of what is missing.
  await page.locator(".shelf-links a").first().click();
  await page.waitForURL(/faltantes$/);
  await page.locator(".inventory-lines tbody tr").first().waitFor();
  const missing = await page.locator(".inventory-lines tbody tr td:first-child").allTextContents();
  assert.deepEqual(missing, GONE.map(barcode), name);
  const file = await context.request.get(`${page.url()}?formato=csv`);
  const rows = (await file.text()).trim().split("\r\n");
  assert.deepEqual(rows.map((row) => row.split(",")[0]), ["Barcode", ...GONE.map(barcode)], name);
  await page.goto(address);
  await page.locator(".shelf-links a").nth(1).click();
  await page.waitForURL(/atencao$/);
  await page.locator(".inventory-lines tbody tr").first().waitFor();
  assert.deepEqual(await page.locator(".inventory-lines tbody tr td:first-child").allTextContents(), [51, 160].map(barcode), name);
  await context.close();
  return { address, seconds };
}

/** Two people on one range: each from an end, meeting in the middle. */
async function twoPeople(name, browser, base) {
  const [ana, rui] = [await person(browser, base, "ana"), await person(browser, base, "rui")];
  const address = await opened(ana.page, base);
  await rui.page.goto(`${base}${SHELF}`);
  await rui.page.locator(".shelf-list a").first().click();
  await rui.page.waitForURL(address);
  await Promise.all([
    (async () => { for (const n of [1, 2, 3, 4]) await ana.scan(barcode(n)); })(),
    (async () => { for (const n of [101, 102, 103]) await rui.scan(barcode(n)); })(),
  ]);
  for (const one of [ana, rui]) await until(one.page, async () => (await one.page.locator(".shelf-line-waiting").count()) === 0, "every answer");
  await rui.scan(barcode(4));
  // The counts were these before this reading, so they do not say that it was answered.
  await until(rui.page, async () => (await rui.page.locator(".shelf-line-waiting").count()) === 0, "the answer to a book already read");
  await rui.counts("Books read: 7 · Need attention: 0");
  const again = await rui.line(barcode(4)).first().textContent();
  assert.ok(/Already read on .* by ana/.test(again), `${name}: ${again}`);

  // Ana ends the session while Rui still reads: the reading stays on Rui's device.
  await ana.page.locator(".shelf-end summary").click();
  await ana.page.locator(".shelf-end button").click();
  await until(ana.page, async () => (await ana.page.locator(".shelf-form").count()) === 0, "the session ended");
  await rui.scan(barcode(104));
  await until(rui.page, async () => (await rui.page.locator(".shelf-waiting").textContent()).includes("The session ended"), "the reason");
  await rui.page.reload();
  assert.equal(await rui.page.locator(".shelf-line-waiting").count(), 1, name);
  await ana.context.close();
  await rui.context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    const { seconds } = await wholeShelf(name, browser, base, dir);
    await twoPeople(name, browser, base);
    console.log(`${name}: 200 books read in ${seconds} s with the reader alone; 60 waited for the network and none was lost`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit").catch(() => {});
    rmSync(dir, { recursive: true, force: true });
  }
}
