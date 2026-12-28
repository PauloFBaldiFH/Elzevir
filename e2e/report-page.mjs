// SPDX-License-Identifier: GPL-3.0-or-later
// The page of the block editor (docs/specs/operations/reports.md, "Page of the block editor"):
// a report is built with keys on the page itself, saved, run, opened again, and changed, and
// what is not finished or is behind another revision is not saved and not lost. What is missing
// is said on its block, and the blocks run beside themselves without being saved. A report of the
// form editor opens as blocks, and runs with scripts off. A number of a report opens its rows,
// and what a report lists goes to the tools that work on many Items, patrons, and records. The
// manager's page shows what reports come to, and has one pinned and taken off.
//
//   npm run report-page -- ../target/debug/elzevir chromium firefox
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve as resolvePath } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium, firefox } from "playwright";
import { find, press, put, reach } from "./block-keys.mjs";

const [, , given, ...names] = process.argv;
const binary = resolvePath(given ?? "../target/debug/elzevir");
const browsers = { chromium, firefox };
const password = "synthetic-e2e-password";

const dir = mkdtempSync(join(tmpdir(), "elzevir-report-page-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing", "--circulation", "--patrons", "--report-studio"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`INSERT INTO branches (id, name) VALUES (71, 'East');
  INSERT INTO circulation_policies (id, name) VALUES (71, 'Shelf');
  INSERT INTO works (id, title) VALUES (71, 'Tales');
  INSERT INTO instances (id, work_id, title) VALUES (71, 71, 'Tales');
  INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
    VALUES (1, 71, 'E-1', 71, 71, 71), (2, 71, 'E-2', 71, 71, 71), (3, 71, 'E-3', 71, 71, 71);`);
// One report for each browser as the form editor saved it, asking for one number.
const OLD = 900;
const author = db.prepare("SELECT id FROM staff_accounts WHERE login = 'admin'").get().id;
Object.keys(browsers).forEach((name, place) => {
  db.prepare("INSERT INTO report_definitions (id, owner, name, revision) VALUES (?, ?, ?, 1)").run(OLD + place, author, `Old in ${name}`);
  db.prepare("INSERT INTO report_revisions (report_id, revision, mode, body) VALUES (?, 1, 'blocks', ?)").run(
    OLD + place,
    JSON.stringify({ version: 1, columns: ["item_id"], filter: { equal: "item_id" } }),
  );
});
db.exec(`INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
  INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
    VALUES (1, 'P-1', 'Fictional', 'Ada', 71, 71, '2024-01-01', '2090-01-01'),
           (2, 'P-2', 'Fictional', 'Bia', 71, 71, '2024-01-01', '2090-01-01');
  INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (${author}, 71);
  INSERT INTO report_definitions (id, owner, name, revision) VALUES (${OLD + 22}, ${author}, 'Readers', 1);`);
db.prepare("INSERT INTO report_revisions (report_id, revision, mode, body) VALUES (?, 1, 'blocks', ?)").run(
  OLD + 22,
  JSON.stringify({ version: 2, entity: "patron", show: { rows: { columns: [{ field: "name" }] } } }),
);
db.prepare("INSERT INTO report_definitions (id, owner, name, revision) VALUES (?, ?, 'Titles', 1)").run(OLD + 23, author);
db.prepare("INSERT INTO report_revisions (report_id, revision, mode, body) VALUES (?, 1, 'blocks', ?)").run(
  OLD + 23,
  JSON.stringify({ version: 2, entity: "instance", show: { rows: { columns: [{ field: "title" }] } } }),
);
// Two charts of the same prices, one of them of an Item with none.
["bars", "lines"].forEach((draw, place) => {
  const summary = { groups: [{ field: "barcode" }], measures: [{ of: { greatest: "price" } }], chart: { draw, measure: 1 } };
  db.prepare("INSERT INTO report_definitions (id, owner, name, revision) VALUES (?, ?, ?, 1)").run(OLD + 10 + place, author, `Prices as ${draw}`);
  db.prepare("INSERT INTO report_revisions (report_id, revision, mode, body) VALUES (?, 1, 'blocks', ?)").run(
    OLD + 10 + place,
    JSON.stringify({ version: 2, entity: "item", show: { summary } }),
  );
});
db.prepare("INSERT INTO report_definitions (id, owner, name, revision) VALUES (?, NULL, 'Copies by branch', 1)").run(OLD + 20);
db.prepare("INSERT INTO report_revisions (report_id, revision, mode, body) VALUES (?, 1, 'blocks', ?)").run(
  OLD + 20,
  JSON.stringify({
    version: 2,
    entity: "item",
    show: { summary: { groups: [{ field: "home_branch.name" }], measures: [{ of: { count: "id" }, title: "Copies" }] } },
  }),
);
db.prepare("INSERT INTO report_definitions (id, owner, name, revision) VALUES (?, ?, 'Every copy', 1)").run(OLD + 21, author);
db.prepare("INSERT INTO report_revisions (report_id, revision, mode, body) VALUES (?, 1, 'blocks', ?)").run(
  OLD + 21,
  JSON.stringify({ version: 2, entity: "item", show: { rows: { columns: [{ field: "barcode" }], order: [{ by: "barcode", descending: true }] } } }),
);
db.exec("UPDATE items SET price_cents = 1000 * (2 * id - 1) WHERE id < 3");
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

/** The definition the last form carried, as the server gives it back. */
const carried = (page) => page.evaluate(() => JSON.parse(document.querySelector("[name=definition]").value));
const ready = (page) => page.locator("#report-editor [data-does=undo]:enabled").waitFor();
/** The warning of each block, and the lines of the list that lead to them. */
const missing = (page) =>
  page.evaluate(() => {
    const [workspace] = window.Blockly.common.getAllWorkspaces().filter((one) => one.rendered && !one.isFlyout);
    const warned = workspace.getAllBlocks(true).map((block) => block.getIcon("warning")?.getText()).filter(Boolean);
    return { warned, listed: [...document.querySelectorAll("#report-gaps:not([hidden]) li")].map((line) => line.textContent) };
  });
const NONE = { warned: [], listed: [] };
const inBoard = (page) => page.evaluate(() => document.getElementById("report-board").contains(document.activeElement));

/** The manager's page: reached and used with keys, it opens a report, and one is pinned and taken off. */
async function panel(name, page) {
  await page.goto(`${base}/equipe/relatorios`);
  await page.locator("main").getByRole("link", { name: "Library numbers" }).press("Enter");
  await page.waitForURL(/\/relatorios\/painel$/);
  const card = (title) => page.getByRole("listitem", { name: title, exact: true });
  const number = (title) => card(title).locator("dd").allTextContents();
  assert.deepEqual(await number("Items in the collection"), ["3"], name);
  assert.deepEqual(await number("Registered patrons"), ["2"], name);
  const choice = page.getByLabel("Report", { exact: true });
  await choice.focus();
  await page.keyboard.type("Copies");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await page.waitForURL(/\?pinned=/);
  // The browser gives the focus a page starts with at its first paint, which can be after its load.
  const focuses = (wanted) => page.waitForFunction((text) => document.activeElement.textContent === text, wanted);
  await focuses("“Copies by branch” is on this page now.");
  assert.deepEqual(await number("Copies by branch"), ["1"], name);
  await card("Copies by branch").getByRole("button", { name: "Open the report" }).press("Enter");
  await page.waitForURL(/\/estudio\/lista$/);
  assert.equal(await page.locator("h1").textContent(), "Copies by branch");
  await page.getByText("1 line in the whole report").waitFor();
  await page.goBack();
  // It fits a narrow window, which is also a page at 400%.
  const size = page.viewportSize();
  await page.setViewportSize({ width: 320, height: 640 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name}: the page scrolls sideways`);
  await page.setViewportSize(size);
  await page.getByRole("button", { name: "Remove from this page" }).press("Enter");
  await page.waitForURL(/\?removed=true$/);
  await focuses("The report left this page. It is still among the reports of the institution.");
  assert.equal(await card("Copies by branch").count(), 0);
}

/** A report of the form editor opens as blocks, is saved as such, and runs with scripts off. */
async function old(name, page, browser) {
  const own = `${base}/equipe/relatorios/estudio/${OLD + Object.keys(browsers).indexOf(name)}`;
  await page.goto(`${own}/montar`);
  await ready(page);
  const converted = await carried(page);
  assert.equal(converted.version, 2);
  assert.equal(converted.questions.length, 1);
  await page.getByRole("button", { name: "Save privately" }).click();
  await page.waitForURL(`${own}/montar?saved=true`);
  await ready(page);
  assert.equal(await page.locator("#report-said").textContent(), "Saved as revision 2.");
  assert.deepEqual(await carried(page), converted);

  const plain = await browser.newContext({ javaScriptEnabled: false, locale: "en-US", storageState: await page.context().storageState() });
  try {
    const still = await plain.newPage();
    still.setDefaultTimeout(10_000);
    await still.goto(`${base}/equipe/relatorios/estudio`);
    await still.getByRole("link", { name: `Old in ${name}`, exact: true }).click();
    await still.waitForURL(`${own}/rodar`);
    await still.locator("main input[name^='q.']").fill("2");
    await still.locator("main").getByRole("button", { name: "Run report" }).click();
    await still.getByText("1 line in the whole report").waitFor();
    assert.deepEqual(await still.locator("main td").allTextContents(), ["2"]);
    await still.goto(`${own}/montar`);
    assert.match(await still.locator("noscript").innerText(), /needs JavaScript/);
  } finally {
    await plain.close();
  }
}

/** A chart is drawn under the policy of the page, to scale, and within a narrow screen. */
async function charts(name, page) {
  const own = `${base}/equipe/relatorios/estudio/${OLD + 10}`;
  const ran = async (address) => {
    await page.goto(`${address}/rodar`);
    await page.locator("main").getByRole("button", { name: "Run report" }).click();
  };
  await ran(own);
  const chart = page.getByRole("img", { name: "Price: greatest, for each Barcode The table below has the same numbers." });
  await chart.waitFor();
  const widths = () => chart.locator("rect").evaluateAll((bars) => bars.map((bar) => bar.getBoundingClientRect().width));
  const [least, greatest, none] = await widths();
  assert.ok(least > 0 && Math.abs(greatest - 3 * least) < 1 && none === 0, `${name}: ${least} ${greatest} ${none}`);
  const wide = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 800 });
  const over = () => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  assert.equal(await over(), 0, name);
  await ran(own.replace(/\d+$/, (id) => Number(id) + 1));
  await page.getByRole("img", { name: /^Price: greatest/ }).waitFor();
  assert.equal(await page.locator("figure circle").count(), 2, name);
  assert.equal(await over(), 0, name);
  await page.setViewportSize(wide);
}

/** A number opens the rows it is made of in another tab, from a saved report and beside the
 * blocks, and the rows open as blocks of their own. */
async function numbers(name, page) {
  const rows = async (from) => {
    const [tab] = await Promise.all([page.context().waitForEvent("page"), from.focus().then(() => page.keyboard.press("Enter"))]);
    await tab.getByText(/in the whole report/).waitFor();
    return tab;
  };
  const list = (tab) => tab.locator("tbody tr td:first-child").allTextContents();
  const own = `${base}/equipe/relatorios/estudio/${OLD + 20}`;
  await page.goto(`${own}/rodar`);
  await page.locator("main").getByRole("button", { name: "Run report" }).click();
  const saved = await rows(page.locator("tbody").getByRole("button", { name: "3", exact: true }));
  assert.deepEqual(await list(saved), ["E-1", "E-2", "E-3"], name);
  assert.equal(await saved.locator("#report-about").textContent(), "Home branch · Name: East · Copies", name);
  await saved.getByRole("button", { name: "Open these rows in the blocks" }).click();
  await ready(saved);
  assert.equal((await carried(saved)).show.rows.columns[0].field, "barcode", name);
  await saved.close();

  await page.goto(`${own}/montar`);
  await ready(page);
  await page.getByRole("button", { name: "Run report" }).click();
  const beside = await rows(page.locator("#report-try tbody").getByRole("button", { name: "3", exact: true }));
  assert.deepEqual(await list(beside), ["E-1", "E-2", "E-3"], name);
  await beside.close();
  // The blocks and their result are as they were.
  assert.equal(await page.locator("#report-try tbody tr").count(), 1, name);
}

/** The whole of a report goes to the tools that work on many Items, from a saved report and from
 * the blocks, with the keyboard. */
async function sends(name, page) {
  const press = async (from, ready = "3 Items of the report are ready to go.") => {
    const [tab] = await Promise.all([page.context().waitForEvent("page"), from.focus().then(() => page.keyboard.press("Enter"))]);
    await tab.getByRole("status").getByText(ready).waitFor();
    // The focus is on the only button, a moment after its text shows.
    await tab.waitForFunction(() => document.activeElement?.matches("#report-sent ~ form button"));
    await tab.keyboard.press("Enter");
    return tab;
  };
  const own = `${base}/equipe/relatorios/estudio/${OLD + 21}`;
  await page.goto(`${own}/rodar`);
  await page.locator("main").getByRole("button", { name: "Run report" }).click();
  await page.locator("main").getByText("Send the whole result to a tool").click();
  const batch = await press(page.getByRole("button", { name: "Change or delete in batch" }));
  await batch.locator("#item-batch-change").waitFor();
  assert.deepEqual(await batch.locator("tbody th").allTextContents(), ["E-3", "E-2", "E-1"], name);
  await batch.close();

  await page.goto(`${own}/montar`);
  await ready(page);
  await page.getByRole("button", { name: "Run report" }).click();
  await page.locator("#report-try").getByText("Send the whole result to a tool").click();
  const labels = await press(page.locator("#report-try").getByRole("button", { name: "Add to a label batch" }));
  await labels.waitForURL(/etiquetas\/lotes\/adicionar/);
  assert.deepEqual(await labels.locator("main input[name=item]").evaluateAll((all) => all.map((one) => one.value)), ["3", "2", "1"], name);
  await labels.close();
  assert.equal(await page.locator("#report-try tbody tr").count(), 3, name);

  // Records go to the batch that changes them, and go along from step to step.
  await page.goto(`${base}/equipe/relatorios/estudio/${OLD + 23}/rodar`);
  await page.locator("main").getByRole("button", { name: "Run report" }).click();
  await page.locator("main").getByText("Send the whole result to a tool").click();
  const records = await press(page.getByRole("button", { name: "Change records in batch" }), "1 record of the report is ready to go.");
  await records.getByText("1 Instance").first().waitFor();
  await records.getByLabel("Property to change").selectOption("instance.title");
  await records.locator("form.record-batch-what button").focus();
  await records.keyboard.press("Enter");
  await records.locator("#batch-find").fill("Tales");
  await records.locator("#batch-with").fill("Stories");
  // The page takes Enter once its script runs.
  await records.locator("form.record-batch-values button[type=submit]:enabled").waitFor();
  await records.keyboard.press("Enter");
  await records.getByRole("button", { name: "Change 1 record" }).waitFor();
  await records.close();

  // Records go to their deletion, which shows a preview and goes no further without an answer.
  const going = await press(page.getByRole("button", { name: "Delete records in batch" }), "1 record of the report is ready to go.");
  await going.getByRole("button", { name: "Delete 1 record" }).waitFor();
  assert.equal(await going.evaluate(() => document.activeElement.name), "emptied");
  await going.keyboard.press("Enter");
  assert.equal(await going.locator("[name=emptied]:checked").count(), 0);
  await going.getByRole("heading", { name: "Delete the records of the report" }).waitFor();
  await going.close();

  // Titles go to a list of the library, made on the way.
  const listed = await press(page.getByRole("button", { name: "Add to a library list" }), "1 record of the report is ready to go.");
  await listed.getByText("1 title", { exact: true }).waitFor();
  await listed.getByLabel("Name", { exact: true }).fill(`From a report ${Date.now()}`);
  await listed.keyboard.press("Enter");
  await listed.getByText("The list was saved.").waitFor();
  await listed.close();

  // Patrons go to the batch that changes them, which opens with them chosen.
  await page.goto(`${base}/equipe/relatorios/estudio/${OLD + 22}/rodar`);
  await page.locator("main").getByRole("button", { name: "Run report" }).click();
  await page.locator("main").getByText("Send the whole result to a tool").click();
  const patrons = await press(page.getByRole("button", { name: "Change patrons in batch" }), "2 patrons of the report are ready to go.");
  const chosen = patrons.getByRole("radio", { name: "2 patrons sent by another page" });
  await chosen.waitFor();
  assert.ok(await chosen.isChecked(), name);
  await patrons.getByLabel("New end", { exact: false }).first().fill("2091-01-01");
  await patrons.keyboard.press("Enter");
  await patrons.getByRole("button", { name: "Change 2 patrons" }).waitFor();
  assert.ok(await chosen.isChecked(), name);
  await patrons.close();
}

async function run(name) {
  const browser = await browsers[name].launch(name === "chromium" ? { executablePath: process.env.CHROMIUM_PATH } : {});
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    const wrong = [];
    await context.addInitScript(() => {
      document.addEventListener("securitypolicyviolation", (event) => console.error(`the policy refused ${event.violatedDirective} ${event.sample}`));
    });
    context.on("page", (page) => {
      page.setDefaultTimeout(10_000);
      page.on("pageerror", (error) => wrong.push(error.message));
      // The browser itself notes an answer such as 409, which is expected below.
      const expected = /the server responded with a status of 409/;
      page.on("console", (message) => message.type() === "error" && !expected.test(message.text()) && wrong.push(message.text()));
    });
    const page = await context.newPage();
    await page.goto(`${base}/equipe/login`);
    await page.fill("#login", "admin");
    await page.fill("#password", password);
    await page.click("form.login button[type=submit]");
    await page.waitForURL(`${base}/equipe`);

    await page.goto(`${base}/equipe/relatorios/estudio`);
    await page.getByRole("link", { name: "Report from blocks" }).click();
    await ready(page);
    const title = `Titles in ${name}`;
    assert.equal(await page.evaluate(() => document.activeElement.id), "report-name", name);
    await page.keyboard.type(title);

    // An empty board is not a report. The list says so and leads to where it is built.
    await press(page, "Enter");
    assert.deepEqual(await missing(page), { warned: [], listed: ["The report has no block yet. Start with the one that lists or the one that sums up."] });
    await press(page, "Enter");
    assert.ok(await inBoard(page), name);

    // The first block of the first group lists the Items, and shows nothing of them yet.
    await press(page, "t", "Home", "ArrowRight", "Enter", "Enter");
    await page.getByRole("button", { name: "Save privately" }).click();
    const column = "Add at least one column under “showing”.";
    assert.deepEqual(await missing(page), { warned: [column], listed: [`${column} In “List each Item”.`] }, name);
    assert.ok(page.url().endsWith("/estudio/montar"), page.url());
    await press(page, "Enter");
    assert.ok(await inBoard(page), name);

    await reach(page, "ArrowDown", "stack COLUMNS");
    await put(page, "What it shows", "column");
    // What was missing is there, and what the new block misses takes its place.
    // The library waits a moment to change the warnings of blocks that were just moved.
    await page.waitForTimeout(200);
    assert.deepEqual((await missing(page)).warned, ["Choose a field."], name);
    await find(page, "FIELD0", "barcode", "Barcode");
    await page.waitForFunction(() => document.getElementById("report-gaps").hidden);
    assert.deepEqual(await missing(page), NONE, name);
    assert.equal(await page.locator("#report-said").textContent(), "Every place is filled now.");

    // It runs beside the blocks without being saved.
    const shown = page.locator("#report-try [role=status]");
    await page.getByRole("button", { name: "Run report" }).click();
    await shown.waitFor();
    assert.match(await shown.textContent(), /^3 lines/);
    assert.ok(await shown.evaluate((line) => line === document.activeElement), name);
    const cells = () => page.locator("#report-try td").allTextContents();
    assert.deepEqual(await cells(), ["E-1", "E-2", "E-3"]);
    const heading = page.locator("#report-try th button");
    await heading.click();
    await page.waitForFunction(() => document.querySelector("#report-try th[aria-sort=ascending]"));
    await heading.click();
    await page.waitForFunction(() => document.querySelector("#report-try th[aria-sort=descending]"));
    assert.deepEqual(await cells(), ["E-3", "E-2", "E-1"]);
    assert.ok(page.url().endsWith("/estudio/montar"), page.url());

    // Leaving would lose the blocks, so it asks.
    let asked = 0;
    const stay = (dialog) => {
      asked += 1;
      return dialog.dismiss();
    };
    page.on("dialog", stay);
    await page.locator(".report-studio nav a").first().click();
    await page.waitForFunction(() => document.readyState === "complete");
    assert.equal(asked, 1, name);
    assert.ok(page.url().endsWith("/estudio/montar"), page.url());
    const barcodes = { version: 2, entity: "item", show: { rows: { columns: [{ field: "barcode" }] } } };
    await page.getByRole("button", { name: "Save privately" }).click();
    await page.waitForURL(/\/estudio\/\d+\/montar\?saved=true$/);
    await ready(page);
    assert.equal(await page.locator("#report-said").textContent(), "Saved as revision 1.");
    assert.deepEqual(await carried(page), barcodes, name);
    assert.ok(await inBoard(page), name);
    const own = page.url().replace("?saved=true", "");

    // It runs from its own page, which leads back to the blocks.
    await page.getByRole("link", { name: "Run report" }).click();
    await page.waitForURL(/\/rodar$/);
    assert.equal(await page.locator("h1").textContent(), title);
    await page.getByRole("link", { name: "Change the blocks" }).click();
    await page.waitForURL(own);
    await ready(page);

    // Another page of the same report, opened before it changes, is refused and keeps its blocks.
    const late = await context.newPage();
    await late.goto(own);
    await ready(late);
    await reach(page, "ArrowDown", "block column");
    await find(page, "FIELD0", "policy", "Circulation policy");
    const unsaved = () => page.locator("#report-editor").getAttribute("data-unsaved");
    await page.waitForFunction(() => document.getElementById("report-editor").dataset.unsaved === "true");
    await page.getByRole("button", { name: "Undo" }).click();
    await page.waitForFunction(() => document.getElementById("report-editor").dataset.unsaved === "false");
    // There is nothing before the report as it was opened.
    await page.getByRole("button", { name: "Undo" }).click();
    await page.getByRole("button", { name: "Redo" }).click();
    await page.waitForFunction(() => document.getElementById("report-editor").dataset.unsaved === "true");
    assert.equal(await unsaved(), "true");
    await page.getByRole("button", { name: "Save privately" }).click();
    await page.waitForURL(`${own}?saved=true`);
    await ready(page);
    assert.equal(await page.locator("#report-said").textContent(), "Saved as revision 2.");
    assert.equal((await carried(page)).show.rows.columns[0].field, "policy");

    await late.fill("#report-name", `${title}, late`);
    await late.getByRole("button", { name: "Save privately" }).click();
    const refusal = late.getByRole("alert");
    assert.match(await refusal.textContent(), /^Not saved: revision 2 was saved after/);
    await ready(late);
    assert.ok(await refusal.evaluate((said) => said === document.activeElement), name);
    assert.deepEqual(await carried(late), barcodes, name);
    assert.equal(await late.inputValue("#report-name"), `${title}, late`);
    assert.equal(await late.getByRole("link", { name: "See revision 2 in another tab" }).getAttribute("target"), "_blank");
    await late.getByRole("button", { name: "Save mine over it" }).click();
    await late.waitForURL(`${own}?saved=true`);
    await ready(late);
    assert.equal(await late.locator("#report-said").textContent(), "Saved as revision 3.");
    assert.deepEqual(await carried(late), barcodes, name);

    // A question is answered beside the blocks, and its answer stays for the next run.
    const asking = { ...barcodes, questions: [{ name: "code", title: "Which one" }], filter: { where: { field: "barcode", is: { equal: { question: "code" } } } } };
    await late.close();
    await page.goto(`${base}/equipe/relatorios/estudio/montar`);
    await ready(page);
    const made = await page.evaluate(async ([definition, name]) => {
      const body = new URLSearchParams(new FormData(document.getElementById("report-editor")));
      body.set("name", name);
      body.set("definition", JSON.stringify(definition));
      return (await fetch(location.href, { method: "POST", body })).url;
    }, [asking, `Asks in ${name}`]);
    await page.goto(made);
    await ready(page);
    await page.getByRole("button", { name: "Run report" }).click();
    const answer = page.locator("#report-try").getByLabel("Which one");
    await answer.waitFor();
    assert.ok(await answer.evaluate((field) => field === document.activeElement), name);
    await page.keyboard.type("E-2");
    await page.keyboard.press("Enter");
    await shown.waitFor();
    assert.deepEqual(await cells(), ["E-2"]);
    await page.locator(".report-editor-head").getByRole("button", { name: "Run report" }).click();
    await page.waitForFunction(() => !document.getElementById("report-try").hasAttribute("aria-busy"));
    assert.deepEqual(await cells(), ["E-2"]);
    assert.equal(await answer.inputValue(), "E-2");

    await charts(name, page);
    await numbers(name, page);
    await sends(name, page);
    await panel(name, page);
    await old(name, page, browser);
    await context.close();
    return wrong;
  } finally {
    await browser.close();
  }
}

try {
  for (const name of names.length > 0 ? names : ["chromium"]) {
    assert.deepEqual(await run(name), [], name);
    console.log(`${name}: a report is built, saved, run, and changed on its page, and an old one opens as blocks and runs without scripts`);
  }
} finally {
  server.kill();
  rmSync(dir, { recursive: true, force: true });
}
