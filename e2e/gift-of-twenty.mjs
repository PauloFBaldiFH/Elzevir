// SPDX-License-Identifier: GPL-3.0-or-later
// A gift of 20 books, 15 accepted and 5 refused (docs/specs/acquisitions/gifts.md, items 17
// to 36; evolution roadmap item W3-23), from the box on the desk to the report, without the
// pointer: the donor, the gift, the 20 titles, eight of them by their ISBN alone, and one
// decision after another, each leading to the next title that waits. It ends with 15 Items
// whose source is a gift, one agreement, nothing among the purchases, the titles that stayed
// before the cataloger and one line in the report of entries. With scripts on and off.
//
// Usage: node gift-of-twenty.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node gift-of-twenty.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const GIFTS = "/equipe/aquisicao/doacoes";
const DONORS = "/equipe/aquisicao/doadores";
// The books the catalog has already, the ones that stay and the ones that came.
const [KNOWN, KEPT, CAME] = [8, 15, 20];

const title = (number) => `Fictional gift ${number}`;

/** The ISBN of book `number`, in 13 digits. */
function isbn(number) {
  const body = `9780000001${String(number).padStart(2, "0")}`;
  const sum = [...body].reduce((total, digit, at) => total + Number(digit) * (at % 2 ? 3 : 1), 0);
  return `${body}${(10 - (sum % 10)) % 10}`;
}

function marcRecord(number) {
  const fields = [
    ["001", `e2e-gift-${number}\x1e`],
    ["020", `  \x1fa${isbn(number)}\x1e`],
    ["245", `10\x1fa${title(number)}\x1e`],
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

/** A library whose catalog has the first books already. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-gift-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const records = Array.from({ length: KNOWN }, (_, at) => marcRecord(at + 1)).join("");
  writeFileSync(join(dir, "records.mrc"), records);
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT OR IGNORE INTO branches (id, name) VALUES (1, 'Central')");
  db.exec("INSERT OR IGNORE INTO circulation_policies (id, name) VALUES (1, 'Livro')");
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

/** What a barcode reader does: the code, then Enter, with no pause for the screen. */
async function scan(page, code) {
  await page.keyboard.type(code, { delay: 2 });
  await page.keyboard.press("Enter");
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

/** The name of the field, or the text of the link, that has the focus. */
const focus = (page) =>
  page.evaluate(() => document.activeElement?.name || document.activeElement?.textContent?.trim() || "");

async function focused(page, wanted, where) {
  await until(page, async () => (await focus(page)) === wanted, `the focus on "${wanted}" (${where})`);
}

/** Opens the link or button that `target` finds, with the keyboard. */
async function press(page, target) {
  await target.focus();
  await page.keyboard.press("Enter");
}

async function signIn(page, base) {
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe`);
}

/** Writes the 20 titles down, the ones of the catalog by their ISBN alone. */
async function writeDown(page) {
  for (let number = 1; number <= CAME; number++) {
    await focused(page, "isbn", `before title ${number}`);
    if (number <= KNOWN) {
      await scan(page, isbn(number));
    } else {
      await page.focus("[name=title]");
      await scan(page, title(number));
    }
    await page.waitForURL(`**incluido=*`);
    const line = page.locator(".gift-titles tbody tr", { has: page.getByText(title(number), { exact: true }) });
    await until(page, async () => (await line.count()) === 1, `title ${number} written down`);
    await page.evaluate(() => history.replaceState(null, "", location.pathname));
  }
}

/** Accepts the title of the page, whose Item has the barcode `code`. */
async function accept(page, number, code) {
  if (number > KNOWN) {
    await focused(page, "busca", `title ${number}, to find its record`);
    await press(page, page.locator('a[href*="novo=1"]').first());
    await page.waitForURL("**novo=1");
  }
  if (number === 1) await page.selectOption("[name=item_policy]", "1");
  else assert.equal(await page.inputValue("[name=item_policy]"), "1", "the place of the last Item");
  await page.focus("[name=item_barcode]");
  await scan(page, code);
}

async function refuse(page, destination) {
  await page.focus(`[name=destination][value=${destination}]`);
  await page.keyboard.press("Space");
  await page.keyboard.press("Enter");
}

/** Decides every title, each time on the one that has the focus. */
async function decide(page) {
  // After a decision the focus is on the next title; the first one is chosen.
  await page.locator(".gift-titles tbody a").first().focus();
  for (let number = 1; number <= CAME; number++) {
    await focused(page, title(number), "the next title that waits");
    await page.keyboard.press("Enter");
    await page.waitForURL("**/titulos/*");
    if (number <= KEPT) await accept(page, number, `FIC${String(number).padStart(4, "0")}`);
    else await refuse(page, number === CAME ? "discarded" : "passed_on");
    await page.waitForURL("**decidido=*");
  }
  await focused(page, "isbn", "nothing waits any more");
}

/** What the store has at the end. */
function stored(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const count = (sql) => Number(db.prepare(`SELECT count(*) AS n FROM ${sql}`).get().n);
  const found = {
    entries: count("gift_entries"),
    given: count("items i JOIN item_sources s ON s.item_id = i.id WHERE s.source = 'gift'"),
    items: count("items"),
    records: count("instances"),
    purchases: count("order_lines") + count("baskets") + count("invoices"),
  };
  db.close();
  return found;
}

async function check(name, browser, base, dir, javaScriptEnabled) {
  const context = await browser.newContext({ javaScriptEnabled });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await signIn(page, base);

  await page.goto(`${base}${DONORS}/novo`);
  await page.focus("[name=name]");
  await scan(page, "Ana Example");
  await page.waitForURL(/doadores\/1/);
  await page.goto(`${base}${GIFTS}/nova`);
  await focused(page, "donor", "a new gift");
  await scan(page, "ana");
  await page.waitForURL("**/doacoes/1");

  await writeDown(page);
  await decide(page);
  assert.deepEqual(
    stored(dir),
    { entries: 1, given: KEPT, items: KEPT, records: KEPT, purchases: 0 },
    `${name}: what the store has`,
  );

  // Every title that stayed waits for the cataloger, and none of the refused ones.
  await page.goto(`${base}/equipe/acervo/a-catalogar`);
  const waiting = await page.locator(".bin-table tbody tr td:first-child").allTextContents();
  const stayed = Array.from({ length: KEPT }, (_, at) => title(at + 1));
  assert.deepEqual(waiting.map((text) => text.trim()).sort(), stayed.sort(), `${name}: the titles to catalog`);
  await page.goto(`${base}${GIFTS}/1`);

  for (const paper of ["termo", "agradecimento"]) {
    assert.equal(await page.locator(`a[href="${GIFTS}/1/${paper}"]`).count(), 1, `${name}: the link to ${paper}`);
    const answer = await context.request.get(`${base}${GIFTS}/1/${paper}`);
    assert.equal(answer.headers()["content-type"], "application/pdf", `${name}: ${paper}`);
    assert.equal((await answer.body()).subarray(0, 5).toString(), "%PDF-", `${name}: ${paper}`);
  }

  await page.goto(`${base}/equipe/relatorios`);
  await page.focus("#report-gifts-to");
  await press(page, page.locator("form", { has: page.locator("#report-gifts-to") }).locator("button"));
  await page.waitForURL("**relatorio=entradas**");
  const rows = await page
    .locator(".report-result table")
    .last()
    .locator("tbody tr")
    .evaluateAll((lines) => lines.map((line) => [...line.cells].slice(-4).map((cell) => cell.textContent.trim())));
  const counts = [CAME, KEPT, CAME - KEPT, 0].map(String);
  assert.deepEqual(rows, [counts, counts], `${name}: one line in the report, and the total`);
  assert.deepEqual(errors, [], `${name}: errors in the page`);
  await context.close();
}

for (const name of browsers) {
  const browser = await playwright[name].launch();
  try {
    for (const scripts of [true, false]) {
      const dir = library();
      const { server, base } = await serve(dir);
      const how = `${name}, scripts ${scripts ? "on" : "off"}`;
      try {
        await check(how, browser, base, dir, scripts);
        console.log(`${how}: 20 books given, 15 Items, 5 refused, the papers and one line in the report`);
      } finally {
        server.kill("SIGKILL");
        await once(server, "exit").catch(() => {});
        rmSync(dir, { recursive: true, force: true });
      }
    }
  } finally {
    await browser.close();
  }
}
