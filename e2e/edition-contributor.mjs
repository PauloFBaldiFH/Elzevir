// SPDX-License-Identifier: GPL-3.0-or-later
// Who contributed to one edition alone (docs/specs/catalog/authorities.md, items 90 to 95):
// with the edition in focus, "+ Authority" offers it first; the link goes to it and to no
// other, the canvas ties the authority to it with the role, and the unlink dialog lists the
// edition and takes only its link away.
//
// Usage: node edition-contributor.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node edition-contributor.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

/** A fictional Work with two editions. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-edition-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO works (id, title, sort_key) VALUES (900, 'Caminho da memoria', 'caminho da memoria');
    INSERT INTO instances (id, work_id, title, edition, date) VALUES
      (901, 900, 'Caminho da memoria', '1. ed.', '1990'), (902, 900, 'Caminho da memoria', '2. ed.', '2001');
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

async function check(name, browser, base, dir) {
  const page = await browser.newPage();
  page.setDefaultTimeout(15000);
  await page.goto(`${base}/equipe/login`);
  await page.locator("input[name=login]").fill("admin");
  await page.locator("input[name=password]").fill(password);
  await Promise.all([page.waitForURL((url) => !url.pathname.endsWith("/login")), page.keyboard.press("Enter")]);

  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const named = () =>
    db.prepare("SELECT c.instance_id AS edition, a.heading, t.code AS role FROM instance_contributions c JOIN agents a ON a.id = c.agent_id LEFT JOIN terms t ON t.id = c.role").all()
      .map((row) => `${row.edition} ${row.heading} ${row.role}`);

  const open = async () => {
    await page.goto(`${base}/equipe/acervo`);
    const family = page.locator("details.family-focus").first();
    if (!(await family.evaluate((element) => element.open))) await family.locator("summary").first().click();
    await page.locator('.card-instance[data-node="i902"]').waitFor();
  };
  await open();
  const second = page.locator('.card-instance[data-node="i902"]');
  await second.focus();
  await page.keyboard.press("Enter");
  await page.locator('.card-instance.focused[data-node="i902"]').waitFor();
  await page.locator('[data-action="link-authority"]:visible').first().click();
  const form = page.locator("form.record-form[data-endpoint*='/autoridades']");
  await form.waitFor();
  assert.match(await form.getAttribute("data-endpoint"), /instancia=902$/, `${name}: the edition in focus is offered first`);
  assert.equal(await form.locator(".link-instance select").inputValue(), "902", `${name}: and chosen in the list`);
  await form.locator("select:has(option[value=person])").selectOption("person");
  await form.locator("select:has(option[value=edition_contribution])").selectOption("edition_contribution");
  const typed = form.locator("input:visible");
  await typed.nth(0).fill("Ramos, Ana");
  await typed.nth(1).fill("ill");
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Control+Enter")]);
  assert.deepEqual(named(), ["902 Ramos, Ana ill"], `${name}: only the edition in focus has it`);

  await open();
  assert.match(await second.getAttribute("data-parent"), /^w900 a\d+$/, `${name}: its block is tied to the edition`);
  assert.match(await second.getAttribute("data-cord-label"), /\|illustrator$/, `${name}: with the role`);
  assert.equal(await page.locator('.card-instance[data-node="i901"]').getAttribute("data-parent"), "w900", `${name}: and not to the other`);

  await page.locator('[data-action="unlink-authority"]:visible').first().click();
  const dialog = page.locator("dialog.move-dialog[open]");
  await dialog.locator('input[name=edition][value="902"]:checked').waitFor();
  assert.equal(await dialog.locator("input[name=work]").count(), 0, `${name}: the Work does not name it`);
  await dialog.locator('input[name=edition]').focus();
  await page.keyboard.press("Space");
  assert.ok(await dialog.locator(".move-confirm").isDisabled(), `${name}: nothing chosen, nothing to unlink`);
  await page.keyboard.press("Space");
  await dialog.locator(".move-confirm").focus();
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  assert.deepEqual(named(), [], `${name}: the edition let it go`);
  db.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: a contributor is linked to one edition, shown with its role and unlinked from it alone`);
  } finally {
    await browser.close();
    // The server writes its index as it stops; the folder goes after it exits.
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
