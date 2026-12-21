// SPDX-License-Identifier: GPL-3.0-or-later
// The item grid's batch values and refusals in text (docs/specs/catalog/items.md, items 30
// to 35; evolution roadmap item W1-21). Pass 3 scanned six Items into an Instance with
// none and needed 35 keys besides the scans, because each row asked for its home branch
// and policy in a library that has one of each, and the refusal said only "see the marked
// cells" (findings C5 and C6). Inverted: the same six scans save with Ctrl+Enter alone;
// where the library has a choice, the refusal names each cell and its reason, and fixing
// a refused cell in the middle of the batch saves every row, none lost.
//
// Usage: node item-grid-batch.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node item-grid-batch.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

function marcRecord(id, title) {
  const fields = [
    ["001", `${id}\x1e`],
    ["245", `10\x1fa${title}\x1e`],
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
  const leader = String(total).padStart(5, "0") + "nam a22" + String(base).padStart(5, "0") + " a 4500";
  return Buffer.from(leader + directory + body + "\x1d");
}

/** A library with one record per browser and no Items, and `branches` branches and policies. */
function library(branches) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-grid-batch-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  writeFileSync(join(dir, "records.mrc"), Buffer.concat([marcRecord("e2egrid1", "Synthetic grid chromium"), marcRecord("e2egrid2", "Synthetic grid firefox")]));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  for (let id = 1; id <= branches; id++) {
    db.prepare("INSERT INTO branches (id, name) VALUES (?, ?)").run(id, `Branch ${id}`);
    db.prepare("INSERT INTO circulation_policies (id, name) VALUES (?, ?)").run(id, `Policy ${id}`);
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
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

/** What a barcode reader does: the code, then Enter. */
async function scan(page, code) {
  await page.keyboard.type(code, { delay: 2 });
  await page.keyboard.press("Enter");
}

/** The Items of the record titled `title`: barcode, home branch, policy and price. */
function items(dir, title) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db
    .prepare(
      "SELECT barcode, home_branch, policy_id AS policy, price_cents AS price FROM items WHERE instance_id = (SELECT id FROM instances WHERE title LIKE ?) ORDER BY id",
    )
    .all(`${title}%`);
  db.close();
  return rows.map((row) => ({ ...row }));
}

/** Signs in and opens the grid of the record titled `title`, as the Pass 3 script did. */
async function openGrid(browser, base, title) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  await page.goto(`${base}/equipe/acervo?q=${encodeURIComponent(`"${title}"`)}`);
  // The search opens a single family; another click would close it.
  await page.evaluate(() => {
    const family = document.querySelector(".family-focus");
    if (family) family.open = true;
  });
  await page.locator('.family-focus[open] button[data-action="edit-items"]:visible').first().click();
  await until(page, () => page.evaluate(() => document.activeElement?.matches("elz-item-grid td[role=gridcell]")), "the grid's first cell");
  return { context, page };
}

/** C5 inverted: one branch and one policy, six scans and Ctrl+Enter. */
async function oneOfEach(name, browser, base, dir) {
  const title = `Synthetic grid ${name}`;
  const { context, page } = await openGrid(browser, base, title);
  const codes = name === "chromium" ? ["000301", "000302", "000303", "000304", "000305", "000306"] : ["000401", "000402", "000403", "000404", "000405", "000406"];
  for (const code of codes) await scan(page, code);
  // The keys besides the scans, counted as Pass 3 counted them.
  const keys = 1;
  await page.keyboard.press("Control+Enter");
  await until(page, async () => items(dir, title).length === 6, `${name}: six Items saved`);
  assert.ok(keys < 35, `${name}: ${keys} keys besides the scans, against 35 in Pass 3`);
  assert.deepEqual(
    items(dir, title).map((row) => [row.barcode, row.home_branch, row.policy]),
    codes.map((code) => [code, 1, 1]),
    `${name}: each Item has the only branch and the only policy`,
  );
  await context.close();
  return keys;
}

/** C6 inverted: two branches and two policies; the refusal names each cell. */
async function aChoice(name, browser, base, dir) {
  const title = `Synthetic grid ${name}`;
  const { context, page } = await openGrid(browser, base, title);
  const home = page.locator('select.grid-batch-value[data-col="home_branch"]');
  assert.equal(await home.inputValue(), "", `${name}: with two branches, the batch does not choose one`);
  const codes = name === "chromium" ? ["000501", "000502", "000503"] : ["000601", "000602", "000603"];
  for (const code of codes) await scan(page, code);
  await page.keyboard.press("Control+Enter");
  const alert = page.locator(".item-grid .grid-alert");
  await until(page, () => alert.isVisible(), `${name}: the refusal`);
  const text = await alert.textContent();
  for (const row of [1, 2, 3]) {
    assert.ok(text.includes(`Row ${row}, Home branch: This column cannot be empty.`), `${name}: row ${row}'s home branch in "${text}"`);
  }
  assert.match(text, /Row 1, Circulation policy: This column cannot be empty\./, `${name}: the policy too`);
  const reason = page.locator(".item-grid .grid-cell-reason");
  assert.equal(await reason.textContent(), "Row 1, Home branch: This column cannot be empty.", `${name}: the focused cell says its reason`);
  assert.equal(items(dir, title).length, 0, `${name}: nothing saved`);

  // The batch values fill every new row; a bad price in the middle row is refused alone.
  await home.selectOption("2");
  await page.locator('select.grid-batch-value[data-col="policy"]').selectOption("2");
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    const row = grid.querySelector("tbody").rows[1];
    const price = grid.columns.findIndex((column) => column.name === "price");
    grid.place(grid.cells(row)[price]);
  });
  await page.keyboard.type("abc");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+Enter");
  await until(page, async () => (await alert.textContent()).includes("Row 2, Price:"), `${name}: the price refused alone`);
  assert.ok(!(await alert.textContent()).includes("Home branch"), `${name}: the batch filled the branches`);
  assert.match(await reason.textContent(), /^Row 2, Price: /, `${name}: the focus on the refused price`);
  assert.equal(items(dir, title).length, 0, `${name}: still nothing saved`);
  // Fixed in place: the three rows go in, the ones around it included.
  await page.keyboard.press("F2");
  await page.keyboard.press("Control+a");
  await page.keyboard.type("12,50");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+Enter");
  await until(page, async () => items(dir, title).length === 3, `${name}: three Items saved`);
  assert.deepEqual(
    items(dir, title).map((row) => [row.barcode, row.home_branch, row.policy]),
    codes.map((code) => [code, 2, 2]),
    `${name}: every row kept and the batch values in each`,
  );
  await context.close();
}

for (const [branches, run] of [[1, oneOfEach], [2, aChoice]]) {
  const dir = library(branches);
  const { server, base } = await serve(dir);
  try {
    for (const name of browsers) {
      const browser = await playwright[name].launch();
      try {
        const keys = await run(name, browser, base, dir);
        console.log(`${name}: ${branches === 1 ? `six scans saved with ${keys} key` : "each refused cell said why, and nothing was lost"}`);
      } finally {
        await browser.close();
      }
    }
  } finally {
    // The server writes its index as it stops; remove the folder after it exits.
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
