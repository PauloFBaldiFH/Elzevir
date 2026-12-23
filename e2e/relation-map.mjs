// SPDX-License-Identifier: GPL-3.0-or-later
// The relation maps of a subscription and of an order line
// (docs/specs/interface/relation-map.md; evolution roadmap item W3-24): the Instance, the
// subscription, its issues and the Items made from them, and what a purchase comes from and
// what came of it, joined by cords. The cords are drawn, the one of what is late is broken,
// and the same relations are a list. The whole journey is done by keyboard. On a narrow
// screen and without a script no cord is drawn, and the list still says every relation.
//
// Usage: node relation-map.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node relation-map.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const PAGE = "/equipe/periodicos/assinaturas/1";
const ORDER = "/equipe/aquisicao/linhas";

function marcRecord() {
  const fields = [
    ["001", "e2e-map-1\x1e"],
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
/** The first day of the month `ago` months before this one, or after it when negative. */
const month = (ago) => new Date(Date.UTC(now.getFullYear(), now.getMonth() - ago, 1)).toISOString().slice(0, 10);

/** An order closed long ago with a vendor that delivers in ten days: of its five copies two
 * came on an invoice, one of them already an Item, and three are late. */
function purchase(db) {
  db.exec(`
    INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Fictional Books', 1, '');
    INSERT INTO vendor_purchasing (vendor_id, postal_address, physical_address, phone, fax, website,
                                   account_number, kind, list_includes_tax, invoice_includes_tax, delivery_days)
      VALUES (1, '', '', '', '', '', '', '', 0, 0, 10);
    INSERT INTO budgets (id, description, first_day, last_day, active, locked)
      VALUES (1, 'Fictional budget', '${month(6)}', '${month(-6)}', 1, 0);
    INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
      VALUES (1, 1, 'BOOKS', 'books', 'Books', 100000000, 'anyone');
    INSERT INTO baskets (id, vendor_id, name, created_on, closed_on)
      VALUES (1, 1, 'Fictional basket', '${month(3)}', '${month(3)}');
    INSERT INTO suggestions (id, title, status, suggested_on)
      VALUES (1, 'A title someone asked for', 'ordered', '${month(4)}');
    INSERT INTO invoices (id, vendor_id, number, number_key) VALUES (1, 1, 'INV 9', 'inv 9');`);
  for (const [id, quantity, received, status] of [[1, 3, 0, "partial"], [2, 2, 2, "complete"]]) {
    db.prepare(
      `INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received, rate, list_includes_tax,
         list_price, discount, tax_rate, retail, replacement, estimated, unit, retail_tax_included,
         retail_tax_excluded, estimated_tax_included, estimated_tax_excluded, unit_tax_included,
         unit_tax_excluded, tax_value, status, created_on)
       SELECT ?, 1, id, 1, ?, ?, 100000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, ?, ? FROM instances`,
    ).run(id, quantity, received, status, month(3));
  }
  db.exec(`
    INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES (1, 1);
    INSERT INTO order_line_receipts (line_id, parent_id, received_on, invoice_id)
      VALUES (2, 1, '${month(2)}', 1);
    INSERT INTO order_line_items (item_id, line_id) VALUES (2, 2);`);
}

/** One subscription: an issue late since long ago, three that came, one of them with two
 * Items, and the next, not yet due. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-map-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  writeFileSync(join(dir, "records.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT INTO branches (id, name) VALUES (1, 'Central')");
  db.exec("INSERT INTO circulation_policies (id, name) VALUES (40, 'Periodical')");
  db.prepare(
    `INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id, value_x, value_y,
                                value_z, inner_x, inner_y, inner_z, first_issue, start_date, length_unit, length)
     SELECT 1, id, 1, 7, 1, 5, 0, 0, 0, 0, 0, ?, ?, 'issues', 48 FROM instances`,
  ).run(month(5), month(5));
  const issue = db.prepare(
    `INSERT INTO serial_issues (id, subscription_id, status, planned, published, value_x, value_y, value_z)
     VALUES (?, 1, ?, ?, ?, ?, 0, 0)`,
  );
  const issues = [["late", 5], ["arrived", 3], ["arrived", 2], ["arrived", 1], ["expected", -1]];
  issues.forEach(([status, ago], at) => issue.run(at + 1, status, month(ago), month(ago), at + 1));
  for (const barcode of ["R0001", "R0002"]) {
    db.prepare(
      `INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
       SELECT id, ?, 1, 1, 40 FROM instances`,
    ).run(barcode);
  }
  db.exec("INSERT INTO serial_items (item_id, issue_id) SELECT id, 4 FROM items");
  purchase(db);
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

/** Every relation the list says, as "block > words > other block". */
const listed = (page) =>
  page.locator(".relation-list > ul > li").evaluateAll((groups) =>
    groups.flatMap((group) =>
      [...group.querySelectorAll(".cord-line")].map(
        (line) => `${group.dataset.of} > ${line.querySelector(".cord-relation").textContent} > ${line.hash.slice(1)}`,
      ),
    ),
  );

/** The cords drawn on the page, as [from, to, broken], once the script drew them. */
async function drawn(page) {
  // The labels depend on the fonts, so the paths are what the script waits for.
  await page.locator(".relation-map .cord-path").first().waitFor({ state: "attached" });
  return page
    .locator(".relation-map .cord-path")
    .evaluateAll((paths) => paths.map((path) => [path.dataset.from, path.dataset.to, path.classList.contains("missing")]));
}

/** Every cord drawn is a line of the list at both of its ends. */
async function listedTwice(name, page, cords) {
  const lines = await listed(page);
  assert.equal(lines.length, cords.length * 2, `${name}: ${lines.join("; ")}`);
  for (const [from, to] of cords) {
    assert.ok(lines.some((line) => line.startsWith(`${from} >`) && line.endsWith(`> ${to}`)), `${name}: ${from} to ${to}`);
    assert.ok(lines.some((line) => line.startsWith(`${to} >`) && line.endsWith(`> ${from}`)), `${name}: ${to} to ${from}`);
  }
}

/** The order that is late, by keyboard, up to the part that came and its Item. */
async function order(name, page, base) {
  await page.goto(`${base}${ORDER}/1`);
  const cords = await drawn(page);
  const instance = await page.locator('.relation-item[id^="instancia-"]').getAttribute("id");
  assert.deepEqual(
    cords.sort(),
    [
      ["cesta-1", "linha-1", false],
      ["fundo-1", "linha-1", false],
      ["linha-1", instance, true],
      ["linha-1", "linha-2", false],
      ["sugestao-1", "linha-1", false],
    ].sort(),
    `${name}: the cords of an order, the one of what did not come broken`,
  );
  await listedTwice(name, page, cords);
  const focus = () => page.evaluate(() => document.activeElement?.id || document.activeElement?.hash || "");
  await page.locator("#linha-1").focus();
  await page.keyboard.press("ArrowRight");
  assert.equal(await focus(), instance, `${name}: what the order buys`);
  await page.keyboard.press("ArrowDown");
  assert.equal(await focus(), "linha-2", `${name}: the part that came`);
  await Promise.all([page.waitForURL(`**${ORDER}/2`), page.keyboard.press("Enter")]);
  const part = await drawn(page);
  assert.ok(part.some(([from, to]) => from === "linha-2" && to === "nota-1"), `${name}: its invoice`);
  assert.ok(part.some(([from, to]) => from === "linha-2" && to === "exemplar-2"), `${name}: its Item`);
  assert.ok(part.every(([, , broken]) => !broken), `${name}: nothing late in what came`);
  await listedTwice(name, page, part);
}

async function check(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1360, height: 900 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await signIn(page, base);
  await page.goto(`${base}${PAGE}`);
  const cords = await drawn(page);
  const instance = await page.locator(".relation-instance").getAttribute("id");
  assert.deepEqual(
    cords,
    [
      [instance, "assinatura-1", false],
      ["assinatura-1", "fasciculo-5", false],
      ["assinatura-1", "fasciculo-4", false],
      ["assinatura-1", "fasciculo-3", false],
      ["assinatura-1", "fasciculo-1", true],
      ["fasciculo-4", "exemplar-1", false],
      ["fasciculo-4", "exemplar-2", false],
    ],
    `${name}: one cord a relation, the late one broken`,
  );
  await listedTwice(name, page, cords);

  // By keyboard: from the subscription to the late issue, its line, and back.
  const focus = () => page.evaluate(() => document.activeElement?.id || document.activeElement?.hash || "");
  const press = async (key, expected) => {
    await page.keyboard.press(key);
    assert.equal(await focus(), expected, `${name}: ${key}`);
  };
  await page.locator("#assinatura-1").focus();
  assert.ok(await page.locator("#exemplar-1.lit").count(), `${name}: the focus lights the chain`);
  await press("ArrowLeft", instance);
  await press("ArrowRight", "assinatura-1");
  await press("ArrowRight", "fasciculo-5");
  await press("ArrowDown", "fasciculo-4");
  await press("ArrowRight", "exemplar-1");
  await press("ArrowDown", "exemplar-2");
  await press("ArrowDown", "exemplar-2");
  await press("ArrowLeft", "fasciculo-4");
  await press("ArrowDown", "fasciculo-3");
  await press("ArrowDown", "fasciculo-1");
  await press("c", "#assinatura-1");
  assert.match(await page.evaluate(() => document.activeElement.textContent), /late/, `${name}: the reason in words`);
  await press("Escape", "fasciculo-1");
  assert.equal(await page.locator(".relation-list[open]").count(), 0, `${name}: Esc closes the list`);
  await press("c", "#assinatura-1");
  await press("ArrowDown", "#fasciculo-4");
  await press("Enter", "fasciculo-4");
  await Promise.all([page.waitForURL(`**${PAGE}/fasciculos#linha-4`), page.keyboard.press("Enter")]);
  assert.equal(await page.locator("tr#linha-4").count(), 1, `${name}: the issue's line`);
  // The keys are in the help of this page.
  await page.goBack();
  await page.locator(".relation-map .cord-path").first().waitFor({ state: "attached" });
  await page.keyboard.press("?");
  await page.getByText("See the relationships of the block as a list").waitFor();
  await page.keyboard.press("Escape");

  await order(name, page, base);

  // On a phone the blocks are stacked, with no cord, and nothing runs over the side.
  for (const address of [PAGE, `${ORDER}/1`]) {
    await page.setViewportSize({ width: 1360, height: 900 });
    await page.goto(`${base}${address}`);
    await drawn(page);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForFunction(() => document.querySelectorAll(".relation-map .cord-path").length === 0);
    const over = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    assert.ok(over <= 0, `${name}: ${address} fits a phone (${over} px over)`);
  }
  assert.deepEqual(errors, [], `${name}: no script error`);

  const plain = await browser.newContext({ locale: "en-US", javaScriptEnabled: false });
  const paper = await plain.newPage();
  await signIn(paper, base);
  await paper.goto(`${base}${PAGE}`);
  assert.equal(await paper.locator(".cord-path").count(), 0, `${name}: no cord without a script`);
  await paper.locator(".relation-list summary").click();
  await paper.locator('[data-of="exemplar-1"] .cord-line').click();
  assert.match(paper.url(), /#fasciculo-4$/, `${name}: a line is a link`);
  await plain.close();
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base);
    console.log(`${name}: the cords of a subscription and of an order and their list, the keyboard, the phone and the page without scripts`);
  } finally {
    await browser.close();
    server.kill("SIGKILL");
    await once(server, "exit").catch(() => {});
    rmSync(dir, { recursive: true, force: true });
  }
}
