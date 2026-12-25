// SPDX-License-Identifier: GPL-3.0-or-later
// What is left of the first Report Studio beside the blocks (docs/specs/operations/reports.md,
// "One editor for the reports of the catalog"): the library and its preferences, the page of a
// query in SQL and its way to the blocks, and the form of a saved report by branch whose filter
// tests a total, which has no block yet, by keyboard. The blocks themselves are in report-page.mjs.
//
//   npm run report-studio -- ../target/debug/elzevir chromium firefox
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve as resolvePath } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium, firefox } from "playwright";

const [, , given, ...names] = process.argv;
const binary = resolvePath(given ?? "../target/debug/elzevir");
const browsers = { chromium, firefox };
const password = "synthetic-e2e-password";

const dir = mkdtempSync(join(tmpdir(), "elzevir-report-studio-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--report-studio", "--report-sql", "--report-export"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`INSERT INTO branches (id, name) VALUES (71, 'East'), (72, 'West');
  INSERT INTO circulation_policies (id, name) VALUES (71, 'Shelf');
  INSERT INTO works (id, title) VALUES (71, 'Tales');
  INSERT INTO instances (id, work_id, title) VALUES (71, 71, 'Tales');
  INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
    VALUES (1, 71, 'E-1', 71, 71, 71), (2, 71, 'E-2', 71, 71, 71), (3, 71, 'W-1', 72, 72, 71);
  INSERT INTO report_branch_grants (staff_id, branch_id)
    SELECT staff_accounts.id, branches.id FROM staff_accounts, branches;`);
const oldReport = db.prepare("INSERT INTO report_definitions (owner, revision, name) SELECT id, 1, ? FROM staff_accounts RETURNING id");
const oldBody = db.prepare("INSERT INTO report_revisions (report_id, revision, mode, body) VALUES (?, 1, 'blocks', ?)");
/** A report of version 1 for each browser, saved before the movements of the desk were in the model. */
const totals = Object.fromEntries(
  Object.keys(browsers).map((name) => {
    const { id } = oldReport.get(`Busy branches in ${name}`);
    oldBody.run(id, JSON.stringify({ version: 101, columns: ["branch_name", "checkouts", "local_uses"], filter: { greater: "local_uses" } }));
    return [name, id];
  }),
);
db.close();
const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies", "--lang", "en"]);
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

const STUDIO = `${base}/equipe/relatorios/estudio`;
const DRAFT = "SELECT item_id, home_branch_id FROM inventory_v1 WHERE home_branch_id = :value ORDER BY item_id";
const definition = (page) => page.evaluate(() => JSON.parse(document.querySelector("#report-editor [name=definition]").value));
/** The focus a page starts with comes with its first paint, which can be after its load. */
const focuses = (page, id) => page.waitForFunction((wanted) => document.activeElement.id === wanted, id, { timeout: 10_000 });
const focusesOn = (page, start) => page.waitForFunction((wanted) => document.activeElement !== document.body && document.activeElement.textContent.startsWith(wanted), start, { timeout: 10_000 });

/** Leaving asks first, and staying keeps what was typed. */
async function asksBeforeLeaving(page) {
  const asked = page.waitForEvent("dialog").then(async (dialog) => {
    assert.equal(dialog.type(), "beforeunload");
    await dialog.dismiss();
  });
  await Promise.all([asked, page.locator(".report-studio nav a").first().click({ noWaitAfter: true })]);
}

/** A query over the relations of the report model is written, corrected, run, and saved. */
async function statement(name, page) {
  await page.goto(STUDIO);
  assert.equal(await page.locator("#report-editor").count(), 0, "the page of the Studio has no form");
  await page.getByRole("link", { name: "New query in SQL" }).press("Enter");
  await page.waitForURL(`${STUDIO}/sql`);
  await focuses(page, "studio-sql");
  const box = page.getByLabel("Query", { exact: true });
  const run = page.getByRole("button", { name: "Run report" });

  // What is wrong comes first, and its link puts the caret there.
  await box.fill("SELECT barcode, 'ação'\nFROM elsewhere");
  await run.press("Enter");
  await page.locator("#studio-error").waitFor();
  await focuses(page, "studio-error");
  const where = page.locator("[data-sql-offset]");
  assert.equal(await where.textContent(), "Line 2, column 6");
  await where.press("Enter");
  assert.equal(await box.evaluate((field) => field === document.activeElement && field.value.slice(field.selectionStart)), "elsewhere");

  const query = `SELECT item.barcode, branch.name AS "${name}"\nFROM item JOIN branch ON branch.id = item.home_branch\nORDER BY item.barcode`;
  await box.fill(query);
  assert.ok(await where.isHidden());
  await run.press("Enter");
  await page.locator(".report-lines").waitFor();
  assert.deepEqual(await page.locator(".report-lines td").allTextContents(), ["E-1", "East", "E-2", "East", "W-1", "West"]);
  await focusesOn(page, "3 lines");
  // It ran and is still not in the library.
  await asksBeforeLeaving(page);
  // Other lines of the same answer take the query along, and ask nothing.
  await page.getByLabel("Lines per page").selectOption("20");
  await page.getByRole("button", { name: "Show", exact: true }).press("Enter");
  await page.waitForFunction(() => document.querySelector("#report-lines-form [name=size]")?.value === "20");
  assert.equal(await box.inputValue(), query);
  await box.press("End");
  await page.keyboard.type(" ");
  assert.match(await page.locator("#studio-outdated").textContent(), /previous run/);

  await box.fill(query);
  await page.getByLabel("Report name").fill(`Relations in ${name}`);
  await page.getByRole("button", { name: "Save privately" }).press("Enter");
  await page.waitForURL(/\/\d+\/sql\?saved=true$/);
  await focusesOn(page, "Saved as revision 1");
  await page.locator(".report-studio nav a").first().press("Enter");
  await page.waitForURL(STUDIO);
  await page.getByRole("link", { name: `Relations in ${name}`, exact: true }).press("Enter");
  await page.waitForURL(/\/rodar$/);
  await page.getByRole("button", { name: "Run report" }).press("Enter");
  await page.locator(".report-lines td").first().waitFor();
  await page.getByRole("link", { name: "Change the query" }).press("Enter");
  await page.waitForURL(/\/\d+\/sql$/);
  assert.equal(await box.inputValue(), query);
}

/** A query that asks for a branch: the question is written beside it, and answered to run. */
async function asking(name, page) {
  await page.goto(`${STUDIO}/sql`);
  const box = page.getByLabel("Query", { exact: true });
  const query = "SELECT barcode FROM item WHERE home_branch = :branch ORDER BY barcode";
  await box.fill(query);
  const questions = page.locator("details.report-asking");
  await questions.locator("summary").press("Enter");
  await questions.locator("[name='ask.name']").first().fill("branch");
  await questions.locator("[name='ask.title']").first().fill("Which branch?");
  await questions.locator("[name='ask.answer']").first().selectOption("branch.id");
  await page.getByRole("button", { name: "Run report" }).press("Enter");
  const branch = page.getByLabel("Which branch?", { exact: true });
  await branch.waitFor();
  await focuses(page, "q-branch");
  await branch.selectOption({ label: "East" });
  await page.getByRole("button", { name: "Run report" }).press("Enter");
  await page.locator(".report-lines td").first().waitFor();
  assert.deepEqual(await page.locator(".report-lines td").allTextContents(), ["E-1", "E-2"]);

  await page.getByLabel("Report name").fill(`Asking in ${name}`);
  await page.getByRole("button", { name: "Save privately" }).press("Enter");
  await page.waitForURL(/\/\d+\/sql\?saved=true$/);
  await page.goto(page.url().replace(/sql\?saved=true$/, "rodar"));
  await page.getByLabel("Which branch?", { exact: true }).selectOption({ label: "West" });
  await page.getByRole("button", { name: "Run report" }).press("Enter");
  await page.locator(".report-lines td").first().waitFor();
  assert.deepEqual(await page.locator(".report-lines td").allTextContents(), ["W-1"]);
}

/** A query over a source of before keeps its form: run, warned about, saved, turned into blocks. */
async function sql(name, page) {
  await page.goto(`${STUDIO}/sql`);
  const box = page.getByLabel("Query", { exact: true });
  await box.fill(DRAFT);
  await page.getByRole("button", { name: "Run report" }).press("Enter");
  await page.locator("#report-editor [name=value]").waitFor();
  assert.equal(await box.inputValue(), DRAFT);

  // What the blocks cannot read says where, and the link puts the caret there.
  await box.fill("SELECT item_id\nFROM elsewhere");
  await asksBeforeLeaving(page);
  assert.equal(await box.inputValue(), "SELECT item_id\nFROM elsewhere");
  await page.getByLabel("Name", { exact: false }).first().fill(`Query in ${name}`);
  await page.getByRole("button", { name: "Open this query as blocks" }).press("Enter");
  const where = page.locator("[data-sql-offset]");
  await where.waitFor();
  assert.equal(await where.textContent(), "Line 2, column 6");
  await where.press("Enter");
  assert.equal(await box.evaluate((field) => field === document.activeElement && field.value.slice(field.selectionStart)), "elsewhere");

  await box.fill(DRAFT);
  assert.ok(await where.isHidden());
  await page.locator("#report-editor [name=value]").fill("71");
  await page.getByRole("button", { name: "Run preview" }).press("Enter");
  await page.locator(".studio-table").waitFor();
  assert.deepEqual(await page.locator(".studio-table td").allTextContents(), ["1", "71", "2", "71"]);
  const stale = page.locator("#studio-outdated");
  assert.equal(await stale.textContent(), "");
  await box.press("End");
  await page.keyboard.type(" ");
  assert.match(await stale.textContent(), /previous run/);
  await box.fill(DRAFT);
  assert.equal(await stale.textContent(), "");

  await page.getByRole("button", { name: "Save privately" }).press("Enter");
  await page.waitForURL(/estudio\?id=\d+/);
  assert.equal(await page.locator("#studio-sql").inputValue(), DRAFT);

  await page.getByRole("button", { name: "Open this query as blocks" }).press("Enter");
  await page.locator("#report-editor [data-does=undo]:enabled").waitFor();
  const opened = await definition(page);
  assert.equal(opened.entity, "item");
  assert.equal(opened.show.rows.columns.length, 2);
  assert.equal(await page.locator("#report-editor").getAttribute("data-unsaved"), "true");
  assert.equal(await page.locator("#report-name").inputValue(), `Query in ${name}`);
}

/** A favorite is marked without leaving the list, and the focus stays on its button. */
async function library(name, page) {
  await page.goto(STUDIO);
  const own = page.locator("#studio-library-list tbody tr").filter({ hasText: `Query in ${name}` });
  const star = own.getByRole("button", { name: "Add to favorites" });
  const id = await star.getAttribute("id");
  // A search typed and not sent yet stays while the list changes.
  await page.getByRole("searchbox", { name: "Search reports" }).fill("Query");
  await star.press("Enter");
  await own.getByRole("button", { name: "Remove from favorites" }).waitFor();
  assert.equal(await page.locator("#studio-library > [role=status]").textContent(), "Report added to favorites.");
  await focuses(page, id);
  assert.equal(await page.getByRole("searchbox", { name: "Search reports" }).inputValue(), "Query");
  await page.getByLabel("Favorites only").check();
  await page.locator("#studio-library-list form[method=get] button[type=submit]").press("Enter");
  await page.waitForURL(/favorites=true/);
  assert.equal(await page.locator("#studio-library-list tbody tr").count(), 1);
  await page.locator("#studio-library-list tbody tr").getByRole("button", { name: "Remove from favorites" }).press("Enter");
  await page.locator("#studio-library-list tbody").waitFor({ state: "detached" });
}

/**
 * The template of circulation is found by typing and opens as blocks. A saved report that tests a
 * total opens in the form, which is changed with keys alone.
 */
async function circulation(name, page) {
  await page.goto(`${STUDIO}/modelos`);
  await page.locator("#studio-template-search").fill("branch edit circulation");
  await page.keyboard.press("Enter");
  assert.equal(await page.evaluate(() => document.activeElement.textContent), "Edit circulation by branch");
  await page.keyboard.press("Enter");
  await page.waitForURL(/template=circulation/);
  await page.locator(".blocklySvg").first().waitFor();
  const blocks = JSON.parse(await page.locator("textarea[name=definition]").inputValue());
  assert.equal(blocks.entity, "branch");

  await page.goto(`${STUDIO}/${totals[name]}/montar`);
  await page.locator("#studio-blocks:not([hidden])").waitFor();
  const before = await definition(page);
  assert.equal(before.version, 101);
  assert.deepEqual(before.filter, { greater: "local_uses" });

  // A column goes, and comes back with undo.
  const [, second] = before.columns;
  await page.locator("#studio-column-search").focus();
  await page.locator(`#column-${second}`).press("Space");
  assert.ok(!(await definition(page)).columns.includes(second));
  await focuses(page, `column-${second}`);
  await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(await definition(page), before);

  // A comparison is found by its sign, chosen, and put in the filter.
  await page.locator("#studio-operator-search").fill(">=");
  await page.keyboard.press("Enter");
  assert.equal(await page.evaluate(() => document.activeElement.dataset.op), "greater_or_equal");
  await page.keyboard.press("Enter");
  await page.locator("[data-apply-operator]").first().press("Enter");
  const [test] = Object.entries((await definition(page)).filter);
  assert.equal(test[0], "greater_or_equal");
  await asksBeforeLeaving(page);
  await page.getByRole("button", { name: "Run preview" }).press("Enter");
  await page.locator(".studio-table").waitFor();
  assert.deepEqual((await definition(page)).filter, Object.fromEntries([test]));
  await page.locator("#report-editor [name=name]").fill(`Circulation in ${name}`);
  await page.getByRole("button", { name: "Save privately" }).press("Enter");
  // Saved, it runs like any other report, and what changes it leads back to the form.
  await page.waitForURL(/estudio\/\d+\/rodar/);
  await page.goto(STUDIO);
  await page.getByRole("link", { name: `Circulation in ${name}`, exact: true }).click();
  await page.waitForURL(/estudio\/\d+\/rodar/);
  await page.locator("a[href$='/montar']").press("Enter");
  await page.locator("#studio-blocks:not([hidden])").waitFor();
  assert.deepEqual((await definition(page)).filter, Object.fromEntries([test]));
}

async function run(name) {
  const browser = await browsers[name].launch(name === "chromium" ? { executablePath: process.env.CHROMIUM_PATH } : {});
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    const wrong = [];
    page.on("pageerror", (error) => wrong.push(error.message));
    await page.goto(`${base}/equipe/login`);
    await page.fill("#login", "admin");
    await page.fill("#password", password);
    await page.click("form.login button[type=submit]");
    await page.waitForURL(`${base}/equipe`);
    await statement(name, page);
    await asking(name, page);
    await sql(name, page);
    page.once("dialog", (dialog) => dialog.accept());
    await library(name, page);
    await circulation(name, page);
    return wrong;
  } finally {
    await browser.close();
  }
}

try {
  for (const name of names.length > 0 ? names : ["chromium"]) {
    assert.deepEqual(await run(name), [], name);
    console.log(`${name}: a query in SQL runs and opens as blocks, the library changes in place, and the form of circulation works by keyboard`);
  }
} finally {
  server.kill();
  rmSync(dir, { recursive: true, force: true });
}
