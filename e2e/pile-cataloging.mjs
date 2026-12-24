// SPDX-License-Identifier: GPL-3.0-or-later
// Processing a pile of books (docs/specs/catalog/pile-cataloging.md; evolution roadmap
// item W3-10, S-BLK-07): ten books, five the catalog has and five it does not, with a
// barcode reader and the keyboard only. Three simulated sources answer the search: one
// with the book, one with another candidate, one that never answers. The keys pressed
// besides the readings are counted with the mode and without it, on the same books.
//
// Usage: node pile-cataloging.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node pile-cataloging.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

/** The `n`th invented ISBN-13, with its check digit. */
function isbn(n) {
  const digits = `97885${String(n).padStart(7, "0")}`;
  const sum = [...digits].reduce((total, digit, at) => total + Number(digit) * (at % 2 ? 3 : 1), 0);
  return digits + ((10 - (sum % 10)) % 10);
}

const title = (n) => `Synthetic pile book ${n}`;

function marcRecord(n) {
  const fields = [["001", `pile${n}\x1e`], ["020", `  \x1fa${isbn(n)}\x1e`], ["245", `10\x1fa${title(n)}\x1e`]];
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

/** A source that finds every ISBN asked for: `/good` with the book, `/other` with another
 * edition of it, and `/silent` never answers. */
async function sources() {
  const server = createServer((request, response) => {
    const url = new URL(request.url, "http://source");
    if (url.pathname === "/silent") return;
    const asked = /97885\d{8}/.exec(url.searchParams.get("query") ?? "")?.[0];
    const n = asked ? Number(asked.slice(5, 12)) : 0;
    const name = url.pathname === "/other" ? `Another edition of book ${n}` : title(n);
    const record = `<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader><controlfield tag="001">src${n}</controlfield><datafield tag="020" ind1=" " ind2=" "><subfield code="a">${asked}</subfield></datafield><datafield tag="245" ind1="1" ind2="0"><subfield code="a">${name}</subfield></datafield></record>`;
    response.setHeader("Content-Type", "text/xml");
    response.end(`<?xml version="1.0"?><searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/"><version>1.2</version><numberOfRecords>${asked ? 1 : 0}</numberOfRecords>${asked ? `<records><record><recordSchema>marcxml</recordSchema><recordPacking>xml</recordPacking><recordData>${record}</recordData></record></records>` : ""}</searchRetrieveResponse>`);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server;
}

/** A library with one branch and one policy, and the books of `known`, without Items. */
function library(known, port) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-pile-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } });
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(known.map(marcRecord)));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  if (port) {
    // The silent one has a host of its own: a search asks one server of each host at a time.
    const source = (name) => `[[draft_sources]]\nname = "Source ${name}"\nkind = "sru"\nurl = "http://${name === "silent" ? "localhost" : "127.0.0.1"}:${port}/${name}"\nown_network = true\ntimeout_seconds = 30\n[draft_sources.fields]\nisbn = "bath.isbn"\ntitle = "dc.title"\nauthor = "dc.creator"\nany = "cql.anywhere"\n`;
    writeFileSync(join(dir, "elzevir.toml"), ["silent", "good", "other"].map(source).join("\n"));
  }
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.prepare("INSERT INTO branches (id, name) VALUES (1, 'Branch 1')").run();
  db.prepare("INSERT INTO circulation_policies (id, name) VALUES (1, 'Policy 1')").run();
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
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    if (Date.now() > deadline) {
      const seen = await page.evaluate(() => `${document.activeElement?.outerHTML.slice(0, 200)} | ${document.querySelector(".pile-step")?.textContent}`).catch(() => "a page still loading");
      assert.fail(`timed out waiting for ${what} at ${page.url()}: ${seen}`);
    }
    await page.waitForTimeout(25);
  }
}

const focus = (page, selector, what) => until(page, () => page.evaluate((wanted) => Boolean(document.activeElement?.matches(wanted)), selector), what);
const BAR = "#bar-query";
const BARCODE = "elz-item-grid td.editing input";
const step = (page) => page.locator(".pile-step").textContent();

/** The barcodes of the record titled `name`, in the order they were saved. */
function barcodes(dir, name) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db.prepare("SELECT barcode FROM items JOIN instances ON instances.id = items.instance_id WHERE instances.title = ? ORDER BY items.id").all(name);
  db.close();
  return rows.map((row) => row.barcode);
}

/** A signed-in page that counts the keys a person presses; a reading is not one. */
async function desk(browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  await page.goto(`${base}/equipe/acervo`);
  let keys = 0;
  return {
    context,
    page,
    press: async (key) => { keys += 1; await page.keyboard.press(key); },
    scan: async (code) => { await page.keyboard.type(code, { delay: 2 }); await page.keyboard.press("Enter"); },
    keys: () => keys,
  };
}

/** The ten books with the mode on; `first` is the number of the first one. */
async function withTheMode(name, browser, base, dir) {
  const { context, page, press, scan, keys } = await desk(browser, base);
  await page.keyboard.press("p");
  await focus(page, BAR, `${name}: the field waits for the first book`);
  assert.equal(await step(page), "Scan the ISBN of the next book.", name);
  for (let n = 1; n <= 10; n += 1) {
    await scan(isbn(n));
    if (n > 5) {
      // The book is not here: two sources offer different candidates, one is silent.
      await until(page, async () => (await page.locator('[data-action="draft-approve"]').count()) === 2, `${name}: two drafts for book ${n}`);
      assert.ok(await page.evaluate(() => document.activeElement.matches('.draft-query input[name="isbn"]')), `${name}: an answer moves no focus`);
      await press("ArrowDown");
      await press("Enter");
      await until(page, async () => (await page.locator(".draft-note").count()) === 1, `${name}: the approved draft ${n}`);
      assert.match(await step(page), /^Fill in or check the record/, name);
      assert.equal(barcodes(dir, title(n)).length, 0, `${name}: approving stores nothing`);
      await press("Control+Enter");
    }
    await focus(page, BARCODE, `${name}: book ${n} waits for its barcode`);
    await scan(`P${n}A`);
    if (n === 3) await scan(`P${n}B`);
    await press("Control+Enter");
    await focus(page, BAR, `${name}: back to the field after book ${n}`);
    assert.equal(await page.inputValue(BAR), "", `${name}: and it is empty`);
    assert.equal(await step(page), `“${title(n)}”: new Items saved, ${n === 3 ? 2 : 1}. Scan the ISBN of the next book.`, name);
  }
  assert.equal(await page.locator(".pile-count").textContent(), "Books: 10 · Items: 11", name);
  for (let n = 1; n <= 10; n += 1) assert.deepEqual(barcodes(dir, title(n)), n === 3 ? ["P3A", "P3B"] : [`P${n}A`], `${name}: book ${n}`);
  // The labels of the whole pile, in the order the Items were saved.
  assert.equal(await page.locator(".pile-labels span").textContent(), "Labels of this pile: 11", name);
  const address = await page.locator(".pile-labels a").first().getAttribute("href");
  const labels = await context.newPage();
  await labels.goto(new URL(address, base).href);
  assert.match(await labels.locator(".label-print-summary").textContent(), /\b11\b/, `${name}: the print form takes the eleven Items`);
  await labels.close();
  assert.equal(barcodes(dir, "Another edition of book 6").length, 0, `${name}: the draft not chosen stored nothing`);
  const pressed = keys();
  await failures(name, page, press, scan, dir);
  await context.close();
  return pressed;
}

/** What goes wrong in a pile, after its ten books. */
async function failures(name, page, press, scan, dir) {
  // A barcode of an earlier book is refused in its cell, and the book is not counted.
  await scan(isbn(1));
  await focus(page, BARCODE, `${name}: the known book again`);
  await scan("P2A");
  await press("Control+Enter");
  await until(page, async () => (await page.locator(".grid-cell-reason").textContent()) !== "", `${name}: the repeated barcode refused`);
  assert.match(await page.locator(".pile-count").textContent(), /^Books: 10 · Items: 11$/, name);
  assert.deepEqual(barcodes(dir, title(1)), ["P1A"], name);
  await press("F2");
  await press("Control+a");
  await scan("P1B");
  await press("Control+Enter");
  await focus(page, BAR, `${name}: saved once it is right`);
  assert.deepEqual(barcodes(dir, title(1)), ["P1A", "P1B"], name);
  assert.equal(await page.locator(".pile-count").textContent(), "Books: 11 · Items: 12", name);

  // A code that is neither: said, and replaced by the next reading.
  await scan("NOT-A-CODE");
  await until(page, async () => (await step(page)).startsWith("“NOT-A-CODE” is neither an ISBN nor the barcode"), `${name}: the unknown code`);
  await scan("P4A");
  await focus(page, "elz-item-grid td[role=gridcell]", `${name}: an Item's barcode opens its book`);
  await press("Escape");
  await focus(page, BAR, `${name}: and leaving it goes on with the pile`);

  // By hand, from a station left with Esc; a book left without saving goes on too.
  await scan(isbn(20));
  await focus(page, '.draft-query input[name="isbn"]', `${name}: the station again`);
  await press("Escape");
  await page.locator('.new-record [data-part="work"] .form-field[data-change="Title"] input[type="text"]').first().fill("Cataloged by hand");
  await press("Control+Enter");
  await focus(page, BARCODE, `${name}: its grid`);
  await press("Control+Enter");
  await until(page, async () => (await page.evaluate((bar) => document.activeElement?.matches(bar), BAR)) || barcodes(dir, "Cataloged by hand").length, `${name}: the hand-made book goes on`);

  // Another screen and back: the pile is still on; "Finish" ends it.
  const home = new URL(page.url()).origin;
  await page.goto(`${home}/equipe`);
  await page.goto(`${home}/equipe/acervo`);
  await focus(page, BAR, `${name}: the pile goes on after another screen`);
  await page.locator('.pile-strip [data-action="pile"]').press("Enter");
  assert.ok(await page.locator(".pile-strip").isHidden(), `${name}: finished`);
}

/** The same ten books without the mode, by the shortest way the keyboard has. */
async function withoutTheMode(name, browser, base, dir) {
  const { context, page, press, scan, keys } = await desk(browser, base);
  const go = async (selector) => {
    // Tab until the wanted control has the focus: what a person without a mouse does.
    for (let n = 0; n < 60; n += 1) {
      if (await page.evaluate((wanted) => document.activeElement?.matches(wanted), selector)) return;
      await press("Tab");
    }
    assert.fail(`${name}: no way to ${selector} by Tab`);
  };
  for (let n = 1; n <= 10; n += 1) {
    await press("/");
    if (n > 1) await press("Control+a");
    await scan(isbn(n));
    if (n > 5) {
      await until(page, async () => (await page.locator('[data-action="draft-approve"]').count()) === 2, `${name}: two drafts for book ${n}`);
      await go('[data-action="draft-approve"]');
      await press("Enter");
      await until(page, async () => (await page.locator(".draft-note").count()) === 1, `${name}: the approved draft ${n}`);
      await press("Control+Enter");
      await until(page, () => page.evaluate(() => Boolean(document.querySelector(".family-focus[open]")) && !document.querySelector(".new-record-panel")), `${name}: book ${n} created`);
      // G, X and I choose the family's Instance; then its "Edit items".
      await page.evaluate(() => document.querySelector(".family-focus[open] .card-instance").focus());
      await go('.family-focus[open] button[data-action="edit-items"]');
      await press("Enter");
    }
    await focus(page, "elz-item-grid td[role=gridcell]", `${name}: the grid of book ${n}`);
    await scan(`P${n}A`);
    if (n === 3) await scan(`P${n}B`);
    await press("Control+Enter");
    await until(page, async () => barcodes(dir, title(n)).length === (n === 3 ? 2 : 1), `${name}: book ${n} saved`);
    // The page learns of the save after the database has it; `Esc` before that asks
    // whether to discard, and the grid stays open.
    await until(page, () => page.evaluate(() => !document.querySelector("elz-item-grid")?.dirty), `${name}: the grid of book ${n} saved`);
    // Out of the cell and of the grid, so that "/" reaches the header's field.
    const open = () => page.evaluate(() => Boolean(document.querySelector("elz-item-grid"))).catch(() => true);
    for (let tries = 0; tries < 3 && (await open()); tries += 1) {
      await press("Escape");
      await page.waitForTimeout(300);
    }
    await until(page, async () => !(await open()), `${name}: the grid of book ${n} closed`);
  }
  await context.close();
  return keys();
}

/** With no source and no AI provider the sequence goes on by hand (item 8). */
async function byHand(name, browser, base, dir) {
  const { context, page, press, scan } = await desk(browser, base);
  await page.keyboard.press("p");
  await focus(page, BAR, `${name}: the field waits`);
  await scan(isbn(30));
  await until(page, async () => (await page.locator("form.new-record").count()) === 1, `${name}: the form at once`);
  assert.match(await step(page), /^Fill in or check the record/, name);
  await page.locator('.new-record [data-part="work"] .form-field[data-change="Title"] input[type="text"]').first().fill("No source at all");
  await press("Control+Enter");
  await focus(page, BARCODE, `${name}: its grid`);
  await scan("H1");
  await press("Control+Enter");
  await focus(page, BAR, `${name}: the next book`);
  assert.deepEqual(barcodes(dir, "No source at all"), ["H1"], name);
  await context.close();
}

/** Runs `check` on a library of its own, and removes it after the server exits. */
async function on(known, port, check) {
  const dir = library(known, port);
  const { server, base } = await serve(dir);
  try {
    return await check(base, dir);
  } finally {
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}

const source = await sources();
const { port } = source.address();
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      const [after, before] = await Promise.all([
        on([1, 2, 3, 4, 5], port, (base, dir) => withTheMode(name, browser, base, dir)),
        on([1, 2, 3, 4, 5], port, (base, dir) => withoutTheMode(name, browser, base, dir)),
        on([1], null, (base, dir) => byHand(name, browser, base, dir)),
      ]);
      assert.equal(after, 25, `${name}: one key for a book the catalog has, four for one from a source`);
      assert.ok(after < before, `${name}: ${after} keys with the mode, ${before} without it`);
      console.log(`${name}: ten books, eleven Items: ${after} keys with the mode, ${before} without it`);
    } finally {
      await browser.close();
    }
  }
} finally {
  source.closeAllConnections();
  source.close();
}
