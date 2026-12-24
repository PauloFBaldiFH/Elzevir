// SPDX-License-Identifier: GPL-3.0-or-later
// Three reports of the acceptance corpus built, run, and saved with key presses alone
// (docs/specs/operations/report-acceptance-corpus.md, C-05, C-21, and C-24), from the page of
// the Studio on. Nothing here clicks, and nothing puts the focus anywhere: the script reads the
// page only to know where the keys took it, and what came of them.
//
//   npm run report-keys -- ../target/debug/elzevir chromium firefox
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve as resolvePath } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium, firefox } from "playwright";
import { find, focused, press, put, reach } from "./block-keys.mjs";

const [, , given, ...names] = process.argv;
const binary = resolvePath(given ?? "../target/debug/elzevir");
const browsers = { chromium, firefox };
const password = "synthetic-e2e-password";

const dir = mkdtempSync(join(tmpdir(), "elzevir-report-keys-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--patrons", "--report-studio"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const db = new DatabaseSync(join(dir, "elzevir.db"));
// Four Items on the shelf in this order; three loans, two of them overdue.
db.exec(`INSERT INTO branches (id, name) VALUES (71, 'East');
  INSERT INTO circulation_policies (id, name) VALUES (71, 'Shelf');
  INSERT INTO works (id, title) VALUES (71, 'Tales'), (72, 'Rivers'), (73, 'Songs');
  INSERT INTO instances (id, work_id, title, publisher) VALUES
    (71, 71, 'Tales', 'Harbor'), (72, 72, 'Rivers', 'Harbor'), (73, 73, 'Songs', 'Meadow'), (74, 73, 'Songs again', NULL),
    (75, 71, 'Tales, second edition', 'Harbor');
  INSERT INTO items (id, instance_id, barcode, call_number, home_branch, holding_branch, policy_id) VALUES
    (1, 71, 'E-1', '869 A', 71, 71, 71), (2, 72, 'E-2', '870 B', 71, 71, 71),
    (3, 73, 'E-3', '899 C', 71, 71, 71), (4, 74, 'E-4', '910 D', 71, 71, 71);
  INSERT INTO report_branch_grants (staff_id, branch_id) SELECT id, 71 FROM staff_accounts;
  INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
  INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
    VALUES (71, 'P71', 'Fictional', 71, 71, '2024-01-01', '2030-01-01');
  INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
    (1, 71, 71, '2026-03-02T09:00:00-03:00[America/Sao_Paulo]', '2026-03-16T23:59:00-03:00[America/Sao_Paulo]', 0),
    (2, 71, 71, '2026-02-02T09:00:00-03:00[America/Sao_Paulo]', '2026-02-16T23:59:00-03:00[America/Sao_Paulo]', 0),
    (3, 71, 71, '2026-03-02T09:00:00-03:00[America/Sao_Paulo]', '2999-03-16T23:59:00-03:00[America/Sao_Paulo]', 0);`);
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

const definition = (page) => page.evaluate(() => JSON.parse(document.querySelector("[name=definition]").value));
const cells = (page) =>
  page.evaluate(() => [...document.querySelectorAll("#report-try tbody tr")].map((line) => [...line.cells].map((cell) => cell.textContent.trim())));

/** Presses Tab, or Shift+Tab, until the element that has the focus is this one. */
async function tab(page, there, key = "Tab") {
  for (let steps = 0; steps < 60; steps += 1) {
    if (await page.evaluate((selector) => document.activeElement.matches(selector), there)) return;
    await page.keyboard.press(key);
  }
  assert.fail(`${key} never reached ${there}`);
}

/** Writes in a field of a block. */
async function write(page, field, text) {
  if ((await focused(page)) !== `field ${field}`) await reach(page, "ArrowRight", `field ${field}`);
  await press(page, "Enter");
  await page.keyboard.type(text);
  await press(page, "Enter");
}

/** Takes an offer of a short list, by its text. */
async function pick(page, field, text) {
  if ((await focused(page)) !== `field ${field}`) await reach(page, "ArrowRight", `field ${field}`);
  await press(page, "Enter");
  for (let steps = 0; steps < 10; steps += 1) {
    const at = await page.evaluate(() => document.querySelector(".blocklyMenuItemHighlight")?.textContent.trim());
    if (at === text) {
      await press(page, "Enter");
      return;
    }
    await press(page, "ArrowDown");
  }
  assert.fail(`${field} does not offer ${text}`);
}

/** A new report, named, with its first block, from the page of the Studio. */
async function begin(page, name, block) {
  await page.goto(`${base}/equipe/relatorios/estudio`);
  await tab(page, "main a[href$='/estudio/montar']");
  await page.keyboard.press("Enter");
  await page.locator("#report-editor [data-does=undo]:enabled").waitFor();
  await tab(page, "#report-name");
  await page.keyboard.type(name);
  for (let steps = 0; !(await page.evaluate(() => document.getElementById("report-board").contains(document.activeElement))); steps += 1) {
    assert.ok(steps < 12, "Tab never reached the board");
    await page.keyboard.press("Tab");
  }
  await put(page, "Report", block);
}

/** Runs the blocks from the button of the page, answering what they ask. */
async function runs(page, answers = []) {
  await tab(page, "[data-does=run]", "Shift+Tab");
  await page.keyboard.press("Enter");
  if (answers.length > 0) {
    await page.locator("#report-try .report-questions").waitFor();
    for (const answer of answers) {
      await page.keyboard.type(answer);
      if (answer !== answers.at(-1)) await page.keyboard.press("Tab");
    }
    await page.keyboard.press("Enter");
  }
  await page.locator("#report-try [role=status]").waitFor();
  return cells(page);
}

/** Saves it, and gives back the definition the library kept. */
async function saves(page) {
  await tab(page, ".report-editor-head button:not([type])", "Shift+Tab");
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/montar\?saved=true$/);
  await page.locator("#report-editor [data-does=undo]:enabled").waitFor();
  return definition(page);
}

const columns = (...fields) => fields.map((field) => ({ field }));

/** C-21: the Items in a range of call numbers, in the order of the shelf. */
async function shelf(page, name) {
  await begin(page, `C-21 in ${name}`, "rows");
  await reach(page, "ArrowDown", "stack QUESTIONS");
  for (const title of ["From", "To"]) {
    await put(page, "Values and questions", "question");
    await write(page, "TITLE", title);
    await reach(page, "ArrowLeft", "block question");
  }
  await reach(page, "ArrowDown", "stack COLUMNS");
  for (const [typed, taken] of [
    ["call", "Call number"],
    ["instance title", "Instance · Title"],
    ["main entry heading", "Instance · Work · Main entry · Heading"],
    ["barcode", "Barcode"],
  ]) {
    await put(page, "What it shows", "column");
    await find(page, "FIELD0", typed, taken);
    await reach(page, "ArrowLeft", "block column");
  }
  await reach(page, "ArrowDown", "stack WHERE");
  for (const [test, taken, question] of [["at least", "is or comes after", "From"], ["at most", "is or comes before", "To"]]) {
    await put(page, "Conditions", "test");
    await find(page, "FIELD0", "call", "Call number");
    await reach(page, "ArrowRight", "field TEST");
    await find(page, "TEST", taken, taken);
    await reach(page, "ArrowRight", "block text");
    await put(page, "Values and questions", "answer");
    await pick(page, "QUESTION", question);
    await reach(page, "ArrowLeft", "block test");
  }
  await reach(page, "ArrowDown", "stack ORDER");
  await put(page, "What it shows", "order");
  await find(page, "FIELD0", "call", "Call number");

  assert.deepEqual(await runs(page, ["870", "900"]), [
    ["870 B", "Rivers", "", "E-2"],
    ["899 C", "Songs", "", "E-3"],
  ]);
  const range = (test, question) => ({ where: { field: "call_number", is: { [test]: { question } } } });
  assert.deepEqual(await saves(page), {
    version: 2,
    entity: "item",
    questions: [{ name: "question_1", title: "From" }, { name: "question_2", title: "To" }],
    show: {
      rows: { columns: columns("call_number", "instance.title", "instance.work.primary_agent.heading", "barcode"), order: [{ by: "call_number" }] },
    },
    filter: { all: [range("at_least", "question_1"), range("at_most", "question_2")] },
  });
}

/** C-24: the 50 publishers with the most titles. */
async function publishers(page, name) {
  await begin(page, `C-24 in ${name}`, "summary");
  await find(page, "ENTITY", "instance", "Instance");
  await reach(page, "ArrowDown", "stack GROUPS");
  await put(page, "What it shows", "column");
  await find(page, "FIELD0", "publisher", "Publisher");
  await reach(page, "ArrowDown", "stack MEASURES");
  await put(page, "What it shows", "measure");
  await pick(page, "MEASURE", "how many different");
  await find(page, "FIELD0", "work id", "Work · Work ID");
  await reach(page, "ArrowDown", "stack WHERE");
  await put(page, "Conditions", "test");
  await find(page, "FIELD0", "publisher", "Publisher");
  await reach(page, "ArrowRight", "field TEST");
  await find(page, "TEST", "has a value", "has a value");
  await reach(page, "ArrowDown", "stack ORDER");
  await put(page, "What it shows", "order");
  await pick(page, "FIELD0", "how many different: Work · Work ID");
  await pick(page, "DIRECTION", "in descending order");
  // The limit is on the line of the totals.
  await reach(page, "ArrowDown", "field TOTALS");
  await reach(page, "ArrowRight", "field LIMIT");
  await write(page, "LIMIT", "50");

  // Two editions of one Work are one title.
  assert.deepEqual(await runs(page), [["Harbor", "2"], ["Meadow", "1"]]);
  const titles = { distinct: "work.id" };
  assert.deepEqual(await saves(page), {
    version: 2,
    entity: "instance",
    show: { summary: { groups: columns("publisher"), measures: [{ of: titles }], order: [{ by: { measure: titles }, descending: true }] } },
    filter: { where: { field: "publisher", is: "present" } },
    limit: 50,
  });
}

/** C-05: the loans overdue today with who has them, longest overdue first. */
async function overdue(page, name) {
  await begin(page, `C-05 in ${name}`, "rows");
  await find(page, "ENTITY", "loan", "Loan");
  await reach(page, "ArrowDown", "stack COLUMNS");
  for (const [typed, taken] of [
    ["patron surname", "Patron · Name (surname, preferred or first name)"],
    ["instance title", "Item · Instance · Title"],
    ["item barcode", "Item · Barcode"],
    ["due on", "Due on"],
    ["days overdue", "Days overdue"],
  ]) {
    await put(page, "What it shows", "column");
    await find(page, "FIELD0", typed, taken);
    await reach(page, "ArrowLeft", "block column");
  }
  await reach(page, "ArrowDown", "stack WHERE");
  await put(page, "Conditions", "test");
  await find(page, "FIELD0", "still on loan", "Still on loan");
  await reach(page, "ArrowLeft", "block test");
  await put(page, "Conditions", "test");
  await find(page, "FIELD0", "due on", "Due on");
  await reach(page, "ArrowRight", "field TEST");
  await pick(page, "TEST", "is before");
  await reach(page, "ArrowRight", "block day");
  await put(page, "Values and questions", "today");
  await reach(page, "ArrowDown", "stack ORDER");
  await put(page, "What it shows", "order");
  await find(page, "FIELD0", "days overdue", "Days overdue");
  await pick(page, "DIRECTION", "in descending order");

  const lines = await runs(page);
  assert.deepEqual(lines.map((line) => line.slice(0, -1)), [
    ["Fictional", "Rivers", "E-2", "2026-02-16"],
    ["Fictional", "Tales", "E-1", "2026-03-16"],
  ]);
  // How many days depends on the day this runs; between the two there are always 28.
  const [longest, other] = lines.map((line) => Number(line.at(-1)));
  assert.ok(other > 0);
  assert.equal(longest - other, 28);
  assert.deepEqual(await saves(page), {
    version: 2,
    entity: "loan",
    show: {
      rows: {
        columns: columns("patron.name", "item.instance.title", "item.barcode", "due_on", "days_overdue"),
        order: [{ by: "days_overdue", descending: true }],
      },
    },
    filter: { all: [{ where: { field: "open", is: "yes" } }, { where: { field: "due_on", is: { less: { today: 0 } } } }] },
  });
}

async function run(name) {
  const browser = await browsers[name].launch(name === "chromium" ? { executablePath: process.env.CHROMIUM_PATH } : {});
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    const wrong = [];
    page.on("pageerror", (error) => wrong.push(error.message));
    page.on("console", (message) => message.type() === "error" && wrong.push(message.text()));
    await page.goto(`${base}/equipe/login`);
    await tab(page, "#login");
    await page.keyboard.type("admin");
    await tab(page, "#password");
    await page.keyboard.type(password);
    await page.keyboard.press("Enter");
    await page.waitForURL(`${base}/equipe`);
    await shelf(page, name);
    await publishers(page, name);
    await overdue(page, name);
    return wrong;
  } finally {
    await browser.close();
  }
}

try {
  for (const name of names.length > 0 ? names : ["chromium"]) {
    assert.deepEqual(await run(name), [], name);
    console.log(`${name}: C-05, C-21, and C-24 are built, run, and saved with keys alone`);
  }
} finally {
  server.kill();
  rmSync(dir, { recursive: true, force: true });
}
