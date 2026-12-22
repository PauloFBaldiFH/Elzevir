// SPDX-License-Identifier: GPL-3.0-or-later
// Deleting a block from the canvas (docs/specs/catalog/record-bin.md, items 23 to 30;
// evolution roadmap item W3-02): "Delete…" on a block shows what goes and what stands in the
// way; the focus starts on Cancel, so the `Enter` that opened the dialog never deletes; the
// question about the blocks left empty above has no answer chosen; something changed since the
// preview deletes nothing and is read again; and the listing is read again once it is done.
// "Delete…" in the selection bar does the same for the selected families: the ones that go
// leave the selection, and the ones that stay remain in it (items 32 to 34). The Bin finds what
// went by its barcode and brings it back, all by keyboard (section 6), and deletes another for
// good only when it is confirmed: the focus starts on Cancel there too (section 7).
//
// Usage: node catalog-delete-block.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node catalog-delete-block.mjs <elzevir binary> [browser ...]");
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

/** Fictional records: one with an Item, one with an Item in transit, and one without. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-delete-block-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const record = (id, title) =>
    marcRecord([
      ["001", id],
      ["100", "1 \x1faAndrade, Lucia Ferraz\x1feauthor"],
      ["245", `10\x1fa${title}`],
    ]);
  writeFileSync(join(dir, "records.mrc"), Buffer.concat([record("e2edelete1", "Caderno repetido"), record("e2edelete2", "Caderno em viagem"), record("e2edelete3", "Caderno avulso")]));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Bairro');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO staff_permissions (staff_id, permission) SELECT id, 'purge_bin' FROM staff_accounts;
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances WHERE title = ?",
  );
  item.run("000301", "Caderno repetido");
  item.run("000302", "Caderno em viagem");
  db.exec(`
    INSERT INTO transfers (item_id, from_branch, to_branch, sent_at, reason)
    SELECT id, 1, 2, '2026-12-01T10:00:00Z', 'manual' FROM items WHERE barcode = '000302';
  `);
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
  /** Opens the family of `title` and the dialog of its `card` by keyboard. */
  const open = async (title, card) => {
    await page.goto(`${base}/equipe/acervo?q=${encodeURIComponent(title)}`);
    const row = page.locator("li.family", { hasText: title });
    if (!(await row.locator("details.family-focus").evaluate((details) => details.open))) {
      await row.locator("summary.family-row").focus();
      await page.keyboard.press("Enter");
    }
    const button = row.locator(`${card} [data-action="delete-block"]`).first();
    await button.focus();
    await page.keyboard.press("Enter");
    await dialog.locator("h2").waitFor();
  };

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // An Item in transit keeps its record: the reason and its link, and nothing to confirm.
  await open("Caderno em viagem", ".card-instance");
  await seen("It cannot be deleted yet: 1 thing stands in the way", "the obstacle");
  await seen("In transit between branches", "its reason");
  assert.equal(await dialog.locator('a[href="/equipe/circulacao/transferencias"]').count(), 1, `${name}: the link to the transfers`);
  assert.equal(await confirm.count(), 0, `${name}: nothing to confirm`);
  assert.equal(await focused(), "cancel", `${name}: the focus is on Cancel`);

  // The question about the Work holds "Delete" back, and Enter cancels.
  await open("Caderno repetido", ".card-instance");
  await seen("What happens to the Work?", "the question about the Work");
  assert.equal(await focused(), "cancel", `${name}: the focus is on Cancel`);
  assert.ok(await confirm.isDisabled(), `${name}: no answer, no deletion`);
  assert.equal(await dialog.locator("[name=emptied]:checked").count(), 0, `${name}: no answer is chosen beforehand`);
  await page.keyboard.press("Enter");
  assert.equal(await dialog.evaluate((element) => element.open), false, `${name}: Enter cancels`);
  assert.equal(await page.locator("li.family", { hasText: "Caderno repetido" }).count(), 1, `${name}: still there`);

  // Someone else changes the Instance while the dialog is open: nothing is deleted.
  await open("Caderno repetido", ".card-instance");
  await dialog.locator('[name=emptied][value="Work"]').check();
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("PRAGMA busy_timeout = 5000; UPDATE instances SET row_version = row_version + 1 WHERE title = 'Caderno repetido'");
  await confirm.click();
  await seen("Something here changed since you opened this window", "the notice of the change");
  assert.ok(await confirm.isDisabled(), `${name}: the question is asked again`);

  // Read again, it goes: the Instance, its Item and its Work; closing reads the listing again.
  await dialog.locator('[name=emptied][value="Work"]').check();
  await confirm.click();
  await seen("Sent to the bin", "the deletion");
  assert.deepEqual(await dialog.locator("[role=status] p").allTextContents(), ["1 Work", "1 Instance", "1 Item"], `${name}: what went`);
  assert.equal(await focused(), "close", `${name}: the focus is on Close`);
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  await page.goto(`${base}/equipe/acervo`);
  assert.equal(await page.locator("li.family", { hasText: "Caderno repetido" }).count(), 0, `${name}: out of the listing`);
  const kept = db.prepare("SELECT (SELECT count(*) FROM deleted_works) AS works, (SELECT count(*) FROM deleted_instances) AS instances, (SELECT count(*) FROM deleted_items) AS items").get();
  assert.deepEqual({ ...kept }, { works: 1, instances: 1, items: 1 }, `${name}: in the bin`);

  // The selection: one family goes, and the one in transit stays, still selected.
  for (const title of ["Caderno avulso", "Caderno em viagem"]) {
    await page.locator("li.family", { hasText: title }).locator("input.family-select").check();
  }
  await page.locator(".selection-delete").focus();
  await page.keyboard.press("Enter");
  await seen("1 family stays", "what stays");
  await seen("In transit between branches", "why it stays");
  assert.equal(await focused(), "cancel", `${name}: the focus is on Cancel`);
  assert.equal(await confirm.textContent(), "Delete 1 family", `${name}: the button names the count`);
  await confirm.click();
  await seen("1 family sent to the bin", "the deletion of the selection");
  assert.equal(await page.locator(".selection-count").textContent(), "1", `${name}: one is still selected`);
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  assert.equal(await page.locator("li.family", { hasText: "Caderno avulso" }).count(), 0, `${name}: out of the listing`);
  assert.ok(await page.locator("li.family", { hasText: "Caderno em viagem" }).locator("input.family-select").isChecked(), `${name}: still selected`);
  assert.equal(db.prepare("SELECT count(*) AS n FROM deleted_works").get().n, 2, `${name}: both in the bin`);

  // The Bin, from its hub, by keyboard: found by the barcode, opened and restored whole.
  await page.goto(`${base}/equipe/modulo/catalogo`);
  await page.locator('main a[href="/equipe/acervo/lixeira"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/acervo/lixeira`);
  assert.equal(await page.evaluate(() => document.activeElement?.name), "q", `${name}: the focus is on the search`);
  assert.equal(await page.locator(".bin-table tbody tr").count(), 2, `${name}: two deletions`);
  await page.keyboard.type("000301");
  await page.keyboard.press("Enter");
  await page.waitForURL(/lixeira\?q=000301/);
  assert.equal(await page.locator(".bin-table tbody tr").count(), 1, `${name}: found by its barcode`);
  await page.locator(".bin-table a").focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/lixeira\/\d+$/);
  await page.getByRole("button", { name: "Restore everything" }).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "Restored" }).waitFor();
  assert.equal(await page.locator(".bin-unfit").count(), 0, `${name}: everything fits`);
  await page.locator(".bin-back a").first().click();
  await page.locator("li.family", { hasText: "Caderno repetido" }).waitFor();
  const back = db.prepare("SELECT (SELECT count(*) FROM items WHERE barcode = '000301') AS items, (SELECT count(*) FROM deleted_items) AS bin").get();
  assert.deepEqual({ ...back }, { items: 1, bin: 0 }, `${name}: back in the catalog`);

  // The other deletion goes for good: a second Enter goes back, and Tab reaches the button.
  await page.goto(`${base}/equipe/acervo/lixeira`);
  await page.locator(".bin-table a").focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/lixeira\/\d+$/);
  await page.getByRole("link", { name: "Delete for good…" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/para-sempre$/);
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), "Cancel", `${name}: the focus is on Cancel`);
  await page.keyboard.press("Enter");
  await page.waitForURL(/lixeira\/\d+$/);
  const waiting = "SELECT count(*) AS n FROM deleted_works WHERE image IS NOT NULL";
  assert.equal(db.prepare(waiting).get().n, 1, `${name}: nothing went`);
  await page.getByRole("link", { name: "Delete for good…" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/para-sempre$/);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "Deleted for good" }).waitFor();
  assert.equal(db.prepare(waiting).get().n, 0, `${name}: it went for good`);
  db.close();
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: a block is deleted from its dialog, never by accident, and comes back from the bin`);
  } finally {
    await browser.close();
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
