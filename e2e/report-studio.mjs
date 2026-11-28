// SPDX-License-Identifier: GPL-3.0-or-later
// Use a disposable institution, an English UI, and a fresh inventory studio account.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { join } from "node:path";

const base = process.env.ELZEVIR_URL;
const password = process.env.ELZEVIR_PASSWORD;
assert.ok(base && password);
const browser = await chromium.launch({executablePath: process.env.CHROMIUM_PATH});
try {
  const page = await browser.newPage({ viewport: {width:1366, height:768} });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  const shot = async name => {
    if (process.env.ELZEVIR_EVIDENCE) await page.screenshot({path:join(process.env.ELZEVIR_EVIDENCE, name + ".png")});
  };
  await page.goto(base + "/equipe/login");
  await page.fill("#login", process.env.ELZEVIR_LOGIN || "reporter");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(base + "/equipe");
  await page.goto(base + "/equipe/relatorios");
  await page.getByRole("link", {name:"Inventory report studio"}).click();
  const title = process.env.ELZEVIR_REPORT_NAME || "Available inventory sample";
  const definition = page.locator('input[name="definition"]');
  await page.locator('[data-op="and"]').focus();
  await page.keyboard.press("Enter");
  await page.locator('[id="socket-1"]').focus();
  await page.keyboard.press("Enter");
  assert.equal(JSON.parse(await definition.inputValue()).filter.and.length, 2);
  await page.locator('[data-op="not"]').dragTo(page.locator('[id="socket-1.2"]'));
  assert.ok(JSON.parse(await definition.inputValue()).filter.and[1].not);
  await page.click("#studio-undo");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter.and[1], {equal:"withdrawn"});
  await page.click("#studio-redo");
  await page.locator('[id="field-1.2.1"]').selectOption("item_id");
  await page.locator('[id="socket-1.2"]').scrollIntoViewIfNeeded();
  await shot("blocks");
  await page.locator('input[name="name"]').fill(title);
  await page.locator('button[value="save"]').click();
  await page.waitForURL(/\?id=\d+/);
  assert.ok(JSON.parse(await definition.inputValue()).filter.and[1].not);
  await page.locator('button[value="to_sql"]').click();
  const generated = await page.locator("#studio-sql").inputValue();
  assert.match(generated, /ORDER BY item_id$/);
  await page.locator('button[value="to_blocks"]').click();
  assert.ok(JSON.parse(await definition.inputValue()).filter.and[1].not);
  await page.locator('button[value="html"]').click();
  await page.waitForSelector("#preview-title");
  assert.ok(await page.locator(".studio-table tbody tr").count() <= 100);
  await page.locator("#preview-title").scrollIntoViewIfNeeded();
  await shot("preview");
  await page.locator('select[name="mode"]').selectOption("sql");
  await page.locator("#studio-sql").scrollIntoViewIfNeeded();
  await page.emulateMedia({ colorScheme:"dark" });
  await page.locator("#studio-sql").fill("SELECT home_branch_id, count(*) FROM inventory_v1 GROUP BY home_branch_id ORDER BY home_branch_id");
  await page.locator('button[value="to_blocks"]').click();
  assert.match(await page.getByRole("alert").innerText(), /cannot be represented/);
  assert.match(await page.locator("#studio-sql").inputValue(), /count/);
  await shot("sql");
  await page.locator('button[value="html"]').click();
  await page.waitForSelector("#preview-title");
  const downloaded = page.waitForEvent("download");
  await page.locator('button[value="xlsx"]').click();
  assert.equal((await downloaded).suggestedFilename(),"inventory-preview.xlsx");
  await page.getByRole("link", {name:"New report / My reports"}).click();
  await page.getByRole("link", {name:title,exact:true}).waitFor();
  await page.setViewportSize({width:1920,height:1080});
  await shot("library");
  assert.deepEqual(errors, []);
  console.log("report studio: keyboard and drag composition, undo/redo, private save, reopen, SQL, preview, download passed");
} finally {
  await browser.close();
}
