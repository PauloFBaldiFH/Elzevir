// SPDX-License-Identifier: GPL-3.0-or-later
// Operating by code (docs/specs/catalog/barcode-scan.md, items 12 to 20; evolution roadmap
// items W1-19 and W2-01). A simulated barcode reader, which types a code and presses Enter
// and never uses the pointer but to confirm, runs the whole nine-step acceptance script of
// Pass 3 (document 31, section 5): the desk steps, returns and renewals by the header in
// place with the result strip (steps 4 to 6), the Authorities scope (7), "Go to" (8) and the
// Patrons scope (9); then steps 1 to 6 again with scripts off, where the header's form and
// the desks answer with pages. These are the Pass 3 probes that lost the second reading,
// joined a reading to a refused code and lost a reading on the home screen, with their
// findings turned into assertions: every reading is one operation, none is lost or joined to
// another, after each answer the focus is in an empty field, the strip names no patron, and
// each operation records the account and the session's active branch. Then the return date
// of a check-in (docs/specs/circulation/check-in.md, items 22 to 27; W2-14): F6, the band
// that says the mode, and the ways it ends.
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

/** A library with one record, eighteen Items, a limit of two loans and a fictional patron's category. */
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
  // The run without scripts has its own Items.
  for (let number = 201; number <= 208; number++) item.run(`000${number}`);
  // Four Items lent long ago to a fictional patron, two for each browser's return dates.
  for (let number = 301; number <= 304; number++) item.run(`000${number}`);
  db.exec(`
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
      VALUES (900, '900900', 'Fictícia', 'Caixa', 1, 1, '2026-01-31', '2099-01-31');
    INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
      SELECT id, 900, 1, '2026-03-02T10:00:00-03:00[America/Sao_Paulo]', '2026-03-16T23:59:00-03:00[America/Sao_Paulo]', 0
      FROM items WHERE barcode LIKE '0003%';
  `);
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
const notices = (page) => page.locator(".codes-alert, .desk-line").allTextContents();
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
  // The browser gives an autofocus field its focus with the first drawing, which can come
  // after the load event.
  await ready(page, "bar-query", `${name}: home starts in the header's field`);
  await scan(page, card);
  await page.waitForURL(/\/equipe\/leitores\/\d+$/);
  await ready(page, "checkout-barcode", `${name}: the record opened by a reading`);
  const served = page.url();

  // Step 2. Three Items, the third past the limit of two.
  const [first, second, third, fourth] = name === "chromium" ? ["000101", "000102", "000103", "000104"] : ["000103", "000105", "000106", "000101"];
  for (const code of [first, second]) {
    await scan(page, code);
    await until(page, async () => (await notices(page)).some((text) => text.includes(code)), `${code} lent`);
    await ready(page, "checkout-barcode", `${name}: after lending ${code}`);
  }
  // Reloading opens the record again and lends nothing (W2-07; barcode-scan.md, item 22):
  // the audit log at the end has each checkout once.
  await page.reload();
  assert.ok(!(await notices(page)).some((text) => text.includes(second)), `${name}: a reload says nothing again`);
  await ready(page, "checkout-barcode", `${name}: after a reload`);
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
  // The exception with its reason is a gesture of its own, and the field stays free.
  await pending.locator("textarea").fill("Reading for an exam");
  await pending.locator("button").click();
  await until(page, async () => (await notices(page)).some((text) => text.includes(fourth)), `${fourth} lent through the exception`);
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
  // The line ends with what to do with the Item (W2-15; check-in.md, item 29).
  assert.match((await lines(page))[0], /Next step:\s+Put it back on the shelf at /, `${name}: the line says the next step`);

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

  // Step 8. "Go to" and a word of what to do: the screen it names. Alt+M stays reserved
  // until a person checks it with a screen reader (PR 1426), so the scope is chosen in
  // the header's row of scopes.
  await page.locator('.scope-btn:has(input[value="ir"])').click();
  await until(page, async () => (await focus(page)).id === "bar-query", "the header's field in Go to");
  await page.keyboard.type("holiday");
  await Promise.all([page.waitForURL(/\/equipe\/admin\/calendario/), page.keyboard.press("Enter")]);

  // Step 9. Alt+U goes back to the service in progress, the last record opened (item W2-05,
  // decision F-05). On the record itself it is the header's field in the Patrons scope.
  await Promise.all([page.waitForURL(served), page.keyboard.press("Alt+KeyU")]);
  await ready(page, "checkout-barcode", `${name}: back to the service`);
  await page.keyboard.press("Alt+KeyU");
  await until(page, async () => (await focus(page)).id === "bar-query", "the header's field after Alt+U");
  assert.ok(await page.locator('.scope-actions input[value="leitores"]').isChecked(), `${name}: Alt+U picks Patrons`);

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
  // Each operation recorded the account and the session's active branch.
  const audit = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const places = audit
    .prepare(
      `SELECT a.kind, s.login,
              COALESCE(json_extract(a.command, '$.Circulation.Checkout.desk'),
                       json_extract(a.command, '$.Circulation.Renew.desk'),
                       json_extract(a.command, '$.Circulation.Checkin.desk')) AS desk
       FROM audit_log a LEFT JOIN staff_accounts s ON s.id = a.actor
       WHERE a.kind IN ('circ.checkout', 'circ.renew', 'circ.checkin') AND a.seq > ?`,
    )
    .all(before);
  audit.close();
  for (const place of places) {
    assert.deepEqual([place.login, place.desk], ["admin", 1], `${name}: ${place.kind} recorded where and by whom`);
  }
  await context.close();
}

/** Steps 1 to 6 with scripts off: the header's form and the desks answer with pages. */
async function plain(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US", javaScriptEnabled: false });
  const page = await context.newPage();
  const card = name === "chromium" ? "910001" : "910002";
  const [first, second, third, fourth] = name === "chromium" ? ["000201", "000202", "000203", "000204"] : ["000205", "000206", "000207", "000208"];
  const before = lastOperation(dir);
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await Promise.all([page.waitForURL(`${base}/equipe`), page.click("form.login button[type=submit]")]);
  await page.goto(`${base}/equipe/leitores/novo`);
  await page.fill("input[name=cardnumber]", card);
  await page.fill("input[name=surname]", "Fictícia");
  await page.fill("input[name=first_name]", `${name} plain`);
  await page.selectOption("select[name=branch]", "1");
  await page.selectOption("select[name=category]", "1");
  await Promise.all([
    page.waitForURL(/\/equipe\/leitores\/\d+(\/editar|\?novo=1)/),
    page.locator("form:has(input[name=cardnumber]) button[type=submit]").first().click(),
  ]);

  // Step 1. Home: the field has the focus without a script, and a reading opens the record.
  await page.goto(`${base}/equipe`);
  await ready(page, "bar-query", `${name} without scripts: home`);
  await Promise.all([page.waitForURL(/\/equipe\/leitores\/\d+$/), scan(page, card)]);
  await ready(page, "checkout-barcode", `${name} without scripts: the record`);
  const record = page.url();

  // Steps 2 and 3. Two loans, a refusal past the limit, a fourth reading handled alone.
  for (const code of [first, second, third, fourth]) {
    await Promise.all([page.waitForEvent("load"), scan(page, code)]);
    await ready(page, "checkout-barcode", `${name} without scripts: after ${code}`);
  }
  assert.equal(await page.locator(".pending-code span").textContent(), fourth, `${name} without scripts: the last refusal waits alone`);
  await page.locator(".pending-code textarea").fill("Reading for an exam");
  await Promise.all([page.waitForEvent("load"), page.locator(".pending-code button").click()]);
  await ready(page, "checkout-barcode", `${name} without scripts: after the confirmation`);

  // Step 6. The Renewal scope, chosen in the row of scopes: the reading renews and the
  // answer is the renewal desk, saying so, its field empty.
  await page.goto(record);
  await page.locator('.scope-btn:has(input[value="renovacao"])').click();
  await page.locator("#bar-query").focus();
  await Promise.all([page.waitForEvent("load"), scan(page, first)]);
  assert.ok((await notices(page)).some((text) => text.startsWith(`Renewed: ${first}, until `)), `${name} without scripts: ${first} renewed`);
  await ready(page, "renewal-barcode", `${name} without scripts: the renewal desk`);

  // Step 4. The Check-in scope: the first reading returns; the desk takes the next ones.
  await page.goto(record);
  await page.locator('.scope-btn:has(input[value="devolucao"])').click();
  await page.locator("#bar-query").focus();
  await Promise.all([page.waitForEvent("load"), scan(page, first)]);
  assert.ok((await notices(page)).some((text) => text.includes(`Returned: ${first}.`)), `${name} without scripts: ${first} returned`);
  await ready(page, "checkin-barcode", `${name} without scripts: the check-in desk`);
  for (const code of [second, fourth]) {
    await Promise.all([page.waitForEvent("load"), scan(page, code)]);
    assert.ok((await notices(page)).some((text) => text.includes(`Returned: ${code}.`)), `${name} without scripts: ${code} returned`);
    await ready(page, "checkin-barcode", `${name} without scripts: after ${code}`);
  }

  // Step 5. A code no Item has, then a valid one.
  await Promise.all([page.waitForEvent("load"), scan(page, "999999")]);
  assert.ok((await page.locator(".desk-line.strip-refused").count()) > 0, `${name} without scripts: 999999 refused`);
  await ready(page, "checkin-barcode", `${name} without scripts: after 999999`);
  await Promise.all([page.waitForEvent("load"), scan(page, third)]);
  assert.ok((await notices(page)).some((text) => text.includes(`${third} was not on loan.`)), `${name} without scripts: ${third}`);
  await ready(page, "checkin-barcode", `${name} without scripts: after ${third}`);

  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const done = db
    .prepare("SELECT kind, command FROM audit_log WHERE kind IN ('circ.checkout', 'circ.renew', 'circ.checkin') AND seq > ? ORDER BY seq")
    .all(before)
    .map((row) => `${row.kind} ${row.command.match(/"barcode":"([^"]*)"/)?.[1]}`);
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
    `${name} without scripts: the operations in the audit log`,
  );
  await context.close();
}

/** The return date modes of the Check-in scope and of the desk, by keyboard. */
async function returnDates(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US" });
  const page = await context.newPage();
  const before = lastOperation(dir);
  const [boxed, dated] = name === "chromium" ? ["000301", "000302"] : ["000303", "000304"];
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  const bar = page.locator("#staff-bar .return-when");
  const desk = page.locator("main .return-when");
  const mode = (control) => control.locator("input[name=devolvido]:checked").inputValue();
  const band = (control) => control.locator(".return-on").isVisible();
  const newest = () => lines(page).then((all) => all[0] ?? "");

  // Only the Check-in scope has the control, and it starts at "Now", with no band.
  assert.equal(await bar.isVisible(), false, `${name}: no return date in a search scope`);
  await page.keyboard.press("Alt+KeyD");
  await until(page, () => bar.isVisible(), "the return date in the Check-in scope");
  assert.deepEqual([await mode(bar), await band(bar)], ["agora", false], name);

  // F6: the return box. The band shows, the focus stays ready for a reading, two readings
  // take the box's date, and the line says both dates.
  await page.keyboard.press("F6");
  assert.deepEqual([await mode(bar), await band(bar)], ["caixa", true], `${name}: F6 turns the return box on`);
  await ready(page, "bar-query", `${name}: the box is on`);
  await scan(page, boxed);
  await until(page, async () => /^\s*000\d+\s+Synthetic desk copy\s+Returned: 000\d+, on \S+ \S+ \(read on \S+\)\./.test(await newest()), `${boxed} returned on the box's date`);
  await scan(page, boxed);
  await until(page, async () => (await newest()).includes(`${boxed} had already been returned at`), `${boxed} read again`);
  assert.equal(await band(bar), true, `${name}: the band stays while the mode is on`);

  // F6 again: a date given. The focus is in the date; Enter goes back to the barcode
  // without sending anything.
  await page.keyboard.press("F6");
  assert.equal(await mode(bar), "data", `${name}: F6 asks for a date`);
  await until(page, async () => page.evaluate(() => document.activeElement?.name === "devolvido_data"), "the focus in the date");
  await bar.locator("input[name=devolvido_data]").fill("2026-03-05");
  await page.keyboard.press("Enter");
  await ready(page, "bar-query", `${name}: after the date`);
  await scan(page, dated);
  await until(page, async () => (await newest()).includes(`Returned: ${dated}, on 2026-03-05 (read on `), `${dated} returned on the date given`);

  // Another scope ends the mode: back in Check-in, it is "Now".
  await page.keyboard.press("Alt+KeyU");
  assert.equal(await bar.isVisible(), false, name);
  await page.keyboard.press("Alt+KeyD");
  assert.deepEqual([await mode(bar), await band(bar)], ["agora", false], `${name}: another scope ends the mode`);

  // On the desk one control shows until a mode is on; then the header says the same, and
  // F6 turns both. Leaving the screen ends it, also through the browser's Back.
  await page.goto(`${base}/equipe/circulacao/devolucao`);
  await ready(page, "checkin-barcode", `${name}: the desk`);
  assert.deepEqual([await desk.isVisible(), await bar.isVisible()], [true, false], name);
  await page.keyboard.press("F6");
  assert.deepEqual([await mode(desk), await mode(bar), await band(desk), await band(bar)], ["caixa", "caixa", true, true], `${name}: the desk and the header agree`);
  await ready(page, "checkin-barcode", `${name}: the desk with the box on`);
  await page.keyboard.press("Shift+F6");
  assert.equal(await mode(desk), "agora", `${name}: Shift+F6 goes back`);
  await page.keyboard.press("F6");
  await Promise.all([page.waitForEvent("load"), scan(page, boxed)]);
  assert.deepEqual([await mode(desk), await mode(bar)], ["caixa", "caixa"], `${name}: the mode stays for the next reading`);
  // The band fits a phone.
  await page.setViewportSize({ width: 390, height: 840 });
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth), 0, `${name}: the band on a phone`);
  await page.goto(`${base}/equipe/circulacao/devolucao`);
  assert.equal(await mode(desk), "agora", `${name}: the desk opened again is at now`);

  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const given = db
    .prepare("SELECT command FROM audit_log WHERE kind = 'circ.checkin' AND seq > ? ORDER BY seq")
    .all(before)
    .map((row) => JSON.parse(row.command))
    .map((command) => command.Circulation?.Checkin ?? command)
    .map((checkin) => (typeof checkin.returned === "string" ? checkin.returned.slice(0, 16) : Object.keys(checkin.returned ?? {}).join()));
  db.close();
  assert.deepEqual(given, ["ReturnBox", "ReturnBox", "2026-03-05T23:59", "ReturnBox"], `${name}: the History keeps who dated each return`);
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base, dir);
      await plain(name, browser, base, dir);
      await returnDates(name, browser, base, dir);
    } finally {
      await browser.close();
    }
    console.log(`${name}: every reading was one operation and the focus stayed in an empty field, with and without scripts`);
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
