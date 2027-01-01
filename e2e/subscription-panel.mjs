// SPDX-License-Identifier: GPL-3.0-or-later
// The panel of a subscription (docs/specs/serials/subscriptions.md, items 24.5 to 24.8;
// evolution roadmap item W3-21): the situation counts what the claims page lists, its
// actions are reached by keyboard before anything else of the page, the cost adds up by
// year, and the page fits a phone and works without a script.
//
// Usage: node subscription-panel.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node subscription-panel.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const PAGE = "/equipe/periodicos/assinaturas/1";

function marcRecord() {
  const fields = [
    ["001", "e2e-panel-1\x1e"],
    ["245", "10\x1faFictional magazine\x1e"],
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

const now = new Date();
/** The first day of the month `ago` months before this one. */
const month = (ago) => new Date(Date.UTC(now.getFullYear(), now.getMonth() - ago, 1)).toISOString().slice(0, 10);

/** A subscription of a vendor, about to end, with one issue late, one missing and two that
 * came, paid by a line of last year on an invoice and a line of this year. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-panel-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  writeFileSync(join(dir, "records.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const inDays = (days) => new Date(now.getTime() + days * 86_400_000).toISOString().slice(0, 10);
  const year = now.getUTCFullYear();
  db.exec(`INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Fictional Agency', 1, '');
    INSERT INTO budgets (id, description, first_day, last_day, active, locked)
      VALUES (1, 'Budget', '${year}-01-01', '${year}-12-31', 1, 0);
    INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
      VALUES (1, 1, 'SER', 'ser', 'Serials', 0, 'anyone');
    INSERT INTO baskets (id, vendor_id, name, created_on) VALUES (1, 1, 'Magazines', '${year}-01-05');
    INSERT INTO invoices (id, vendor_id, number, number_key) VALUES (1, 1, 'INV 7', 'inv 7');`);
  db.prepare(
    `INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id, value_x, value_y,
                                value_z, inner_x, inner_y, inner_z, first_issue, start_date, length_unit, length,
                                typed_end, end_date)
     SELECT 1, id, 1, 7, 1, 5, 0, 0, 0, 0, 0, ?, ?, 'issues', 12, ?, ? FROM instances`,
  ).run(month(4), month(4), inDays(10), inDays(10));
  db.exec("INSERT INTO subscription_vendors (subscription_id, vendor_id) VALUES (1, 1)");
  const issue = db.prepare(
    `INSERT INTO serial_issues (id, subscription_id, status, planned, published, value_x, value_y, value_z)
     VALUES (?, 1, ?, ?, ?, ?, 0, 0)`,
  );
  // The next issue comes before the end: a subscription whose last one is planned after it has
  // expired, whatever the day of the month this runs on.
  const issues = [
    ["arrived", month(4)], ["missing", month(3)], ["arrived", month(2)], ["late", month(1)], ["expected", inDays(5)],
  ];
  issues.forEach(([status, day], at) => issue.run(at + 1, status, day, day, at + 1));
  const line = db.prepare(
    `INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received, rate, list_includes_tax,
        list_price, discount, tax_rate, retail, replacement, estimated, unit, retail_tax_included,
        retail_tax_excluded, estimated_tax_included, estimated_tax_excluded, unit_tax_included, unit_tax_excluded,
        tax_value, status, created_on)
     SELECT :id, 1, id, 1, 1, :received, 100000, 1, :price, 0, 0, :price, :price, :price, :price, :price,
        :price, :price, :price, :price, :price, 0, :status, :day FROM instances`,
  );
  const lines = [
    { ":id": 1, ":received": 1, ":price": 40_000_000, ":status": "complete", ":day": `${year - 1}-02-01` },
    { ":id": 2, ":received": 0, ":price": 45_500_000, ":status": "ordered", ":day": `${year}-01-05` },
    { ":id": 3, ":received": 0, ":price": 99_000_000, ":status": "cancelled", ":day": `${year}-01-05` },
  ];
  for (const values of lines) {
    line.run(values);
    db.prepare("INSERT INTO order_line_subscriptions (line_id, subscription_id) VALUES (?, 1)").run(values[":id"]);
  }
  db.exec(`INSERT INTO order_line_receipts (line_id, received_on, invoice_id) VALUES (1, '${year - 1}-02-20', 1)`);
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

const text = (locator) => locator.evaluate((node) => node.textContent.replace(/\s+/g, " ").trim());
const texts = (locator) =>
  locator.evaluateAll((nodes) => nodes.map((node) => node.textContent.replace(/\s+/g, " ").trim()));

async function check(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1360, height: 900 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await signIn(page, base);

  await page.goto(`${base}/equipe/periodicos/reclamacoes?fornecedor=1`);
  const claimable = await page.locator('td[data-label="Number"]').count();
  assert.equal(claimable, 2, `${name}: the claims page lists the late and the missing issue`);

  await page.goto(`${base}${PAGE}`);
  const situation = await texts(page.locator(".subscription-situation .situation-line"));
  assert.equal(situation.length, 2, `${name}: ${situation.join("; ")}`);
  assert.equal(situation[0], `${claimable} issues to claim From Fictional Agency. Claim issues`);
  assert.match(situation[1], /^This subscription is about to expire: it ends on .* 10 days left\. Renew$/);
  const figures = await texts(page.locator(".subscription-figures .subscription-figure"));
  assert.deepEqual(figures.slice(0, 2), ["2", String(claimable)], `${name}: what came and what did not`);

  // By keyboard: the lines' actions, then the panel's, then the links to the sections.
  await page.locator(".entity-history-link a").focus();
  const reached = [];
  for (let at = 0; at < 9; at += 1) {
    await page.keyboard.press("Tab");
    reached.push(await page.evaluate(() => document.activeElement.textContent.trim()));
  }
  assert.deepEqual(
    reached.slice(0, 6),
    ["Claim issues", "Renew", "Receive issues", "Claim issues", "Renew", "Edit"],
    `${name}: ${reached.join("; ")}`,
  );
  await page.locator('.subscription-sections a[href="#pedidos"]').focus();
  await page.keyboard.press("Enter");
  // The title of the section stops below the fixed header, not under it.
  await page.waitForFunction(() => {
    const title = document.querySelector("#subscription-orders-title").getBoundingClientRect();
    const over = document.elementFromPoint(title.left + 4, title.top + title.height / 2);
    return title.top > 0 && title.bottom < innerHeight && over?.id === "subscription-orders-title";
  });

  // The cost: three lines, the invoice of the one that came, and no cancelled line in a year.
  const rows = await texts(page.locator(".subscription-orders-table tbody tr"));
  assert.equal(rows.length, 3, `${name}: ${rows.join("; ")}`);
  assert.equal(await page.locator('.subscription-orders-table a[href="/equipe/aquisicao/notas-fiscais/1"]').count(), 1);
  const year = now.getUTCFullYear();
  assert.equal(await text(page.locator(".subscription-years")), `${year}45.50${year - 1}40.00`);
  if (process.env.ELZEVIR_EVIDENCE) await page.screenshot({ path: join(process.env.ELZEVIR_EVIDENCE, `${name}.png`), fullPage: true });

  // On a phone nothing runs over the side, once the relation map has put its cords away: it
  // does so in the frame after the window changes.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForFunction(() => document.querySelectorAll(".relation-map .cord-path").length === 0);
  const over = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  assert.ok(over <= 0, `${name}: the page fits a phone (${over} px over)`);
  if (process.env.ELZEVIR_EVIDENCE) await page.screenshot({ path: join(process.env.ELZEVIR_EVIDENCE, `${name}-phone.png`), fullPage: true });
  assert.deepEqual(errors, [], `${name}: no script error`);

  // Without a script the same links work.
  const plain = await browser.newContext({ locale: "en-US", javaScriptEnabled: false });
  const paper = await plain.newPage();
  await signIn(paper, base);
  await paper.goto(`${base}${PAGE}`);
  await paper.locator(".subscription-situation .situation-action").first().click();
  assert.match(paper.url(), /\/equipe\/periodicos\/reclamacoes\?fornecedor=1$/, `${name}: the claims page of the vendor`);
  await plain.close();
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base);
    console.log(`${name}: the situation, the keyboard, the cost, the phone and the page without scripts`);
  } finally {
    await browser.close();
    server.kill("SIGKILL");
    await once(server, "exit").catch(() => {});
    rmSync(dir, { recursive: true, force: true });
  }
}
