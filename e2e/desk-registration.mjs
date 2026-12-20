// SPDX-License-Identifier: GPL-3.0-or-later
// Registration at the desk (docs/specs/circulation/patrons.md, items 18a to 18d; evolution
// roadmap item W1-22). On a new installation with no patron category, a real browser goes
// from "create a category first" to the category created in place, with nothing typed
// lost, then saves the patron, lands on the record with the focus in the checkout field
// and lends the first Item without going back to the list. Registering the same person
// again warns of a possible duplicate before anything is saved.
//
// Usage: node desk-registration.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node desk-registration.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

// A fictional patron: no real person has this name and card number.
const CARD = "900101";
const SURNAME = "Fictícia";
const FIRST_NAME = "Beatriz";
const BORN = "2001-04-05";
const ITEM = "000201";

function marcRecord() {
  const fields = [
    ["001", "e2e0201\x1e"],
    ["245", "10\x1faSynthetic registration copy\x1e"],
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

/** A new library: one branch, one record with an Item, loan rules, and no patron category. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-desk-registration-"));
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
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO circulation_rules (kind, value) VALUES ('issuelength', '14'), ('lengthunit', 'days'), ('maxissueqty', '5');
  `);
  db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances LIMIT 1",
  ).run(ITEM);
  const { categories } = db.prepare("SELECT count(*) AS categories FROM patron_categories").get();
  assert.equal(categories, 0, "the library starts with no patron category");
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
const notices = (page) => page.locator(".codes-alert").allTextContents();
const value = (page, name) => page.locator(`form.registry-contact [name=${name}]`).inputValue();

/** Types the patron, as the desk does. */
async function typePatron(page, card) {
  await page.fill("input[name=cardnumber]", card);
  await page.fill("input[name=surname]", SURNAME);
  await page.fill("input[name=first_name]", FIRST_NAME);
  await page.fill("input[name=date_of_birth]", BORN);
  await page.fill("input[name=email]", "beatriz@example.org");
  await page.selectOption("select[name=branch]", "1");
}

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US" });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // Step 1. No category: the form says so and offers to create one in place.
  await page.goto(`${base}/equipe/leitores/novo`);
  assert.ok((await notices(page)).some((text) => /there is none yet/.test(text)), `${name}: the form says a category is needed`);
  await typePatron(page, CARD);
  await page.fill("input[name=category_name]", "Leitor");
  await page.fill("input[name=category_months]", "12");
  await page.getByRole("button", { name: "Create category" }).click();
  await until(page, async () => (await notices(page)).some((text) => /Category created/.test(text)), "the category created");

  // Nothing typed was lost, and the new category is chosen.
  assert.equal(await value(page, "cardnumber"), CARD, `${name}: the card number stays`);
  assert.equal(await value(page, "surname"), SURNAME, `${name}: the surname stays`);
  assert.equal(await value(page, "first_name"), FIRST_NAME, `${name}: the given name stays`);
  assert.equal(await value(page, "date_of_birth"), BORN, `${name}: the date of birth stays`);
  assert.equal(await value(page, "email"), "beatriz@example.org", `${name}: the e-mail stays`);
  const chosen = await page.locator("select[name=category] option:checked").textContent();
  assert.equal(chosen, "Leitor", `${name}: the new category is chosen`);
  assert.equal(await page.locator("input[name=category_name]").count(), 0, `${name}: the first-category part is gone`);

  // Step 2. Save: the record opens with the focus in the empty checkout field.
  await Promise.all([
    page.waitForURL(/\/equipe\/leitores\/\d+\?novo=1$/),
    page.getByRole("button", { name: "Save", exact: true }).click(),
  ]);
  assert.ok((await notices(page)).some((text) => /Patron registered/.test(text)), `${name}: the record says the patron was registered`);
  await until(page, async () => (await focus(page)).id === "checkout-barcode", "the focus in the checkout field");
  assert.deepEqual(await focus(page), { id: "checkout-barcode", value: "" }, `${name}: the checkout field is ready`);
  const record = new URL(page.url()).pathname;

  // Step 3. The first loan, without going back to the list.
  await page.keyboard.type(ITEM, { delay: 2 });
  await page.keyboard.press("Enter");
  await until(page, async () => (await notices(page)).some((text) => text.includes(ITEM)), `${ITEM} lent`);
  assert.equal(await page.locator(".pending-code, .codes-refused").count(), 0, `${name}: the loan needed no confirmation`);
  assert.equal(new URL(page.url()).pathname.startsWith(record), true, `${name}: still on the record`);

  // Step 4. The same person again: a warning before saving, with the existing record.
  await page.goto(`${base}/equipe/leitores/novo`);
  await typePatron(page, "900102");
  await page.selectOption("select[name=category]", { label: "Leitor" });
  await page.getByRole("button", { name: "Save", exact: true }).click();
  const warning = page.locator(".patron-duplicates");
  await until(page, async () => (await warning.count()) > 0, "the duplicate warning");
  assert.match(await warning.textContent(), /One patron on file/, `${name}: the warning counts the match`);
  assert.equal(await warning.locator("a").getAttribute("href"), record, `${name}: the warning opens the existing record`);
  assert.equal(await value(page, "cardnumber"), "900102", `${name}: what was typed stays`);

  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const { patrons } = db.prepare("SELECT count(*) AS patrons FROM patrons").get();
  const { loans } = db.prepare("SELECT count(*) AS loans FROM loans").get();
  db.close();
  assert.equal(patrons, 1, `${name}: the warning saved nothing`);
  assert.equal(loans, 1, `${name}: the first loan was made`);
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  try {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base, dir);
    } finally {
      await browser.close();
    }
    console.log(`${name}: from a new installation to the first loan, nothing typed lost, and the duplicate warned`);
  } finally {
    // The server writes its index as it stops; remove the folder after it exits.
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
