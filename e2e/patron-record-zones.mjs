// SPDX-License-Identifier: GPL-3.0-or-later
// The patron record in three zones (docs/specs/circulation/patrons.md, items 37 to 46;
// evolution roadmap item W2-03). A simulated barcode reader and a real browser walk the
// steps of the v7.5 audit's record script that the zones decide: the debt in the Situation
// with its value, limit and source; the refusal that says the same; the desk exception by
// permission; the payment that clears the Situation; two loans; and the next patron, with
// nothing left of the first. Item W2-04 adds the sections and the steps by key: F9 to the
// payment, and Ctrl+Down, Ctrl+Space and F4 to renew without leaving the barcode field; W2-16
// adds F7 to the due date chosen for the service, which goes with the next patron; W2-34 undoes
// the checkout of the wrong Item; then
// signing out, after which "back" shows no patron, and the History that says who did what.
//
// Usage: node patron-record-zones.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node patron-record-zones.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-desk-password";

// Fictional patrons: one owes 6.00 over a limit of 5.00, the other's enrolment is over.
const OWING = { card: "900301", surname: "Devedora" };
const EXPIRED = { card: "900302", surname: "Vencida" };
const ITEMS = ["000301", "000302", "000303"];
// Lent from the catalog to the patron being served.
const SHELF = "000304";
// Lent until a date chosen at the desk.
const DATED = "000305";
// A third one with many loans: one overdue, one due today and renewed automatically until
// 15 days after the loan, which have gone by (the run of the due day would renew it before
// the page is read), one held for another patron, one on site, and ten more on time.
const READER = { card: "900303", surname: "Leitora" };
const MANY = Array.from({ length: 14 }, (_, at) => String(311 + at).padStart(6, "0"));

function marcRecord() {
  const fields = [
    ["001", "e2e0301\x1e"],
    ["245", "10\x1faSynthetic zones copy\x1e"],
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

/** One branch, one record with three Items, two patrons, and two desk accounts. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-patron-zones-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  for (const login of ["desk", "senior"]) {
    execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", login, "--patrons", "--circulation"], {
      env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
    });
  }
  writeFileSync(join(dir, "record.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO circulation_rules (kind, value) VALUES ('issuelength', '14'), ('lengthunit', 'days'), ('maxissueqty', '5'),
      ('renewalsallowed', '1'), ('renewalperiod', '7'), ('no_auto_renewal_after', '15');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires) VALUES
      (1, '${OWING.card}', '${OWING.surname}', 'Ana', 1, 1, '2020-01-31', '2099-12-31'),
      (2, '${EXPIRED.card}', '${EXPIRED.surname}', 'Bruna', 1, 1, '2019-01-31', '2020-01-31'),
      (3, '${READER.card}', '${READER.surname}', 'Carla', 1, 1, '2020-01-31', '2099-12-31');
    INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding, created_at, updated_at) VALUES
      (1, 'OVERDUE', 'RETURNED', 600, 600, '2026-11-01T10:00:00-03:00[America/Sao_Paulo]', '2026-11-01T10:00:00-03:00[America/Sao_Paulo]');
    UPDATE circulation_settings SET checkout_debt_limit = 500, allow_fine_override = 1 WHERE id = 1;
    -- The circulation flag grants desk exceptions too; the first account goes without them.
    DELETE FROM staff_permissions WHERE permission = 'desk_exception'
      AND staff_id = (SELECT id FROM staff_accounts WHERE login = 'desk');
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances LIMIT 1",
  );
  for (const barcode of [...ITEMS, SHELF, DATED, ...MANY]) item.run(barcode);
  // In the time zone the server writes, so "today" is the server's today.
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const offset = -new Date().getTimezoneOffset();
  const pad = (number) => String(number).padStart(2, "0");
  const sign = `${offset < 0 ? "-" : "+"}${pad(Math.floor(Math.abs(offset) / 60))}:${pad(Math.abs(offset) % 60)}`;
  const day = (ahead) => {
    const date = new Date();
    date.setDate(date.getDate() + ahead);
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T23:59:00${sign}[${zone}]`;
  };
  const lend = db.prepare(
    `INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site, auto_renew)
     SELECT id, 3, 1, ?, ?, ?, ? FROM items WHERE barcode = ?`,
  );
  MANY.forEach((barcode, at) => lend.run(day(-20), day([-3, 0, 20, 21][at] ?? 30 + at), at === 3 ? 1 : 0, at === 1 ? 1 : 0, barcode));
  db.exec(`
    UPDATE patrons SET auto_renew = 1 WHERE id = 3;
    INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on, created_at)
      SELECT 2, instance_id, id, 1, 1, '2026-12-01', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]' FROM items WHERE barcode = '${MANY[2]}';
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
    return { id: active?.id ?? "", value: active?.value ?? null };
  });
const notices = (page) => page.locator(".patron-zone-operate .codes-alert").allTextContents();

/** What a barcode reader does: the code, then Enter. */
async function scan(page, code) {
  await page.keyboard.type(code, { delay: 2 });
  await page.keyboard.press("Enter");
}

/** The checkout field has the focus and is empty. */
async function ready(page, where) {
  const checkout = async () => {
    const found = await focus(page);
    return found.id === "checkout-barcode" && found;
  };
  assert.deepEqual(await until(page, checkout, `the checkout field (${where})`), { id: "checkout-barcode", value: "" }, where);
}

/** The lines of the Situation, in zone 1, with what is under "Why?". */
const situation = (page) =>
  page.locator(".patron-zone-who .situation-line").evaluateAll((lines) =>
    lines.map((line) => {
      const [source, next] = [...line.querySelectorAll(".situation-why p")].map((part) => part.textContent);
      const text = (selector) => line.querySelector(selector).textContent;
      return { operation: text(".situation-operation"), fact: text(".situation-fact"), source, next };
    }),
  );

function rows(dir, sql) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const found = db.prepare(sql).all();
  db.close();
  return found;
}
const loans = (dir, patron = 1) => rows(dir, `SELECT count(*) AS loans FROM loans WHERE patron_id = ${patron}`)[0].loans;

/** Signs in and opens a record by reading its card in the header's field. */
async function open(browser, base, login, card) {
  const context = await browser.newContext({ locale: "en-US" });
  const page = await context.newPage();
  // The pages about a patron as they arrive, with what each tells the browser to keep.
  const records = [];
  page.on("response", (answer) => {
    const { pathname } = new URL(answer.url());
    if (!answer.request().isNavigationRequest() || !pathname.startsWith("/equipe/leitores/")) return;
    records.push({ pathname, method: answer.request().method(), keep: answer.headers()["cache-control"] ?? "" });
  });
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", login);
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  await until(page, async () => (await focus(page)).id === "bar-query", "the header's field");
  await scan(page, card);
  await page.waitForURL(/\/equipe\/leitores\/\d+$/);
  await ready(page, `${login}: the record opened`);
  return { context, page, records };
}

/** The line of the Situation about the debt, with its value, limit, source and next step. */
async function debtLine(page, where) {
  const line = (await situation(page)).find((each) => each.operation === "Checkouts only through a desk exception");
  assert.ok(line, `${where}: the debt is in the Situation: ${JSON.stringify(await situation(page))}`);
  assert.match(line.fact, /6\.00/, `${where}: the value`);
  assert.match(line.fact, /5\.00/, `${where}: the limit`);
  assert.match(line.source, /^Source: /, `${where}: the source`);
  assert.match(line.next, /^Next: /, `${where}: the next step`);
  return line;
}

/** The refusal of `code` says what the Situation says. */
async function refusedAsListed(page, code, where) {
  const line = await debtLine(page, where);
  await scan(page, code);
  const refusal = await until(page, async () => (await notices(page)).find((text) => text.includes(line.fact)), `${code} refused`);
  assert.ok(refusal.includes(line.source), `${where}: the same source: ${refusal}`);
  assert.ok(refusal.includes(line.next), `${where}: the same next step: ${refusal}`);
  assert.deepEqual(await debtLine(page, where), line, `${where}: the Situation stays`);
}

/** The sections of the third zone: by address, by keyboard from the barcode field, by Back. */
async function sections(name, page, base) {
  const shown = () =>
    page.locator(".patron-panel").evaluateAll((panels) =>
      panels.filter((panel) => panel.offsetParent !== null).map((panel) => panel.dataset.section),
    );
  const is = (section, how) => until(page, async () => (await shown()).join() === section, `only the section ${section} (${how})`);
  const record = `${base}/equipe/leitores/1`;

  // By address: the server opens it, in the full view, and scripts are not needed.
  await page.goto(`${record}?secao=historico`);
  await is("historico", "by address");
  await ready(page, `${name}: a section by address leaves the focus in the checkout field`);

  // By keyboard, without leaving the field that takes the readings.
  await page.keyboard.press("Control+ArrowRight");
  await is("cadastro", "Ctrl+Right");
  assert.equal(page.url(), `${record}?secao=cadastro`, `${name}: the section has its address`);
  await page.keyboard.press("Control+ArrowRight");
  await is("emprestimos", "Ctrl+Right, from the last to the first");
  await page.keyboard.press("Control+ArrowLeft");
  await is("cadastro", "Ctrl+Left");
  await ready(page, `${name}: the keys leave the focus in the checkout field`);
  // With text in the field the keys belong to the text.
  await page.keyboard.type("12 34");
  await page.keyboard.press("Control+ArrowLeft");
  await is("cadastro", "Ctrl+Left with text in the field");
  await page.fill("#checkout-barcode", "");

  // Back returns to the section before; the view does not leave the record.
  await page.goBack();
  await is("emprestimos", "Back");

  // From the compact view, a section opens the full one.
  await page.keyboard.press("Alt+KeyZ");
  await is("", "the compact view");
  await page.keyboard.press("Control+ArrowRight");
  await is("emprestimos", "the section that was open, from the compact view");
  await page.locator(".patron-sections a", { hasText: "Account" }).click();
  await is("conta", "a click");
  await fitsTelephone(name, page, record);
  await page.goto(record);
  await ready(page, `${name}: the record again, ready for a reading`);
}

/** On a telephone every section fits the width of the screen: the page never scrolls sideways.
 * 320 pixels is the reflow width of WCAG 1.4.10. The interface uses the system's font, so the
 * check runs with that one and with a wide one. */
async function fitsTelephone(name, page, record) {
  const before = page.viewportSize();
  for (const section of ["emprestimos", "conta", "reservas", "historico", "cadastro"]) {
    await page.goto(`${record}?secao=${section}`);
    for (const wide of [false, true]) {
      if (wide) await page.evaluate(() => document.documentElement.style.setProperty("--elzevir-font", '"DejaVu Sans", Verdana, sans-serif'));
      for (const width of [360, 320]) {
        await page.setViewportSize({ width, height: 740 });
        const over = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
        assert.equal(over, 0, `${name}: ${section} is wider than a screen of ${width}${wide ? ", in a wide font" : ""}`);
      }
    }
  }
  await page.setViewportSize(before);
}

/** Step 6: loans are chosen, marked and renewed by keys, from the barcode field. */
async function renewals(name, page, dir) {
  const total = () => rows(dir, "SELECT coalesce(sum(renewals), 0) AS renewals FROM loans")[0].renewals;
  const chosen = () => page.locator(".loan-chosen input").evaluateAll((boxes) => boxes.map((box) => [box.value, box.checked]));
  const press = async (...keys) => {
    for (const key of keys) await page.keyboard.press(key);
  };
  const said = (pattern, what) => until(page, async () => (await notices(page)).find((text) => pattern.test(text)), what);

  // Two keys from the checkout field to the first renewal (it took ten Tab and Enter).
  await press("Control+ArrowDown");
  const [[first, marked]] = await chosen();
  assert.equal(marked, false, `${name}: choosing does not mark`);
  await ready(page, `${name}: choosing leaves the focus in the checkout field`);
  const status = await page.locator("[data-section-status]").textContent();
  assert.ok(status.includes(first) && status.endsWith("not marked"), `${name}: the loan is announced: ${status}`);
  await press("F4");
  await said(/^One loan renewed until /, "the chosen loan renewed");
  assert.equal(total(), 1, `${name}: only the chosen loan`);
  await ready(page, `${name}: after a renewal`);

  // Again on the same loan, now the last by its due date: the limit and its source.
  await press("Control+ArrowUp");
  assert.equal((await chosen())[0][0], first, `${name}: from none, Ctrl+Up chooses the last`);
  await press("F4");
  const refusal = await said(/^Not renewed: /, "the second renewal refused");
  assert.ok(refusal.includes(first), refusal);
  assert.match(refusal, /the rule allows 1\. Source: .* Next: /, `${name}: the limit, the source and the next step`);

  // Marks: the one just refused and another. One is renewed, the other explained.
  await press("Control+ArrowUp", "Control+Space", "Control+ArrowUp", "Control+Space");
  assert.equal((await chosen())[0][1], true, `${name}: marked by key`);
  await press("F4", "F4");
  await said(/^One loan renewed until /, "the marked loan renewed");
  await said(/^Not renewed: /, "the other marked loan explained");
  assert.equal(total(), 2, `${name}: a second press does not renew again`);

  // Nothing marked nor chosen: all.
  await ready(page, `${name}: before renewing all`);
  // The page before says the same, so the notice counts only once the answer's page is there.
  const answered = page.waitForEvent("framenavigated");
  await press("F4");
  await answered;
  await said(/^One loan renewed until /, "all that could be renewed");
  await until(page, async () => total() === 3, "the third renewal");
  await ready(page, `${name}: after renewing all`);
}

/** Each cord says what its card says in words, and only the first twelve loans have cards. */
async function cords(name, browser, base) {
  const { context, page } = await open(browser, base, "desk", READER.card);
  await until(page, async () => (await page.locator(".wall-cords path").count()) === 13, "a cord for each card and one for the rest");
  const looks = await page.locator(".wall-cords path").evaluateAll((paths) => paths.map((path) => path.getAttribute("class") ?? ""));
  assert.deepEqual(looks.slice(0, 4), ["late", "soon", "held", "on-site"], `${name}: the state of each cord`);
  assert.deepEqual(new Set(looks.slice(4)), new Set([""]), `${name}: the others are plain`);
  assert.equal(await page.locator(".wall-cords circle").count(), 1, `${name}: the automatic renewal has a knot`);
  const words = await page.locator("li.loan").allInnerTexts();
  assert.match(words[0], /3 days overdue/, `${name}: overdue, in words`);
  assert.match(words[1], /Due today[^]*Automatic renewal/, `${name}: due today, in words`);
  assert.match(words[2], /Held for another patron: not renewed/, `${name}: held, in words`);
  assert.match(words[3], /On site/, `${name}: on site, in words`);
  assert.equal(words[12], "2 more loans", `${name}: the rest`);
  await page.locator(".loan-more a").click();
  await until(page, async () => (await page.locator("[data-loan-row]:visible").count()) === MANY.length, "every loan in the Loans section");
  await context.close();
}

/** Two days from now, by the clock of this machine, which is the library's too. */
function chosenDay() {
  const day = new Date();
  day.setDate(day.getDate() + 2);
  return [day.getFullYear(), day.getMonth() + 1, day.getDate()].map((part) => String(part).padStart(2, "0")).join("-");
}

/** F7 to the date, "Keep for this service", and Enter back to the barcode field, which has
 * sent nothing (checkout.md, items 33 to 35). */
async function chooseDate(name, page) {
  const inForce = () => page.locator("#chosen-due[data-in-force]").count();
  assert.equal(await inForce(), 0, `${name}: the loan period is in force`);
  await page.keyboard.press("F7");
  await until(page, async () => (await focus(page)).id === "chosen-due-day", "the date, by F7");
  await page.fill("#chosen-due-day", chosenDay());
  assert.equal(await inForce(), 1, `${name}: the strip says that the date is in force`);
  assert.equal(await page.locator("#checkout-due").isVisible(), false, `${name}: the loan period's date is not told`);
  // Closing it goes back to the loan period.
  await page.locator("#chosen-due summary").click();
  await until(page, async () => (await inForce()) === 0, "the date dropped");
  await page.keyboard.press("F7");
  await page.fill("#chosen-due-day", chosenDay());
  await page.locator("#chosen-due [name=keep_due]").check();
  await page.locator("#chosen-due-day").press("Enter");
  assert.equal((await focus(page)).id, "checkout-barcode", `${name}: Enter goes back to the barcode field`);
}

/** A reading with the chosen date in force, which stays for the next one. */
async function lentUntilAChosenDate(name, page, dir) {
  await chooseDate(name, page);
  await scan(page, DATED);
  await until(page, async () => (await notices(page)).some((text) => text.includes(DATED)), `${DATED} lent`);
  const [{ due }] = rows(dir, `SELECT substr(l.due, 1, 10) AS due FROM loans l JOIN items i ON i.id = l.item_id WHERE i.barcode = '${DATED}'`);
  assert.equal(due, chosenDay(), `${name}: lent until the chosen date`);
  await ready(page, `${name}: after the chosen date`);
  assert.equal(await page.locator("#chosen-due[data-in-force]").count(), 1, `${name}: still in force`);
  assert.equal(await page.locator("#chosen-due-day").inputValue(), chosenDay(), `${name}: the date kept`);
}

async function check(name, browser, base, dir) {
  const [first, second, third] = ITEMS;

  // Steps 1 and 2, without the exception permission: the Situation and the refusal agree.
  const desk = await open(browser, base, "desk", OWING.card);
  // The due date is told before any reading.
  assert.match(await desk.page.locator("#checkout-due").textContent(), /^Livro: due \d{4}-\d\d-\d\d$/, `${name}: the due date before the checkout`);
  await refusedAsListed(desk.page, first, `${name}, desk`);
  // The exception asks who authorizes it, and nobody without the permission can (desk-exceptions.md, items 39 and 40).
  assert.equal(await desk.page.locator("[name=authorizer_password]").count(), 1, `${name}: who authorizes is asked for`);
  const forge = (login, secret) => desk.page.evaluate(async ([code, login, secret]) => {
    const form = document.getElementById("checkout-barcode").form;
    const body = new URLSearchParams(new FormData(form));
    body.set("op", `except:${code}`);
    body.set("exception_note", "forged");
    body.set("authorizer_login", login);
    body.set("authorizer_password", secret);
    return (await fetch(form.action, { method: "POST", body })).text();
  }, [first, login, secret]);
  assert.match(await forge("", ""), /the username and the password of who authorizes the exception are missing/, `${name}: the server refuses an exception nobody authorizes`);
  assert.match(await forge("desk", password), /desk does not have the Desk exceptions permission/, `${name}: the server refuses who has no permission`);
  assert.equal(loans(dir), 0, `${name}: nothing was lent`);
  await desk.context.close();

  // Step 3, with the permission: the exception asks for its reason, then lends.
  const { context, page, records } = await open(browser, base, "senior", OWING.card);
  await refusedAsListed(page, first, `${name}, senior`);
  await until(page, async () => (await focus(page)).id === "exception-note", "the focus in the exception's reason");
  assert.equal(await page.locator("[name=authorizer_password]").count(), 0, `${name}: who has the permission authorizes alone`);
  assert.match(await page.locator(".desk-exception .due-awaiting").textContent(), /^Due \d{4}-\d\d-\d\d$/, `${name}: the due date of the Item that waits`);
  await page.click(`button[value='except:${first}']`);
  await until(page, async () => (await notices(page)).some((text) => /Write the reason/.test(text)), "the reason asked for");
  assert.equal(loans(dir), 0, `${name}: no exception without its reason`);
  await page.fill("#exception-note", "Exam week");
  await page.click(`button[value='except:${first}']`);
  await until(page, async () => loans(dir) === 1, `${first} lent by exception`);
  await ready(page, `${name}: after the exception`);
  await debtLine(page, `${name}: the debt still stands`);

  await sections(name, page, base);

  // Step 4. The Situation's own action and F9 both lead to the payment, which clears the line.
  await page.locator(".situation-action", { hasText: "Receive a payment" }).first().click();
  await until(page, async () => (await focus(page)).id === "account-amount", "the amount, from the Situation");
  await page.locator("#checkout-barcode").focus();
  await page.keyboard.press("F9");
  await until(page, async () => (await focus(page)).id === "account-amount", "the amount, by F9");
  await page.keyboard.type("6.00");
  await page.locator(".patron-account button[value=pay]").click();
  await until(page, async () => (await page.locator(".patron-zone-who .situation-clear").count()) === 1, "the Situation clear");
  assert.deepEqual(await situation(page), [], `${name}: no line is left`);

  // Step 5. Two readings in a row, both lent, as the clear Situation says.
  await page.locator("#checkout-barcode").focus();
  for (const [code, total] of [[second, 2], [third, 3]]) {
    await scan(page, code);
    await until(page, async () => (await notices(page)).some((text) => text.includes(code)), `${code} lent`);
    assert.equal(await page.locator(".patron-zone-operate .codes-refused").count(), 0, `${name}: ${code} is not refused`);
    assert.equal(loans(dir), total, `${name}: ${code} is one loan`);
    await ready(page, `${name}: after ${code}`);
  }

  await renewals(name, page, dir);
  await lentUntilAChosenDate(name, page, dir);
  await backToTheService(name, page, base);
  assert.equal(await page.locator("#chosen-due-day").inputValue(), chosenDay(), `${name}: the kept date comes back with the service`);

  // Step 7. The next patron: nothing of the first is left, and the Situation is their own.
  await page.locator("#bar-query").focus();
  await scan(page, EXPIRED.card);
  await page.waitForURL(/\/equipe\/leitores\/2$/);
  await ready(page, `${name}: the next patron`);
  assert.equal(await page.locator("#chosen-due-day").inputValue(), "", `${name}: the chosen date went with its service`);
  const text = await page.locator(".patron-record").innerText();
  assert.ok(text.includes(EXPIRED.surname), `${name}: the next patron's record`);
  const html = await page.content();
  assert.ok(!html.includes(OWING.surname) && !html.includes(OWING.card), `${name}: nothing of the first patron`);
  const [expired] = await situation(page);
  assert.equal(expired?.operation, "Stops checkouts", `${name}: the enrolment stops checkouts`);
  assert.match(expired.fact, /2020-01-31/, `${name}: since when`);
  await page.locator(".patron-zone-who button", { hasText: "Renew enrolment" }).click();
  await until(page, async () => (await page.locator(".situation-clear").count()) === 1, "the enrolment renewed");

  // Each operation left one audit entry, and the forged and refused ones left none.
  const audited = rows(
    dir,
    `SELECT kind, count(*) AS entries FROM audit_log
      WHERE kind IN ('circ.checkout', 'circ.pay', 'circ.renew', 'patrons.renew_enrolment') GROUP BY kind ORDER BY kind`,
  ).map(({ kind, entries }) => [kind, entries]);
  assert.deepEqual(audited, [["circ.checkout", 4], ["circ.pay", 1], ["circ.renew", 3], ["patrons.renew_enrolment", 1]], `${name}: the audit`);
  const reasons = rows(dir, "SELECT seq FROM audit_log WHERE kind = 'circ.checkout' AND command LIKE '%Exam week%'");
  assert.equal(reasons.length, 1, `${name}: the exception's reason is in its audit entry`);
  await lentFromTheCatalog(name, page, base, dir);
  await undone(name, page, dir);
  await nextCard(name, page);
  await endOfService(name, page);
  await signedOut(name, page, records);
  await context.close();
  await history(name, browser, base);
}

/** Two searches in the catalog, which says nothing of the patron, and Alt+U back to them
 * (interface §24.4, item 5). */
async function backToTheService(name, page, base) {
  for (const query of [ITEMS[0], "sertao"]) {
    await page.goto(`${base}/equipe/acervo?q=${query}`);
    const html = await page.content();
    assert.ok(!html.includes(OWING.surname) && !html.includes(OWING.card), `${name}: the catalog names no patron`);
    assert.equal(await page.locator(".service-back").count(), 1, `${name}: the way back is offered`);
  }
  await page.locator("#bar-query").focus();
  await page.keyboard.press("Alt+u");
  await page.waitForURL(/\/equipe\/leitores\/1$/);
  await ready(page, `${name}: back to the service`);
  assert.equal(await page.locator(".service-back").count(), 0, `${name}: no way back on the record itself`);
}

/** An Item found in the catalog goes to the patron being served, whom the catalog names only
 * inside the open box, and only while it is open. */
async function lentFromTheCatalog(name, page, base, dir) {
  await page.goto(`${base}/equipe/acervo?q=${SHELF}`);
  const [{ id: item }] = rows(dir, `SELECT id FROM items WHERE barcode = '${SHELF}'`);
  const pill = page.locator(`li.item-pill[data-item='${item}']`);
  const box = pill.locator("details.lend-box");
  const named = async () => (await page.content()).includes(EXPIRED.surname);
  assert.equal(await named(), false, `${name}: the catalog names no patron`);
  const ask = async () => {
    await box.locator("summary").focus();
    await page.keyboard.press("Enter");
    await until(page, async () => (await box.locator("input[name=cardnumber]:focus").count()) === 1, "the focus in the box's card field");
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    await until(page, async () => (await box.locator(".lend-ask form button[type=submit]:focus").count()) === 1, "the question, with the focus in it");
  };
  await ask();
  assert.match(await box.locator(".lend-ask p").textContent(), /Vencida.*900302/, `${name}: it says to whom`);
  await page.keyboard.press("Escape");
  await until(page, async () => !(await named()), "the name gone with the box");
  await ask();
  await page.keyboard.press("Enter");
  await until(page, async () => (await pill.locator(".pill-due").count()) === 1, "the pill lent");
  assert.equal(await named(), false, `${name}: the lent pill names no patron`);
  const [{ patron_id: to }] = rows(dir, `SELECT patron_id FROM loans JOIN items ON items.id = loans.item_id WHERE barcode = '${SHELF}'`);
  assert.equal(to, 2, `${name}: lent to the patron being served`);
  await page.keyboard.press("Alt+u");
  await page.waitForURL(/\/equipe\/leitores\/2$/);
  await ready(page, `${name}: back to the service after lending`);
}

/** The Item just lent was a mistake: Tab reaches its button, the reason is asked for with the
 * focus in it, and the checkout is as if it had not been made (checkout.md, items 38 to 45). */
async function undone(name, page, dir) {
  const before = loans(dir, 2);
  const row = page.locator(".lent-now li");
  assert.equal(await row.count(), 1, `${name}: only what this service lent`);
  assert.match(await row.innerText(), new RegExp(SHELF), `${name}: the Item lent from the catalog`);
  await page.locator("#checkout-barcode").focus();
  for (let step = 0; step < 12 && (await focus(page)).value !== `ask:${SHELF}`; step++) await page.keyboard.press("Tab");
  assert.equal((await focus(page)).value, `ask:${SHELF}`, `${name}: Tab reaches the button from the barcode field`);
  await page.keyboard.press("Enter");
  await until(page, async () => (await focus(page)).id === "exception-note", "the focus in the reason to undo");
  assert.equal(loans(dir, 2), before, `${name}: asking undoes nothing`);
  await page.keyboard.type("Wrong book");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await until(page, async () => (await notices(page)).some((text) => /Checkout of 000304 undone/.test(text)), "the checkout undone");
  assert.equal(loans(dir, 2), before - 1, `${name}: the loan is gone`);
  assert.equal(await page.locator(".lent-now").count(), 0, `${name}: and so is its line`);
  assert.equal(rows(dir, "SELECT 1 FROM returned_loans").length, 0, `${name}: it was not returned`);
  await ready(page, `${name}: after the undo`);
}

/** The next card read in the checkout field changes the service, there and back. */
async function nextCard(name, page) {
  const steps = [[READER, /\/equipe\/leitores\/3\?/, EXPIRED], [EXPIRED, /\/equipe\/leitores\/2\?/, READER]];
  for (const [next, address, before] of steps) {
    await scan(page, next.card);
    await page.waitForURL(address);
    await ready(page, `${name}: the card of ${next.surname} in the checkout field`);
    assert.match(await page.locator(".patron-zone-operate").innerText(), /Previous service ended/, `${name}: it says so`);
    const html = await page.content();
    assert.ok(html.includes(next.surname) && !html.includes(before.surname), `${name}: only the next patron`);
  }
}

/** Esc twice ends the service, and never drops what was typed. */
async function endOfService(name, page) {
  const said = () => page.locator(".service-end [role=status]").textContent();
  await page.locator("#checkout-barcode").focus();
  await page.keyboard.type("0003");
  await page.keyboard.press("Escape");
  assert.match(await said(), /not saved/, `${name}: something typed keeps the service`);
  await page.keyboard.press("Escape");
  assert.equal((await focus(page)).value, "0003", `${name}: and it stays in the field`);
  await page.fill("#checkout-barcode", "");
  await page.keyboard.press("Escape");
  assert.match(await said(), /Press Esc again/, `${name}: the first Esc says what the second does`);
  await page.keyboard.press("End");
  assert.equal(await said(), "", `${name}: another key takes it back`);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.waitForURL(/\/equipe\/leitores\?atendimento=encerrado$/);
  // The browser gives an `autofocus` field its focus after the page has loaded.
  await until(page, async () => (await focus(page)).id === "patron-query", `the search field, ready for the next card (${name})`);
  const html = await page.content();
  assert.ok(!html.includes(EXPIRED.surname) && !html.includes("service-back"), `${name}: nothing of the patron is left`);
}

/** The page once it has arrived, or nothing when the browser has none to give. */
async function arrived(page) {
  const deadline = Date.now() + 5000;
  while (Date.now() < deadline) {
    try {
      await page.waitForLoadState("load", { timeout: 1000 });
      return await page.content();
    } catch {
      await page.waitForTimeout(25);
    }
  }
  return null;
}

/** Step 8. After signing out, "back" finds no patron: no page about one may be kept, and
 * what comes back does not have them. */
async function signedOut(name, page, records) {
  assert.ok(records.length > 0, `${name}: the pages about a patron were seen`);
  for (const { pathname, keep } of records) assert.match(keep, /no-store/, `${name}: ${pathname} is kept by no browser`);
  const sent = new Set(records.filter(({ method }) => method === "POST").map(({ pathname }) => pathname));
  await page.click("#staff-bar .user-chip");
  await page.click("#staff-bar form[action='/equipe/logout'] button");
  await page.waitForURL(/\/equipe\/login$/);
  for (let step = 1; step <= 4; step++) {
    await page.goBack().catch(() => {});
    const html = await arrived(page);
    if (html === null) {
      // The answer to a form is not kept and not asked for again: Firefox puts a page of its
      // own in its place, which a script cannot read.
      const { pathname } = new URL(page.url());
      assert.ok(sent.has(pathname), `${name}: "back" ${step} gives no page at ${pathname}`);
      continue;
    }
    for (const patron of [OWING, EXPIRED]) {
      const shown = html.includes(patron.surname) || html.includes(patron.card);
      assert.ok(!shown, `${name}: "back" ${step} shows a patron at ${page.url()}`);
    }
  }
}

/** Step 9. The first patron's History: the openings, the exception with its reason and the
 * payment, each with its account and time. */
async function history(name, browser, base) {
  const { context, page } = await open(browser, base, "senior", OWING.card);
  const [section] = await page.locator("a[href='/equipe/leitores/1/historico']").all();
  assert.ok(section, `${name}: the record leads to its History`);
  await page.goto(`${base}/equipe/leitores/1/historico`);
  const lines = await page.locator(".trail-list > li").evaluateAll((all) =>
    all.map((line) => {
      const text = (selector) => line.querySelector(selector)?.textContent ?? "";
      return { at: line.querySelector("time")?.dateTime ?? "", who: text(".history-who"), what: text(".history-what") };
    }),
  );
  const found = (who, what) => lines.filter((line) => line.who === who && what.test(line.what));
  assert.ok(found("desk", /^Record opened/).length >= 1, `${name}: the opening by the first account`);
  assert.ok(found("senior", /^Record opened/).length >= 2, `${name}: the openings by the second`);
  assert.equal(found("senior", /through a desk exception: .*Exam week/).length, 1, `${name}: the exception and its reason`);
  assert.equal(found("senior", /^Paid 6\.00$/).length, 1, `${name}: the payment`);
  assert.equal(found("senior", /^Renewed /).length, 3, `${name}: a line for each renewal`);
  assert.ok(lines.every((line) => /^\d{4}-\d\d-\d\dT/.test(line.at)), `${name}: each line has its time`);
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  try {
    const browser = await playwright[name].launch();
    try {
      // First, while the hold of the record's one title is still waiting.
      await cords(name, browser, base);
      await check(name, browser, base, dir);
    } finally {
      await browser.close();
    }
    console.log(`${name}: the Situation agrees with every answer, nothing of a patron is left behind, and the History tells it all`);
  } finally {
    // The server writes its index as it stops; remove the folder after it exits.
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
