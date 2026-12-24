// SPDX-License-Identifier: GPL-3.0-or-later
// A book ordered and received by its code (docs/specs/acquisitions/orders.md, item 12a,
// and receiving.md, items 24 to 27; evolution roadmap item W3-22). A simulated barcode
// reader, which types a code and presses Enter, reads the ISBN of a title the catalog does
// not have: a local stand-in source describes it, the line is ordered and the basket
// closed. On the vendor's invoice the same reading opens the line with its copies filled
// in, Enter receives them and the focus is back in the empty field; read once more,
// nothing waits and nothing is received twice. The title received waits for the cataloger
// (docs/specs/catalog/quality-rules.md, item 25). Then the same receipt with scripts off.
//
// Usage: node receive-by-book.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node receive-by-book.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
/** The recorded answer of a source: its first record has this ISBN. */
const answer = readFileSync(
  new URL("../crates/elzevir-sources/tests/data/sru-1.2-two-records.xml", import.meta.url),
);
const ISBN = "9780000000002";
const RECEIVING = "/equipe/aquisicao/notas-fiscais/1/receber";

async function source() {
  const server = createServer((_, response) => {
    response.setHeader("content-type", "text/xml");
    response.end(answer);
  }).listen(0, "127.0.0.1");
  await once(server, "listening");
  return server;
}

/** A library with a vendor, two open baskets, a fund and an open invoice. */
function library(port) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-by-book-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  writeFileSync(
    join(dir, "elzevir.toml"),
    `[[draft_sources]]\nname = "Local"\nkind = "sru"\nurl = "http://127.0.0.1:${port}/sru"\nown_network = true\n[draft_sources.fields]\nisbn = "bath.isbn"\n`,
  );
  const year = new Date().getFullYear();
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Fictícia', 1, '');
    INSERT INTO budgets (id, description, first_day, last_day, active, locked)
      VALUES (1, 'Livros', '${year}-01-01', '${year}-12-31', 1, 0);
    INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
      VALUES (1, 1, 'LIV', 'liv', 'Livros', 1000000000, 'anyone');
    INSERT INTO baskets (id, vendor_id, name, creator_id, created_on, items_made)
      VALUES (1, 1, 'Cesta de março', 1, '${year}-01-02', 'cataloguing'),
             (2, 1, 'Cesta de abril', 1, '${year}-01-02', 'cataloguing');
    INSERT INTO invoices (id, vendor_id, number, number_key) VALUES (1, 1, 'NF 9', 'nf 9');
  `);
  db.close();
  return dir;
}

async function serve(dir) {
  // The stand-in is local: no proxy between the two.
  const env = { ...process.env, NO_PROXY: "127.0.0.1", no_proxy: "127.0.0.1" };
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies"], { env });
  const base = await new Promise((resolve, reject) => {
    let output = "";
    const read = (chunk) => {
      output += chunk;
      const found = output.match(/listening on (http:\/\/\S+)/);
      if (found) resolve(found[1]);
    };
    server.stdout.on("data", read);
    server.stderr.on("data", read);
    server.once("exit", (code) => reject(new Error(`the server ended with ${code}: ${output}`)));
  });
  return { server, base };
}

/** Types `code` where the focus is and presses Enter, as a barcode reader does. */
async function read(page, code) {
  await page.keyboard.type(code);
  await page.keyboard.press("Enter");
}

async function signIn(context, base) {
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  return page;
}

/** Orders the book of `ISBN` in basket `basket` from what the source says of it. */
async function order(page, base, basket, copies) {
  await page.goto(`${base}/equipe/aquisicao/cestas/${basket}/linhas/nova`);
  await page.focus('main input[name="busca"]');
  await read(page, "978-0-00-000000-2");
  // The page asks the source by itself, and the draft appears where its link was.
  await page.click('main a[href*="rascunho="]');
  await page.waitForSelector("text=Record described by Local");
  await page.selectOption('select[name="fund"]', "1");
  await page.fill('input[name="quantity"]', String(copies));
  await page.fill('input[name="list_price"]', "40");
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/equipe\/aquisicao\/linhas\/\d+\?/);
}

async function receiveByBook(page, base, expected) {
  await page.goto(`${base}${RECEIVING}`);
  const field = page.locator("#receiving-code:focus");
  await field.waitFor();
  await read(page, ISBN);
  const copies = page.locator('input[name="exemplares"]:focus');
  await copies.waitFor();
  assert.equal(await copies.inputValue(), String(expected), "the copies that wait are filled in");
  await page.keyboard.press("Enter");
  await page.waitForSelector(`text=${expected} copies received.`);
  await field.waitFor();
  assert.equal(await field.inputValue(), "", "the field is empty for the next book");
}

const receipts = (dir) => {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db.prepare("SELECT l.received FROM order_line_receipts r JOIN order_lines l ON l.id = r.line_id").all();
  db.close();
  return rows.map((row) => Number(row.received));
};

const change = (dir, sql) => {
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(sql);
  db.close();
};

for (const name of browsers) {
  const stand = await source();
  const dir = library(stand.address().port);
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    const context = await browser.newContext({ locale: "en-US" });
    const page = await signIn(context, base);
    const errors = [];
    page.on("pageerror", (error) => errors.push(String(error)));

    await order(page, base, 1, 3);
    // Until its basket is closed the line does not wait, and the answer says so.
    await page.goto(`${base}${RECEIVING}`);
    await page.locator("#receiving-code:focus").waitFor();
    await read(page, ISBN);
    await page.click("text=Close the basket Cesta de março");
    await page.waitForURL(/\/cestas\/1$/);
    await page.click(".basket-closing button[type=submit]");
    await page.waitForSelector("text=Reopen the basket");
    await receiveByBook(page, base, 3);
    assert.deepEqual(receipts(dir), [3], "received once");

    // Read again: nothing waits, and the way to order it leads to its record's line.
    await read(page, ISBN);
    await page.waitForSelector("text=No line of this vendor waits for “O rio das águas claras");
    await page.locator("#receiving-code:focus").waitFor();
    assert.deepEqual(receipts(dir), [3], "nothing was received twice");
    await page.click("text=Order it in the basket Cesta de abril");
    await page.waitForURL(/\/cestas\/2\/linhas\/nova\?registro=\d+$/);

    // The cataloger finds it among the titles received, and opens its record from there.
    await page.goto(`${base}/equipe/acervo/a-catalogar`);
    await page.click('main a:has-text("O rio das águas claras")');
    await page.waitForSelector('main :text("O rio das águas claras")');
    assert.ok(!page.url().includes("a-catalogar"), "the title leads to its record");
    assert.deepEqual(errors, [], "no script failed");
    console.log(`ok ${name}: ordered from the source, received by the book, waiting for the cataloger`);

    // The same receipt with scripts off.
    change(
      dir,
      `UPDATE order_lines SET received = 0, status = 'ordered', row_version = row_version + 1;
       DELETE FROM order_line_receipts;`,
    );
    const plain = await browser.newContext({ locale: "en-US", javaScriptEnabled: false });
    await receiveByBook(await signIn(plain, base), base, 3);
    assert.deepEqual(receipts(dir), [3], "received once without scripts");
    console.log(`ok ${name}: received by the book without scripts`);
  } finally {
    await browser.close();
    const ended = once(server, "exit");
    server.removeAllListeners("exit");
    server.kill("SIGKILL");
    await Promise.race([ended, new Promise((done) => setTimeout(done, 2000))]);
    stand.close();
    rmSync(dir, { recursive: true, force: true });
  }
}
