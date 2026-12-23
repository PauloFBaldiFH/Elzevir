// SPDX-License-Identifier: GPL-3.0-or-later
// Merging two Instances from the canvas (docs/specs/catalog/record-merge.md, section 8;
// evolution roadmap item W3-04): "Merge…" finds the other block by its barcode, shows the two
// side by side, and merges only after every choice is made; the focus starts on Cancel, so the
// `Enter` that opened the dialog never merges; swapping keeps the two and turns the direction;
// something changed since merges nothing and keeps the answers given.
//
// Usage: node catalog-merge.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node catalog-merge.mjs <elzevir binary> [browser ...]");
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

/** Two fictional records of one book, each with an Item and another publisher. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-merge-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const record = (id, title, publisher, note) =>
    marcRecord([
      ["001", id],
      ["100", "1 \x1faAndrade, Lucia Ferraz\x1feauthor"],
      ["245", `10\x1fa${title}`],
      ["260", `  \x1fb${publisher}`],
      ["500", `  \x1fa${note}`],
    ]);
  const records = [record("e2emerge1", "Caderno do rio", "Editora Azul", "Inclui mapa"), record("e2emerge2", "Caderno do rio (repetido)", "Azul", "Capa dura")];
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(records));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO staff_permissions (staff_id, permission) SELECT id, 'merge_records' FROM staff_accounts;
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances WHERE title = ?",
  );
  item.run("000401", "Caderno do rio");
  item.run("000402", "Caderno do rio (repetido)");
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

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const dialog = page.locator("dialog.move-dialog");
  const confirm = dialog.locator(".move-confirm");
  const seen = (text, what) => dialog.getByText(text).first().waitFor({ timeout: 15000 }).catch(() => assert.fail(`${name}: ${what}: "${text}"`));
  const focused = () => page.evaluate(() => document.activeElement?.value);
  const decided = (part) => dialog.locator(`[name="decide-${part}"]:checked`);

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // "Merge…" on the repeated Instance, by keyboard; the other is found by its barcode.
  await page.goto(`${base}/equipe/acervo`);
  const row = page.locator("li.family", { hasText: "Caderno do rio (repetido)" });
  if (!(await row.locator("details.family-focus").evaluate((details) => details.open))) {
    await row.locator("summary.family-row").focus();
    await page.keyboard.press("Enter");
  }
  await row.locator('.card-instance [data-action="merge-record"]').first().focus();
  await page.keyboard.press("Enter");
  await seen("None chosen yet", "nothing is chosen");
  assert.equal(await page.evaluate(() => document.activeElement?.id), "move-query", `${name}: the focus is on the search`);
  await page.keyboard.type("000401");
  await page.keyboard.press("Enter");
  await seen("Choose what stays", "the choices");
  assert.equal(await focused(), "cancel", `${name}: the focus is on Cancel`);
  assert.equal(await dialog.evaluate((element) => element.scrollTop), 0, `${name}: the choices are in view`);
  assert.ok(await confirm.isDisabled(), `${name}: nothing is chosen beforehand`);
  await seen("Capa dura", "what the one that stays gains");

  // Swapped, the other one goes; swapped again, the first direction is back.
  await dialog.locator(".merge-swap").click();
  await dialog.locator(".move-records dt + dd", { hasText: "(repetido)" }).nth(0).waitFor();
  await dialog.locator(".merge-gains", { hasText: "Inclui mapa" }).waitFor();
  await dialog.locator(".merge-swap").click();
  await dialog.locator(".merge-gains", { hasText: "Capa dura" }).waitFor();

  // Everything from the one that stays, but its publisher; the Work left empty is a question
  // of its own, and the merge waits for it.
  await dialog.locator(".merge-all-kept").click();
  assert.equal(await decided("title").inputValue(), "kept", `${name}: the title of the one that stays`);
  assert.ok(await confirm.isDisabled(), `${name}: the question about the Work is still open`);
  await dialog.locator('[name="decide-publisher"][value="absorbed"]').check();
  await dialog.locator('[name=emptied][value="Work"]').check();
  assert.ok(await confirm.isEnabled(), `${name}: every answer is given`);

  // Someone else changes one of the two meanwhile: nothing is merged, the answers stay.
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("PRAGMA busy_timeout = 5000; UPDATE instances SET row_version = row_version + 1 WHERE title = 'Caderno do rio'");
  await confirm.click();
  await seen("Someone changed one of the two", "the notice of the change");
  assert.equal(await decided("publisher").inputValue(), "absorbed", `${name}: the answer given is kept`);
  assert.equal(db.prepare("SELECT count(*) AS n FROM instances").get().n, 2, `${name}: nothing was merged`);

  await dialog.locator('[name=emptied][value="Work"]').check();
  await confirm.click();
  await dialog.getByRole("heading", { name: "Merged", exact: true }).waitFor({ timeout: 15000 });
  assert.equal(await focused(), "close", `${name}: the focus is on Close`);
  assert.equal(await dialog.getByRole("link", { name: "Open the block that stayed" }).count(), 1, `${name}: the link to it`);
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  const left = db.prepare("SELECT title, publisher, (SELECT count(*) FROM items WHERE instance_id = instances.id) AS items, (SELECT count(*) FROM works) AS works FROM instances").all();
  assert.deepEqual(left.map((found) => ({ ...found })), [{ title: "Caderno do rio", publisher: "Azul", items: 2, works: 1 }], `${name}: one record with the two Items`);
  await page.goto(`${base}/equipe/acervo?q=caderno`);
  assert.equal(await page.locator("li.family").count(), 1, `${name}: one family in the listing`);
  db.close();
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: two Instances are compared and merged, never by accident`);
  } finally {
    await browser.close();
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
