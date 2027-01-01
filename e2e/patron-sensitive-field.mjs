// SPDX-License-Identifier: GPL-3.0-or-later
// A field of sensitive data by keyboard (docs/specs/circulation/patron-attributes.md, items 28
// and 29): Enter in a field saves and shows nothing, "Show" opens the page in the value, with
// what was typed, and saving without asking keeps what is covered.
//
// Usage: node patron-sensitive-field.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node patron-sensitive-field.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

const dir = mkdtempSync(join(tmpdir(), "elzevir-sensitive-field-"));
writeFileSync(join(dir, "elzevir.lock"), "");
const password = "synthetic-admin-password";
execFileSync(
  binary,
  ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation"],
  { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
);
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO branches (id, name) VALUES (1, 'Central');
  INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
  INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
    VALUES (1, '00012345', 'Fictícia', 1, 1, '2026-01-20', '2099-01-20');
  INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown, searchable, purpose)
    VALUES (1, 'Necessidade', 1, 0, 0, 0, 0, 0, 'Para deixar o térreo livre');
  INSERT INTO patron_field_values (patron_id, field_id, text) VALUES (1, 1, 'Cadeira de rodas');
  INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT id, 'sensitive_patron_data' FROM staff_accounts WHERE login = 'admin';
`);db.close();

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

async function walk(name) {
  const browser = await playwright[name].launch();
  const page = await (await browser.newContext()).newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(`${base}/equipe/login`);
  await page.fill('[name="login"]', "admin");
  await page.fill('[name="password"]', password);
  await Promise.all([page.waitForURL(/\/equipe(?!\/login)/), page.keyboard.press("Enter")]);

  const address = `${base}/equipe/leitores/1/editar`;
  const value = page.locator('[name="extra.1.0"]');
  const show = page.getByRole("button", { name: /^Show what is in “Necessidade”/ });
  const enter = async (locator) => {
    await locator.focus();
    await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  };
  await page.goto(address);
  assert.equal(await value.count(), 0, name);
  assert.ok(!(await page.content()).includes("Cadeira"), name);

  // Enter saves and shows nothing.
  await page.fill('[name="surname"]', "Inventada");
  await enter(page.locator('[name="surname"]'));
  assert.match(page.url(), /saved=1$/, name);
  assert.equal(await value.count(), 0, name);

  // "Show" opens in the value and keeps what was typed.
  await page.fill('[name="surname"]', "Fictícia");
  await enter(show);
  assert.equal(await value.inputValue(), "Cadeira de rodas", name);
  assert.equal(await page.evaluate(() => document.activeElement.name), "extra.1.0", name);
  assert.equal(await page.inputValue('[name="surname"]'), "Fictícia", name);
  await enter(value);
  assert.match(page.url(), /saved=1$/, name);
  assert.ok(await show.isVisible(), name);

  // It was not lost in any of the two saves, and a phone shows it all.
  await page.setViewportSize({ width: 375, height: 800 });
  await enter(show);
  assert.equal(await value.inputValue(), "Cadeira de rodas", name);
  const wider = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  assert.ok(wider <= 0, `${name}: ${wider}px wider than the screen`);
  assert.deepEqual(errors, [], name);
  await browser.close();
  console.log(`${name}: sensitive data shows only when asked, by keyboard`);
}

try {
  for (const name of browsers) await walk(name);
} finally {
  const gone = once(server, "exit");
  server.kill();
  await gone;
  rmSync(dir, { recursive: true, force: true });
}
