// SPDX-License-Identifier: GPL-3.0-or-later
// Undoing an import from its page (docs/specs/catalog/undoing-an-import.md, items 28 to 35;
// evolution roadmap item W3-06), all by keyboard: the list reached from the Import page, the
// import, what undoing would do with nothing written, and the record someone changed since,
// which stays with its reason while the others go to the bin.
//
// Usage: node past-imports.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node past-imports.mjs <elzevir binary> [browser ...]");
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

/** Three fictional books that came in one import. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-past-imports-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const record = (title, index) => marcRecord([["001", `e2epast${index}`], ["245", `10\x1fa${title}`]]);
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
  const main = page.locator("main");
  const says = (text, what) => main.getByText(text).first().waitFor({ timeout: 15000 }).catch(() => assert.fail(`${name}: ${what}: "${text}"`));
  const focused = (matches) => page.evaluate((selector) => document.activeElement?.matches(selector), matches);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const kept = () => db.prepare("SELECT title FROM instances ORDER BY id").all().map((row) => row.title);

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // Someone corrects one of the three after the import, as the catalog would write it.
  db.exec(`INSERT INTO audit_log (kind, command) VALUES ('catalog.update_instance', '{}');
           INSERT INTO audit_entities (audit_seq, entity_kind, entity_id)
             SELECT (SELECT max(seq) FROM audit_log), 3, id FROM instances WHERE title = 'Mapa da serra'`);

  await page.goto(`${base}/equipe/acervo/importar`);
  await page.getByRole("link", { name: "See the imports already made, or undo one" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/importacoes$/);
  await says("1 import", "the list");
  await says("File: records.mrc", "where it came from");
  assert.ok(await focused("tbody th a"), `${name}: the focus is on the newest import`);
  await page.keyboard.press("Enter");
  await page.waitForURL(/importacoes\/\d+$/);
  await says("3 records created", "what it did");
  assert.ok(await focused("h1"), `${name}: the focus is on the title`);
  await page.getByRole("link", { name: "Undo this import…" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/desfazer$/);
  await says("2 records go to the bin", "what undoing does");
  await says("Someone changed it after the import: 1", "why one stays");
  assert.deepEqual(kept(), titles, `${name}: nothing is written before the button`);
  assert.ok(await focused("main form button"), `${name}: the focus is on the button`);
  await page.keyboard.press("Enter");
  await page.waitForURL(/importacoes\/\d+$/);
  await says("Undone by admin", "the import undone");
  await says("Records that stayed", "the one that stayed");
  assert.deepEqual(kept(), ["Mapa da serra"], `${name}: only the one changed since stays`);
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
    console.log(`${name}: an import is undone from its page, but for the record changed since`);
  } finally {
    await browser.close();
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
