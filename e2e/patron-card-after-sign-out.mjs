// SPDX-License-Identifier: GPL-3.0-or-later
// Nothing of a patron stays in the browser (docs/specs/circulation/lgpd.md, items 17 and
// 18; evolution roadmap item W1-17). A real browser opens a patron record, signs out and
// goes "back": the record must not come back, from the HTTP cache or from the page cache.
// This is the Pass 3 browser probe that showed the record after signing out, with its
// finding turned into assertions.
//
// Usage: node patron-card-after-sign-out.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node patron-card-after-sign-out.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

// A fictional patron: no real person has this name and card number.
const CARD = "900001";
const SURNAME = "Fictícia";
const FIRST_NAME = "Ana";

const dir = mkdtempSync(join(tmpdir(), "elzevir-sign-out-"));
writeFileSync(join(dir, "elzevir.lock"), "");
const password = "synthetic-admin-password";
execFileSync(
  binary,
  ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
  { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
);
// The form needs a library and a category to choose; the patron is enrolled on screen.
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO branches (id, name) VALUES (1, 'Central');
  INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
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

async function signIn(page) {
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
}

/** Enrols the patron on the staff form, once, and returns the address of the record. */
async function enrol(browser) {
  const page = await browser.newPage();
  await signIn(page);
  await page.goto(`${base}/equipe/leitores/novo`);
  await page.fill("input[name=cardnumber]", CARD);
  await page.fill("input[name=surname]", SURNAME);
  await page.fill("input[name=first_name]", FIRST_NAME);
  await page.selectOption("select[name=branch]", "1");
  await page.selectOption("select[name=category]", "1");
  await Promise.all([
    page.waitForURL(/\/equipe\/leitores\/\d+(\/editar|\?novo=1)/),
    page.locator("form:has(input[name=cardnumber]) button[type=submit]").first().click(),
  ]);
  const record = new URL(page.url()).pathname.replace(/\/editar$/, "");
  await page.close();
  return record;
}

const shows = async (page) => {
  const html = await page.content();
  return html.includes(SURNAME) || html.includes(CARD);
};

async function check(browser, name, record) {
  const context = await browser.newContext();
  const page = await context.newPage();
  await signIn(page);

  const opened = await page.goto(`${base}${record}`);
  assert.equal(opened.status(), 200, name);
  assert.equal((await opened.allHeaders())["cache-control"], "no-store", `${name}: the record's policy`);
  assert.ok(await shows(page), `${name}: the record shows the patron while signed in`);
  await page.goto(`${base}/equipe/acervo`);

  // Sign out through the operator's menu, as a person does.
  const left = page.waitForResponse((r) => new URL(r.url()).pathname === "/equipe/logout");
  await page.click("#staff-bar .user-chip");
  await page.click("#staff-bar form[action='/equipe/logout'] button");
  const out = await left;
  assert.equal((await out.allHeaders())["clear-site-data"], '"cache"', `${name}: signing out clears the cache`);
  await page.waitForURL(`${base}/equipe/login`);

  // "Back", as far as the history goes: the record never comes back.
  for (let step = 1; step <= 4; step++) {
    await page.goBack().catch(() => {});
    await page.waitForLoadState("load");
    assert.ok(!(await shows(page)), `${name}: "back" ${step} shows the patron at ${page.url()}`);
  }
  // Asking for the record again leads to the sign-in page.
  await page.goto(`${base}${record}`);
  assert.match(page.url(), /\/equipe\/login$/, name);
  assert.ok(!(await shows(page)), `${name}: the sign-in page shows the patron`);
  await context.close();
}

try {
  let record;
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      record ??= await enrol(browser);
      await check(browser, name, record);
      console.log(`${name}: the patron record does not come back after signing out`);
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
