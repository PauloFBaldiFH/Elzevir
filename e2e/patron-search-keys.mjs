// SPDX-License-Identifier: GPL-3.0-or-later
// The patron list by keyboard (docs/specs/circulation/patrons.md, item 10; evolution
// roadmap item W1-20). With 60 patrons found, Down from the search field reaches the
// first patron, Down and Up walk the list, the next page is a link, and on it the 51st
// patron is one Down away and opens with Enter. The Pass 3 finding was six Tab presses to
// the first patron and no way to the 51st.
//
// Usage: node patron-search-keys.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node patron-search-keys.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

const dir = mkdtempSync(join(tmpdir(), "elzevir-patron-keys-"));
writeFileSync(join(dir, "elzevir.lock"), "");
const password = "synthetic-admin-password";
execFileSync(
  binary,
  ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation"],
  { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
);
// Sixty fictional patrons named Costa: one full page and ten on the next.
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO branches (id, name) VALUES (1, 'Central');
  INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
  WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 60)
  INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
  SELECT 'K' || i, 'Costa', printf('Leitor %03d', i), 1, 1, '2026-01-31', '2027-01-31' FROM n;
`);
db.close();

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

const focused = (page) => page.evaluate(() => document.activeElement?.textContent?.trim() ?? "");

/** Names suggested while typing (docs/specs/interface/bar-suggestions.md, items 16 to 19). */
async function suggestions(page, name) {
  const options = page.locator("#bar-suggestions [role=option]");
  const field = page.locator("#patron-query");
  // The list below stays out of the way of the arrows while the suggestions are open.
  await page.goto(`${base}/equipe/leitores?q=costa`);
  await field.fill("");
  await field.pressSequentially("costa 01", { delay: 20 });
  await options.first().waitFor();
  assert.equal(await options.count(), 10, name);
  assert.match(await options.first().textContent(), /Costa, Leitor 010 *K10 · Leitor$/, name);
  assert.equal(await field.getAttribute("role"), "combobox", name);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  assert.match(await page.locator('#bar-suggestions [aria-selected="true"]').textContent(), /Leitor 011/, name);
  assert.equal(await page.evaluate(() => document.activeElement?.id), "patron-query", `${name}: the focus stays in the field`);
  await page.keyboard.press("Escape");
  assert.equal(await options.count(), 0, name);
  assert.equal(await field.inputValue(), "costa 01", `${name}: Esc keeps the text`);
  await page.keyboard.press("ArrowDown");
  assert.equal(await focused(page), "Costa, Leitor 001", `${name}: with the suggestions closed, Down goes to the list`);

  // Enter with nothing marked sends the text; with a mark it opens the patron.
  await field.fill("");
  await field.pressSequentially("leitor 02", { delay: 20 });
  await options.first().waitFor();
  await Promise.all([page.waitForURL(/q=leitor\+02/), page.keyboard.press("Enter")]);
  await field.fill("");
  await field.pressSequentially("leitor 033", { delay: 20 });
  await options.first().waitFor();
  await page.keyboard.press("ArrowDown");
  await Promise.all([page.waitForURL(/\/equipe\/leitores\/\d+$/), page.keyboard.press("Enter")]);
  assert.match(await page.content(), /Leitor 033/, name);

  // A card read over a marked suggestion is sent whole and opens its own patron.
  await page.goto(`${base}/equipe/leitores`);
  await field.pressSequentially("costa", { delay: 20 });
  await options.first().waitFor();
  await page.keyboard.press("ArrowDown");
  await field.evaluate((input) => input.select());
  await page.keyboard.type("K58");
  await Promise.all([page.waitForURL(/\/equipe\/leitores\/\d+$/), page.keyboard.press("Enter")]);
  assert.match(await page.content(), /Leitor 058/, `${name}: the reading is whole`);
}

async function check(browser, name) {
  const page = await browser.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  await suggestions(page, name);
  await page.goto(`${base}/equipe/leitores?q=costa`);
  await page.focus("#patron-query");
  assert.match(await page.textContent(".patron-toolbar [role=status]"), /1 to 50 of 60/, name);
  await page.keyboard.press("ArrowDown");
  assert.equal(await focused(page), "Costa, Leitor 001", `${name}: Down from the field`);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  assert.equal(await focused(page), "Costa, Leitor 003", `${name}: Down twice more`);
  await page.keyboard.press("ArrowUp");
  assert.equal(await focused(page), "Costa, Leitor 002", `${name}: Up`);
  for (let step = 0; step < 60; step++) await page.keyboard.press("ArrowDown");
  assert.equal(await focused(page), "Costa, Leitor 050", `${name}: Down stops at the last of the page`);

  // The next page, then the 51st by Down from the field and Enter.
  await Promise.all([page.waitForURL(/pagina=2/), page.click(".patron-pages a[rel=next]")]);
  assert.match(await page.textContent(".patron-toolbar [role=status]"), /51 to 60 of 60/, name);
  await page.focus("#patron-query");
  await page.keyboard.press("ArrowDown");
  assert.equal(await focused(page), "Costa, Leitor 051", `${name}: the 51st`);
  await Promise.all([page.waitForURL(/\/equipe\/leitores\/\d+$/), page.keyboard.press("Enter")]);
  assert.match(await page.content(), /Leitor 051/, `${name}: Enter opens the 51st`);
  await page.close();
}

try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(browser, name);
      console.log(`${name}: the patron list is walked by keyboard and the 51st patron opens`);
    } finally {
      await browser.close();
    }
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
