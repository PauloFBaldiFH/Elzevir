// SPDX-License-Identifier: GPL-3.0-or-later
// Two authorities that each have a record merge from the list of likely duplicates, by
// keyboard, and the dialog says what happens to the two records; then the one kept, which
// nothing names, is deleted with its record from the list of those
// (docs/specs/catalog/authority-merge.md, items 70 to 78).
//
// Usage: node authority-records.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node authority-records.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
/** Two spellings of one topic, a pair for each browser, each with a record. */
const spellings = (name) => [`Hortas de ${name}`, `HORTAS DE ${name.toUpperCase()}`];

/** A library whose only authorities are those of the records. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-records-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const subject = db.prepare("INSERT INTO subjects (kind, heading, identity) VALUES (1, ?, ?) RETURNING id");
  const node = db.prepare(
    `INSERT INTO authority_nodes (origin, agency, external_id, subject_id, projection, subject_version)
     VALUES ('marc21', 'FICTIONAL', ?, ?, '{}', 1)`,
  );
  for (const heading of browsers.flatMap(spellings)) node.run(heading, subject.get(heading, heading).id);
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

async function check(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US" });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  await page.goto(`${base}/equipe/acervo/autoridades/duplicadas`);
  const group = page.locator("li, section, tr").filter({ hasText: spellings(name)[0] });
  await group.locator('[data-action="merge-authority"]').first().press("Enter");
  const records = page.locator(".merge-form[data-to] .merge-records");
  await records.waitFor();
  assert.match(await records.innerText(), /^Both have an authority record\..*The merge can be undone\.$/);
  const answer = page.waitForResponse((response) => response.request().method() === "POST" && response.url().endsWith("/fundir"));
  await page.locator(".merge-form[data-to] .move-confirm").press("Enter");
  assert.equal((await answer).status(), 200, `${name}: two records merge`);

  await page.goto(`${base}/equipe/acervo/autoridades/sem-uso`);
  const link = page.locator('a[href="/equipe/acervo/autoridades/sem-uso?registro=sim"]');
  await link.focus();
  await Promise.all([page.waitForURL("**/sem-uso?registro=sim"), page.keyboard.press("Enter")]);
  const row = page.locator(".unused-authority").filter({ hasText: new RegExp(`hortas de ${name}`, "i") });
  assert.equal(await row.count(), 1, `${name}: the one kept is listed once`);
  await row.locator("button[name=one]").focus();
  await Promise.all([page.waitForURL("**/sem-uso?registro=sim&pagina=1&excluidas=1"), page.keyboard.press("Enter")]);
  await page.locator('.codes-saved[role="status"]').waitFor();
  assert.equal(await row.count(), 0, `${name}: gone with its record`);
  await page.setViewportSize({ width: 360, height: 740 });
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  assert.ok(wide <= 0, `${name}: the page fits a phone`);
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    await check(name, browser, base);
    await browser.close();
    console.log(`${name}: two authorities with a record merge, and the one kept is deleted with its record`);
  }
} finally {
  server.kill();
  await once(server, "exit");
  rmSync(dir, { recursive: true, force: true });
}
