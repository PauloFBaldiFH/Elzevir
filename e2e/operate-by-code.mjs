// SPDX-License-Identifier: GPL-3.0-or-later
// Operating by code (docs/specs/catalog/barcode-scan.md, items 12 to 19; evolution roadmap
// items W1-19 and W2-01). A simulated barcode reader, which types a code and presses Enter
// and never uses the pointer, goes through the Pass 3 acceptance script: the desk steps,
// returns and renewals by the header in place, with the result strip (steps 4 to 6), and the
// Authorities scope (step 7, W1-7). These are the Pass 3 probes that lost the second
// reading, joined a reading to a refused code and lost a reading on the home screen, with
// their findings turned into assertions: every reading is one operation, none is lost
// or joined to another, and after each answer the focus is in an empty field.
//
// Usage: node operate-by-code.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node operate-by-code.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

function marcRecord() {
  const fields = [
    ["001", "e2e0001\x1e"],
    ["100", "1 \x1faQuaresma, Íris\x1e"],
    ["245", "10\x1faSynthetic desk copy\x1e"],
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

/** A library with one record, six Items, a limit of two loans and a fictional patron's category. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-by-code-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  writeFileSync(join(dir, "record.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO circulation_rules (kind, value) VALUES
      ('issuelength', '14'), ('lengthunit', 'days'), ('maxissueqty', '2'), ('renewalsallowed', '5');
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances LIMIT 1",
  );
  for (let number = 101; number <= 106; number++) item.run(`000${number}`);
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

const focus = (page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    return { id: active?.id ?? "", tag: active?.tagName ?? "", value: active?.value ?? null };
  });
const notices = (page) => page.locator(".codes-alert").allTextContents();
const lines = (page) => page.locator("#bar-strip .strip-lines > li").allTextContents();
const stripCount = (page) => page.locator("#bar-strip .strip-count > span").textContent();

/** The focus is in the field `id`, and the field is empty. */
async function ready(page, id, where) {
  await until(page, async () => (await focus(page)).id === id, `the focus in #${id} (${where})`);
  assert.deepEqual(await focus(page), { id, tag: "INPUT", value: "" }, where);
}

/** The sequence number of the newest audit entry. */
function lastOperation(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const { last } = db.prepare("SELECT COALESCE(MAX(seq), 0) AS last FROM audit_log").get();
  db.close();
  return last;
}

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US" });
  const page = await context.newPage();
  const card = name === "chromium" ? "900001" : "900002";
  // The browsers share one library, so only what this one writes is compared.
  const before = lastOperation(dir);

  // Enrol a fictional patron for this browser.
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  await page.goto(`${base}/equipe/leitores/novo`);
  await page.fill("input[name=cardnumber]", card);
  await page.fill("input[name=surname]", "Fictícia");
  await page.fill("input[name=first_name]", name);
  await page.selectOption("select[name=branch]", "1");
  await page.selectOption("select[name=category]", "1");
  await Promise.all([
    page.waitForURL(/\/equipe\/leitores\/\d+(\/editar|\?novo=1)/),
    page.locator("form:has(input[name=cardnumber]) button[type=submit]").first().click(),
  ]);

  // Step 1. Home, without touching anything: a reading of the card opens the record.
  await page.goto(`${base}/equipe`);
  assert.equal((await focus(page)).id, "bar-query", `${name}: home starts in the header's field`);
  await scan(page, card);
  await page.waitForURL(/\/equipe\/leitores\/\d+$/);
  await ready(page, "checkout-barcode", `${name}: the record opened by a reading`);

  // Step 2. Three Items, the third past the limit of two.
  const [first, second, third, fourth] = name === "chromium" ? ["000101", "000102", "000103", "000104"] : ["000103", "000105", "000106", "000101"];
  for (const code of [first, second]) {
    await scan(page, code);
    await until(page, async () => (await notices(page)).some((text) => text.includes(code)), `${code} lent`);
    await ready(page, "checkout-barcode", `${name}: after lending ${code}`);
  }
  await scan(page, third);
  const pending = page.locator(".pending-code");
  await until(page, async () => (await pending.locator("span").textContent()) === third, `${third} waiting for confirmation`);
  assert.ok((await notices(page)).some((text) => text.includes("2")), `${name}: the refusal names the limit`);
  await ready(page, "checkout-barcode", `${name}: after the refusal of ${third}`);

  // Step 3. A fourth reading without settling the refusal is handled by itself.
  await scan(page, fourth);
  await until(page, async () => (await pending.locator("span").textContent()) === fourth, `${fourth} handled alone`);
  assert.ok(!(await notices(page)).some((text) => /No Item has this barcode/i.test(text)), `${name}: no reading joined another`);
  await ready(page, "checkout-barcode", `${name}: after the refusal of ${fourth}`);
  // Confirming is a gesture of its own, and the field stays free.
  await pending.locator("button").click();
  await until(page, async () => (await notices(page)).some((text) => text.includes(fourth)), `${fourth} lent after confirmation`);
  await ready(page, "checkout-barcode", `${name}: after the confirmation`);

  // Step 6, taken here while the loans are out (W1-6). Alt+R and a reading: the first
  // reading renews in place (W2-01, decision F-07): the record stays, the answer is a line
  // of the header's result strip, and the header's field is empty for the next reading.
  const record = page.url();
  await page.keyboard.press("Alt+KeyR");
  await until(page, async () => (await focus(page)).id === "bar-query", "the header's field after Alt+R");
  await scan(page, first);
  await until(page, async () => (await lines(page)).some((text) => text.includes(`Renewed: ${first}, until `)), `${first} renewed`);
  await ready(page, "bar-query", `${name}: after renewing ${first}`);
  await scan(page, third);
  await until(page, async () => (await lines(page)).some((text) => text.includes(`${third} is not on loan.`)), `${third} not on loan`);
  await ready(page, "bar-query", `${name}: after ${third}`);
  assert.equal(page.url(), record, `${name}: the record stays while the header renews`);
  assert.match(await stripCount(page), /1 done, 1 refused/, `${name}: the strip counts the sequence`);

  // Step 4. Alt+D starts another sequence; a reading returns the Item at the session's
  // active branch, in place.
  await page.keyboard.press("Alt+KeyD");
  await until(page, async () => (await focus(page)).id === "bar-query", "the header's field after Alt+D");
  assert.ok(await page.locator("#bar-strip").isHidden(), `${name}: another scope clears the strip`);
  await scan(page, first);
  await until(page, async () => (await lines(page)).some((text) => text.includes(`Returned: ${first}.`)), `${first} returned`);
  await ready(page, "bar-query", `${name}: after returning ${first}`);

  // Two readings in a row, the second before the answer to the first: both are returned,
  // in the order read, each once.
  await page.route("**/equipe/busca", async (route) => {
    if (route.request().method() === "POST") await new Promise((done) => setTimeout(done, 600));
    await route.continue();
  });
  await scan(page, second);
  await scan(page, fourth);
  await until(page, async () => (await lines(page)).length === 3, "three lines in the strip");
  await page.unroute("**/equipe/busca");
  const returned = await lines(page);
  assert.ok(returned[0].includes(`Returned: ${fourth}.`) && returned[1].includes(`Returned: ${second}.`), `${name}: newest first, in the order read: ${returned}`);
  await ready(page, "bar-query", `${name}: after two readings in a row`);

  // Step 5. A code no Item has, then a valid one: one refusal, one answer, the field free.
  await scan(page, "999999");
  await until(page, async () => (await page.locator("#bar-strip .strip-refused").count()) > 0, "the refusal of 999999");
  await ready(page, "bar-query", `${name}: after a refused code`);
  await scan(page, third);
  await until(page, async () => (await lines(page)).some((text) => text.includes(`${third} was not on loan.`)), `the answer for ${third}`);
  await ready(page, "bar-query", `${name}: after ${third}`);
  assert.equal(page.url(), record, `${name}: the record stays while the header returns`);
  const strip = await page.locator("#bar-strip").textContent();
  assert.ok(!strip.includes("Fictícia") && !strip.includes(card), `${name}: the strip names no patron`);
  // Esc with the field empty clears the strip, and the field keeps the focus.
  await page.keyboard.press("Escape");
  assert.ok(await page.locator("#bar-strip").isHidden(), `${name}: Esc clears the strip`);
  await ready(page, "bar-query", `${name}: after Esc`);

  // Step 7 (W1-7). Alt+A, three letters and Enter: the list of authorities, with the
  // search in its field; Down reaches the first row and Enter opens the Works that name it.
  await page.keyboard.press("Alt+KeyA");
  await until(page, async () => (await focus(page)).id === "bar-query", "the header's field after Alt+A");
  await page.keyboard.type("qua");
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/equipe\/acervo\/autoridades\?q=qua/);
  const row = page.locator(".authority-list .authority-line-name a", { hasText: "Quaresma, Íris" });
  await until(
    page,
    async () => (await row.count()) > 0 || (await page.reload().then(() => false)),
    "the authority in the list",
  );
  await until(page, async () => (await focus(page)).id === "authority-query", "the list's field");
  assert.equal((await focus(page)).value, "qua", `${name}: the list keeps the search`);
  await page.keyboard.press("ArrowDown");
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), "Quaresma, Íris", `${name}: Down reaches the row`);
  await Promise.all([page.waitForURL(/\/equipe\/acervo\?f=author/), page.keyboard.press("Enter")]);

  // No shortcut is announced for what does not exist yet.
  const announced = await page.evaluate(() =>
    [...document.querySelectorAll("#staff-bar [data-tooltip], #staff-bar [title]")].map(
      (element) => `${element.dataset.tooltip ?? ""} ${element.title}`,
    ),
  );
  for (const text of announced) {
    if (/coming soon/.test(text)) assert.doesNotMatch(text, /Alt\+/, `${name}: a shortcut announced for "${text}"`);
  }

  // What the audit log has: each reading once, in the order read.
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const done = db
    .prepare("SELECT kind, command FROM audit_log WHERE kind IN ('circ.checkout', 'circ.renew', 'circ.checkin') AND seq > ? ORDER BY seq")
    .all(before)
    .map((row) => `${row.kind} ${row.command.match(/"barcode":"([^"]*)"/)?.[1]}`)
    .filter((line) => [first, second, third, fourth, "999999"].some((code) => line.endsWith(` ${code}`)));
  db.close();
  assert.deepEqual(
    done,
    [
      `circ.checkout ${first}`,
      `circ.checkout ${second}`,
      `circ.checkout ${fourth}`,
      `circ.renew ${first}`,
      `circ.checkin ${first}`,
      `circ.checkin ${second}`,
      `circ.checkin ${fourth}`,
      `circ.checkin ${third}`,
    ],
    `${name}: the operations in the audit log`,
  );
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base, dir);
    } finally {
      await browser.close();
    }
    console.log(`${name}: every reading was one operation and the focus stayed in an empty field`);
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
