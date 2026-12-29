// SPDX-License-Identifier: GPL-3.0-or-later
// Changing many subscriptions at once (docs/specs/serials/subscription-batches.md; evolution
// roadmap item W3-21): 40 subscriptions of a vendor, one of them closed, go to another one by
// keyboard alone, after a preview that writes nothing, and the batch is undone as a whole.
// The same path works without scripts, and the pages fit a phone.
//
// Usage: node subscription-batch.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node subscription-batch.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const LIST = "/equipe/periodicos/assinaturas";
const MANY = 40;
const CLOSED = 20;

function marcRecord(number) {
  const fields = [
    ["001", `e2e-batch-${number}\x1e`],
    ["245", `10\x1faFictional magazine ${String(number).padStart(2, "0")}\x1e`],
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
  return `${String(total).padStart(5, "0")}nas a22${String(base).padStart(5, "0")} a 4500${directory}${body}\x1d`;
}

/** 40 subscriptions bought through "First Agency", the 20th closed, and a second vendor. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-subscription-batch-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const records = Array.from({ length: MANY }, (_, at) => marcRecord(at + 1)).join("");
  writeFileSync(join(dir, "records.mrc"), records);
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO vendors (id, name, active, notes) VALUES (1, 'First Agency', 1, ''), (2, 'Second Agency', 1, '');
    INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id, value_x, value_y,
                               value_z, inner_x, inner_y, inner_z, first_issue, start_date, length_unit, length,
                               typed_end, end_date, closed)
      SELECT row_number() OVER (ORDER BY id), id, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2098-01-15', '2098-01-01',
             'issues', 12, '2099-01-01', '2099-01-01', 0 FROM instances;
    UPDATE subscriptions SET closed = 1 WHERE id = ${CLOSED};
    INSERT INTO subscription_vendors (subscription_id, vendor_id) SELECT id, 1 FROM subscriptions;`);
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

/** How many subscriptions name each vendor. */
function vendors(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db.prepare("SELECT vendor_id, count(*) AS many FROM subscription_vendors GROUP BY vendor_id").all();
  db.close();
  return Object.fromEntries(rows.map((row) => [row.vendor_id, row.many]));
}

const focused = (page) => page.evaluate(() => document.activeElement.textContent.replace(/\s+/g, " ").trim());
/** Whether the focus comes to what reads `label`: the browser gives it (`autofocus`) as it draws the page. */
const comes = (page, label) => page
  .waitForFunction((wanted) => document.activeElement.textContent.replace(/\s+/g, " ").trim() === wanted, label)
  .then(() => true, () => false);

/**
 * Until the last line of the page came: its address and its first lines come before. Asked
 * from here, because a page with its scripts off cannot wait by itself.
 */
async function whole(page) {
  for (let left = 200; left > 0; left -= 1) {
    if ((await page.evaluate(() => document.readyState)) === "complete") return;
    await page.waitForTimeout(50);
  }
  assert.fail("the page did not finish coming");
}

/**
 * Opens the list of what the first vendor sells, once all of it is there. The list is read
 * from the search index, which follows the database once a second: just after a batch is
 * undone it still finds only the closed subscription, which had kept its vendor.
 */
async function listed(page, name, base) {
  const deadline = Date.now() + 30000;
  for (;;) {
    await page.goto(`${base}${LIST}?situacao=all&fornecedor=1`);
    const found = await page.locator(".contents-table tbody tr").count();
    if (found === MANY) return;
    assert.ok(Date.now() < deadline, `${name}: timed out waiting for the index; the list has ${found} of ${MANY}`);
    await page.waitForTimeout(250);
  }
}

async function fits(page, name, what) {
  const width = page.viewportSize().width;
  const wide = await page.evaluate(() => document.documentElement.scrollWidth);
  assert.ok(wide <= width, `${name}: ${what} is ${wide} px wide in a window of ${width}`);
}

/** Tabs until the focused element reads `label`. */
async function tabTo(page, name, label, most = 80) {
  for (let at = 0; at < most; at += 1) {
    await page.keyboard.press("Tab");
    if ((await focused(page)) === label) return;
  }
  assert.fail(`${name}: "${label}" was not reached in ${most} tabs`);
}

async function check(name, browser, base, dir, javaScriptEnabled, viewport) {
  const context = await browser.newContext({ locale: "en-US", viewport, javaScriptEnabled });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await signIn(page, base);

  // From the list of what the vendor sells, every state, to the choice: all 40 ticked.
  await listed(page, name, base);
  const change = page.getByRole("link", { name: "Change or renew these subscriptions…" });
  await change.focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/lotes\/nova\?/);
  await whole(page);
  assert.equal(await page.locator('input[name="assinatura"]:checked').count(), MANY, `${name}: all ticked`);
  await fits(page, name, "the choice");

  // By keyboard: the change, the vendor, then the preview.
  await page.locator('input[name="mudar"][value="fornecedor"]').focus();
  await page.keyboard.press("Space");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.name), "fornecedor", `${name}: the field beside it`);
  await page.keyboard.press("S");
  await tabTo(page, name, "See what will change");
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "What will change" }).waitFor();
  await whole(page);
  assert.ok(await comes(page, "What will change"), `${name}: the focus goes to the preview`);
  await fits(page, name, "the preview");
  const preview = page.locator('section[aria-labelledby="batch-preview"]');
  assert.equal(await preview.locator("tbody tr").count(), MANY - 1, `${name}: the preview lists each one`);
  assert.match(
    await preview.textContent(),
    new RegExp(`Fictional magazine ${CLOSED}: it is closed\\.`),
    `${name}: why the closed one stays`,
  );
  assert.deepEqual(vendors(dir), { 1: MANY }, `${name}: the preview writes nothing`);

  await tabTo(page, name, `Change ${MANY - 1} subscriptions`, 1);
  await page.keyboard.press("Enter");
  await page.waitForURL(/lotes\/\d+\?feito=1/);
  await whole(page);
  assert.deepEqual(vendors(dir), { 1: 1, 2: MANY - 1 }, `${name}: all but the closed one changed`);
  await fits(page, name, "the batch");

  // The undoing, by keyboard too.
  await page.locator("summary", { hasText: "Undo this batch…" }).focus();
  await page.keyboard.press("Enter");
  await tabTo(page, name, `Undo it in ${MANY - 1} subscriptions`, 1);
  await page.keyboard.press("Enter");
  await page.waitForURL(/lotes\/\d+\?feito=2/);
  await whole(page);
  assert.deepEqual(vendors(dir), { 1: MANY }, `${name}: every one has its vendor back`);
  await page.goto(`${base}${LIST}/lotes`);
  assert.match(await page.locator("tbody tr").first().textContent(), /39 subscriptions changed; undone on/);
  await fits(page, name, "the list of batches");
  assert.deepEqual(errors, [], `${name}: no script error`);
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(`${name}, scripts on`, browser, base, dir, true, { width: 1360, height: 900 });
    await check(`${name}, scripts off, phone`, browser, base, dir, false, { width: 390, height: 844 });
    console.log(`${name}: ${MANY} subscriptions change vendor and are given back, by keyboard`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
