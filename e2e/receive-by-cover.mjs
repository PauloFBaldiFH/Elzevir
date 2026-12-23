// SPDX-License-Identifier: GPL-3.0-or-later
// Receiving serial issues by their covers (docs/specs/serials/receiving.md, items 35 to
// 42; evolution roadmap item W3-20). A simulated barcode reader, which types a code and
// presses Enter, reads ten covers in a row without the pointer: seven awaited issues in a
// burst, one out of order, one of a title with two subscriptions and one without its
// add-on. Every reading is one line, none is lost or joined to another, the focus stays in
// an empty field, a reading never confirms the choice left open by the one before, and the
// store has each issue received once. Then the same form with scripts off, one page per
// reading.
//
// Usage: node receive-by-cover.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node receive-by-cover.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const PAGE = "/equipe/periodicos/receber";
const TITLES = 12;

/** The seven digits of the ISSN of fictional title `number`. */
const seven = (number) => `20001${String(number).padStart(2, "0")}`;

function issn(number) {
  const digits = seven(number);
  const sum = [...digits].reduce((total, digit, at) => total + Number(digit) * (8 - at), 0);
  const check = (11 - (sum % 11)) % 11;
  return `${digits.slice(0, 4)}-${digits.slice(4)}${check === 10 ? "X" : check}`;
}

/** The code on the cover of title `number`, with the add-on of `month`, if any. */
function cover(number, month) {
  const body = `977${seven(number)}00`;
  const sum = [...body].reduce((total, digit, at) => total + Number(digit) * (at % 2 ? 3 : 1), 0);
  return `${body}${(10 - (sum % 10)) % 10}${month === undefined ? "" : String(month).padStart(2, "0")}`;
}

function marcRecord(number) {
  const fields = [
    ["001", `e2e-cover-${number}\x1e`],
    ["022", `  \x1fa${issn(number)}\x1e`],
    ["245", `10\x1faFictional magazine ${number}\x1e`],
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
const firstDay = (ago) => {
  const day = new Date(Date.UTC(now.getFullYear(), now.getMonth() - ago, 1));
  return { text: day.toISOString().slice(0, 10), month: day.getUTCMonth() + 1 };
};
const [current, old, next] = [firstDay(0), firstDay(2), firstDay(-1)];

/** Twelve titles, each with a monthly subscription that waits for this month's issue. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-by-cover-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const records = Array.from({ length: TITLES }, (_, at) => marcRecord(at + 1)).join("");
  writeFileSync(join(dir, "records.mrc"), records);
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Bairro')");
  const subscribe = db.prepare(
    `INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id, value_x, value_y,
                                value_z, inner_x, inner_y, inner_z, first_issue, start_date, length_unit, length)
     SELECT ?, id, ?, 7, 1, 11, 0, 0, 0, 0, 0, ?, ?, 'issues', 48 FROM instances
     WHERE title = 'Fictional magazine ' || ?`,
  );
  const issue = db.prepare(
    `INSERT INTO serial_issues (subscription_id, status, planned, published, value_x, value_y, value_z)
     VALUES (?, ?, ?, ?, ?, 0, 0)`,
  );
  const wait = (subscription, branch, title) => {
    const { changes } = subscribe.run(subscription, branch, old.text, old.text, String(title));
    assert.equal(Number(changes), 1, `the subscription of title ${title}`);
    issue.run(subscription, "missing", old.text, old.text, 9);
    issue.run(subscription, "expected", current.text, current.text, 11);
  };
  for (let title = 1; title <= TITLES; title++) wait(title, 1, title);
  // Title 9 goes to both branches.
  wait(90, 2, 9);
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

/** What a barcode reader does: the code, then Enter, with no pause for the screen. */
async function scan(page, code) {
  await page.keyboard.type(code, { delay: 2 });
  await page.keyboard.press("Enter");
}

/** Waits until `found` answers something, and returns it. */
async function until(page, found, what) {
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

/** The focus is in the field, and the field is empty. */
async function ready(page, where) {
  const focus = () =>
    page.evaluate(() => ({ id: document.activeElement?.id ?? "", value: document.activeElement?.value ?? null }));
  await until(page, async () => (await focus()).id === "cover-code", `the focus in the field (${where})`);
  assert.deepEqual(await focus(), { id: "cover-code", value: "" }, where);
}

/** The outcomes of the lines, the newest first. */
const outcomes = (page) =>
  page.locator("#cover-results li.cover-line").evaluateAll((lines) => lines.map((line) => line.dataset.outcome));

/** The issues in the library, as "subscription: number of the issue". */
function arrived(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db
    .prepare("SELECT subscription_id AS id, value_x AS number FROM serial_issues WHERE status = 'arrived' ORDER BY 1, 2")
    .all();
  db.close();
  return rows.map((row) => `${row.id}: ${row.number}`);
}

async function signIn(page, base) {
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  // The covers are found through the subscriptions' index, which follows the import.
  await until(
    page,
    async () => {
      await page.goto(`${base}/equipe/periodicos/assinaturas?busca=${issn(TITLES)}`);
      return (await page.locator("a", { hasText: `Fictional magazine ${TITLES}` }).count()) > 0;
    },
    "the subscriptions' index",
  );
}

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 390, height: 844 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await signIn(page, base);

  // From the hub, by keyboard: the action is a link of the Serials page.
  await page.goto(`${base}/equipe/modulo/periodicos`);
  const link = page.locator(`main a[href="${PAGE}"]`).first();
  await link.focus();
  await Promise.all([page.waitForURL(`**${PAGE}`), page.keyboard.press("Enter")]);
  await ready(page, `${name}: the page opens in the field`);

  // Covers 1 to 7, in a burst: each is read before the one before was answered.
  await page.route(`**${PAGE}`, async (route) => {
    if (route.request().method() === "POST") await new Promise((done) => setTimeout(done, 150));
    await route.continue();
  });
  for (let title = 1; title <= 7; title++) await scan(page, cover(title, current.month));
  await until(page, async () => (await outcomes(page)).length === 7, "seven lines");
  await page.unroute(`**${PAGE}`);
  assert.deepEqual(await outcomes(page), Array(7).fill("done"), `${name}: the seven were received`);
  const first = await page.locator("#cover-results li.cover-line").allTextContents();
  assert.ok(first[0].includes("Fictional magazine 7") && first[6].includes("Fictional magazine 1"), `${name}: newest first`);
  await ready(page, `${name}: after the burst`);

  // Cover 8, out of order: the issue that was missing.
  await scan(page, cover(8, old.month));
  await until(page, async () => (await outcomes(page)).length === 8, "the line of cover 8");
  assert.equal((await outcomes(page))[0], "done", `${name}: the missing issue`);

  // Cover 9, of a title with two subscriptions: the arrows choose, Enter receives. The
  // session is at Bairro, whose subscription comes first and chosen.
  await scan(page, cover(9, current.month));
  const choice = page.locator("#cover-choice");
  await choice.waitFor();
  assert.equal((await outcomes(page))[0], "asking", `${name}: two subscriptions ask`);
  await ready(page, `${name}: the choice leaves the focus in the field`);
  const picked = () => choice.locator("label:has(input:checked)").textContent();
  assert.match(await picked(), /Bairro/, `${name}: the session's branch first`);
  await page.keyboard.press("ArrowDown");
  assert.match(await picked(), /Central/, `${name}: the arrow chooses`);
  assert.match(await page.locator("#cover-said").textContent(), /Central/, `${name}: and it is said`);
  await page.keyboard.press("Enter");
  await until(page, async () => (await outcomes(page))[0] === "done", "the chosen issue");
  assert.equal((await outcomes(page)).length, 9, `${name}: the answer takes the place of the question`);
  await ready(page, `${name}: after the choice`);

  // Cover 10, without its add-on: the awaited issue is ready for Enter.
  await scan(page, cover(10));
  await choice.waitFor();
  await page.keyboard.press("Enter");
  await until(page, async () => (await outcomes(page))[0] === "done", "the issue without an add-on");
  assert.match(await page.locator("#cover-count").textContent(), /10 received, 0 to choose, 0 not received/, name);

  const ten = ["1: 11", "2: 11", "3: 11", "4: 11", "5: 11", "6: 11", "7: 11", "8: 9", "9: 11", "10: 11"];
  assert.deepEqual(arrived(dir), ten, `${name}: each issue once`);

  // The same cover again is said, not received twice. A choice left open is dismissed by
  // the next reading and by Esc, and neither receives anything.
  await scan(page, cover(1, current.month));
  await until(page, async () => (await outcomes(page))[0] === "again", "the repeated cover");
  await scan(page, cover(9, current.month));
  await choice.waitFor();
  await scan(page, "123456");
  await until(page, async () => (await outcomes(page))[0] === "refused", "the refused code");
  assert.equal(await choice.count(), 0, `${name}: the next reading dismisses the choice`);
  await page.keyboard.press("Enter");
  await scan(page, cover(11));
  await choice.waitFor();
  await page.keyboard.press("Escape");
  assert.equal(await choice.count(), 0, `${name}: Esc leaves it`);
  await page.keyboard.press("Enter");
  await ready(page, `${name}: after Esc`);
  assert.deepEqual(arrived(dir), ten, `${name}: nothing else was received`);

  // The issue after the expected one: the last answer says that the expected did not come.
  await scan(page, cover(8, next.month));
  await choice.waitFor();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  assert.match(await picked(), /did not come/, `${name}: the answer after the issue`);
  await page.keyboard.press("Enter");
  await until(page, async () => (await outcomes(page))[0] === "done", "the issue after the one that did not come");
  assert.match(await page.locator("#cover-results li").first().textContent(), /marked as missing, never received/, name);
  await ready(page, `${name}: after the issue that did not come`);
  ten.splice(8, 0, "8: 12");
  assert.deepEqual(arrived(dir), ten, `${name}: the one after it was received`);

  // A supplement with the code of an issue that is here: F7, its name, Enter. A cover read
  // while the name has the focus is still a reading.
  const naming = () => page.evaluate(() => document.activeElement?.id === "cover-supplement");
  await scan(page, cover(1, current.month));
  await choice.waitFor();
  await page.keyboard.press("F7");
  assert.ok(await naming(), `${name}: F7 goes to the name`);
  await page.keyboard.type("Sup");
  await scan(page, cover(2, current.month));
  await until(page, async () => /magazine 2/.test(await page.locator("#cover-results li").first().textContent()), "the reading");
  await ready(page, `${name}: the reading leaves the supplement`);
  await choice.waitFor();
  await page.keyboard.press("ArrowUp");
  assert.ok(await naming(), `${name}: the arrow goes to the name too`);
  await page.keyboard.press("Enter");
  assert.ok(await naming(), `${name}: without a name nothing is sent`);
  await page.keyboard.type("Christmas supplement");
  await page.keyboard.press("Enter");
  await until(page, async () => (await outcomes(page))[0] === "done", "the supplement");
  assert.match(await page.locator("#cover-results li").first().textContent(), /Christmas supplement received/, name);
  await ready(page, `${name}: after the supplement`);
  ten.splice(2, 0, "2: 12");
  assert.deepEqual(arrived(dir), ten, `${name}: the supplement of title 2`);
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  assert.ok(wide <= 0, `${name}: the page fits a phone (${wide} px over)`);
  assert.deepEqual(errors, [], `${name}: no script error`);

  // With scripts off, the same form answers with a page per reading.
  const plain = await browser.newContext({ locale: "en-US", javaScriptEnabled: false });
  const paper = await plain.newPage();
  await signIn(paper, base);
  await paper.goto(`${base}${PAGE}`);
  await paper.focus("#cover-code");
  await scan(paper, cover(11, current.month));
  await until(paper, async () => (await outcomes(paper))[0] === "done", "cover 11 without scripts");
  await paper.focus("#cover-code");
  await scan(paper, cover(12));
  await until(paper, async () => (await outcomes(paper))[0] === "asking", "the choice without scripts");
  await paper.focus("#cover-code");
  await paper.keyboard.press("Enter");
  await until(paper, async () => (await outcomes(paper))[0] === "done", "cover 12 without scripts");
  assert.deepEqual(arrived(dir), [...ten, "11: 11", "12: 11"], `${name}: without scripts`);
  await plain.close();
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: ten covers in a row, the choice, the repeated cover, the issue that did not come, the supplement and the form without scripts`);
  } finally {
    await browser.close();
    server.kill("SIGKILL");
    await once(server, "exit").catch(() => {});
    rmSync(dir, { recursive: true, force: true });
  }
}
