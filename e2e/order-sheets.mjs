// SPDX-License-Identifier: GPL-3.0-or-later
// The spreadsheet of a basket, there and back (docs/specs/acquisitions/order-sheets.md;
// evolution roadmap item W4-14): the lines are downloaded, changed in another program, and
// brought back after a preview that writes nothing. By keyboard, and without scripts on a
// phone.
//
// Usage: node order-sheets.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node order-sheets.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const BASKET = "/equipe/aquisicao/cestas/1";

function marcRecord(number) {
  const fields = [
    ["001", `e2e-sheet-${number}\x1e`],
    ["245", `10\x1faFictional novel ${number}\x1e`],
  ];
  let directory = "";
  let body = "";
  for (const [tag, data] of fields) {
    directory += tag + String(Buffer.byteLength(data)).padStart(4, "0") + String(Buffer.byteLength(body)).padStart(5, "0");
    body += data;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  return `${String(total).padStart(5, "0")}nam a22${String(base).padStart(5, "0")} a 4500${directory}${body}\x1d`;
}

/** Two records, a currency, a fund, a vendor and an open basket without lines. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-order-sheets-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  writeFileSync(join(dir, "records.mrc"), marcRecord(1) + marcRecord(2));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
    INSERT INTO budgets (id, description, first_day, last_day, active, locked)
      VALUES (1, 'Books', '2020-01-01', '2099-12-31', 1, 0);
    INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
      VALUES (1, 1, 'BOOKS', 'books', 'Books', 1000000000, 'anyone');
    INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Fictional Books', 1, '');
    INSERT INTO baskets (id, vendor_id, name, created_on, items_made)
      VALUES (1, 1, 'Autumn', '2027-03-10', 'receiving');`);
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

async function signIn(page, base) {
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
}

/** Each line's title, copies and list price in millionths. */
function lines(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db
    .prepare(`SELECT i.title, l.quantity, l.list_price FROM order_lines l
              JOIN instances i ON i.id = l.instance_id ORDER BY l.id`)
    .all();
  db.close();
  return rows.map((row) => [row.title, row.quantity, row.list_price]);
}

const focused = (page) => page.evaluate(() => document.activeElement.textContent.replace(/\s+/g, " ").trim());
/** Waits for the focus to come to what holds `text`: `autofocus` gives it as the page is drawn. */
const comes = (page, text) => page.waitForFunction(
  (wanted) => document.activeElement !== document.body && document.activeElement.textContent.includes(wanted),
  text,
);

async function fits(page, name, what) {
  const width = page.viewportSize().width;
  const wide = await page.evaluate(() => document.documentElement.scrollWidth);
  assert.ok(wide <= width, `${name}: ${what} is ${wide} px wide in a window of ${width}`);
}

/** Tabs until the focused element reads `label`, then presses Enter. */
async function pressAt(page, name, label, most = 60) {
  for (let at = 0; at < most; at += 1) {
    await page.keyboard.press("Tab");
    if ((await focused(page)) === label) {
      await page.keyboard.press("Enter");
      return;
    }
  }
  assert.fail(`${name}: "${label}" was not reached in ${most} tabs`);
}

/** Fills a new line; with scripts, the fund's money follows the form before it is saved. */
async function addLine(page, base, record, price, left) {
  await page.goto(`${base}${BASKET}/linhas/nova?registro=${record}`);
  await page.fill('input[name="quantity"]', "2");
  await page.fill('input[name="list_price"]', price);
  await page.locator('select[name="fund"]').focus();
  await page.selectOption('select[name="fund"]', "1");
  if (left) {
    const figures = page.locator("#order-line-fund-figures");
    await figures.getByText(`Left after this line: ${left}`).waitFor();
    assert.equal(await page.evaluate(() => document.activeElement.name), "fund", "the focus stays on the form");
  }
  await page.locator('input[name="list_price"]').press("Enter");
  await page.waitForURL(/linhas\/\d+\?salvo=1/);
}

async function check(name, browser, javaScriptEnabled, viewport) {
  const dir = library();
  const { server, base } = await serve(dir);
  const context = await browser.newContext({ locale: "en-US", viewport, javaScriptEnabled, acceptDownloads: true });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  try {
    await signIn(page, base);
    await addLine(page, base, 1, "20", javaScriptEnabled && "960.00");
    await addLine(page, base, 2, "30", javaScriptEnabled && "900.00");
    const [first, second] = lines(dir).map(([title]) => title);

    await page.goto(`${base}${BASKET}`);
    await page.selectOption('select[name="formato"]', "semicolon");
    const [download] = await Promise.all([
      page.waitForEvent("download"),
      page.getByRole("button", { name: "Download the spreadsheet" }).click(),
    ]);
    const file = join(dir, "sheet.csv");
    await download.saveAs(file);

    // Another program: three copies of the first, the second gone, and a new title.
    const [headings, one] = readFileSync(file, "utf8").replace("\ufeff", "").trim().split(/\r?\n/);
    const place = (heading) => headings.split(";").indexOf(heading);
    const changed = one.split(";");
    changed[place("Copies")] = "3";
    const added = headings.split(";").map(() => "");
    added[place("Title")] = "Fictional tales";
    added[place("List price")] = "10,50";
    added[place("Fund code")] = "BOOKS";
    const returned = join(dir, "returned.csv");
    writeFileSync(returned, [headings, changed.join(";"), added.join(";")].join("\r\n"));

    await page.goto(`${base}${BASKET}`);
    await page.getByRole("link", { name: "Bring the spreadsheet back" }).focus();
    await page.keyboard.press("Enter");
    await page.waitForURL(/planilha\/trazer$/);
    await page.waitForFunction(() => document.activeElement.name === "file");
    await fits(page, name, "the page of the file");
    await page.setInputFiles('input[name="file"]', returned);
    await pressAt(page, name, "See what would change");
    await page.getByRole("heading", { name: "What the file changes" }).waitFor();
    await comes(page, "What the file changes");
    const preview = await page.locator("main").textContent();
    for (const said of ["Copies: 2 → 3", "Fictional tales", "Lines the file no longer has", second]) {
      assert.ok(preview.includes(said), `${name}: the preview says ${said}`);
    }
    await fits(page, name, "the preview");
    assert.deepEqual(lines(dir), [[first, 2, 20_000_000], [second, 2, 30_000_000]], `${name}: nothing written yet`);

    await page.locator('input[name="remove"]').focus();
    await page.keyboard.press("Space");
    await pressAt(page, name, "Write what is ticked");
    await comes(page, "Lines changed: 1. Lines added: 1. Lines taken out: 1.");
    assert.deepEqual(lines(dir), [[first, 3, 20_000_000], ["Fictional tales", 1, 10_500_000]], `${name}: as the file says`);
    await fits(page, name, "the result");
    assert.deepEqual(errors, [], `${name}: no script error`);
  } finally {
    await context.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}

for (const name of browsers) {
  const browser = await playwright[name].launch();
  try {
    await check(`${name}, scripts on`, browser, true, { width: 1360, height: 900 });
    await check(`${name}, scripts off, phone`, browser, false, { width: 390, height: 844 });
    console.log(`${name}: a basket's spreadsheet goes out and comes back, by keyboard`);
  } finally {
    await browser.close();
  }
}
