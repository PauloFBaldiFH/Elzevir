// SPDX-License-Identifier: GPL-3.0-or-later
// Publishing and rolling back an author table section from the catalog settings
// (docs/specs/catalog/call-number.md, section 19; roadmap CN-04d). A file is reviewed,
// then published from that review; a second version replaces it; the first is selected
// again after a confirmation that can be cancelled; and a review made before another
// change is refused with its reason. Each browser works on its own new section.
//
// Usage: node call-number-publish.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node call-number-publish.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const PAGE = "/equipe/admin/catalogo";

/** An administrator and an invented startup table; no records are needed. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-call-publish-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  writeFileSync(join(dir, "authors.txt"), "Sa 100\n");
  writeFileSync(join(dir, "elzevir.toml"), "[call_number]\nauthor_table = 'authors.txt'\n");
  return dir;
}

/** The latest (revision, version) of `section`. */
function selected(dir, section) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const row = db.prepare("SELECT revision, version FROM author_table_events WHERE section = ? ORDER BY revision DESC LIMIT 1").get(section);
  db.close();
  return row ? [row.revision, row.version] : null;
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

async function until(page, found, what) {
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

/** Open the upload panel and choose `rows` as a printed-rows file for `section`. */
async function prepare(page, base, section, rows, isNew) {
  await page.goto(`${base}${PAGE}`);
  await page.locator("#table-preview > summary").click();
  const panel = page.locator("#table-preview");
  await panel.locator("input[type=file]").setInputFiles({ name: "authors.txt", mimeType: "text/plain", buffer: Buffer.from(rows) });
  // Printed rows, one entry and number per line.
  await panel.locator("select[name=delimiter]").selectOption("");
  await panel.locator("select[name=section]").selectOption(isNew ? "+" : section);
  if (isNew) await panel.locator("input[name=new_section]").fill(section);
  await panel.locator("input[name=source]").fill("Synthetic list");
  await panel.locator("input[name=edition]").fill(isNew ? "1" : "2");
  await panel.locator("select[name=system]").selectOption(isNew ? "" : "cutter_sanborn");
  await panel.locator("button[data-review]").click();
  const go = panel.locator("[data-publish-go]");
  await until(page, () => go.isVisible(), `the review of ${section}: ` + await panel.locator("[role=status]").textContent().catch(() => ""));
  assert.match(await panel.locator("[role=status]").textContent(), /Review ready/);
  assert.ok(await go.evaluate((button) => button === document.activeElement), "focus on Publish after the review");
  return go;
}

/** Saves a layout named like its section, with the short PHA rule. */
async function profile(page, base, section) {
  await page.goto(base + PAGE);
  const form = page.locator("form.call-profile").last();
  await form.locator("xpath=..").evaluate((details) => { details.open = true; });
  await form.locator("input[name=name]").fill(section);
  await form.locator("select[name=table_name]").selectOption(section);
  await form.locator("select[name=digits]").selectOption("pha_two");
  await form.locator("input[name=layout]").fill("{notation}");
  await form.locator("button[name=action][value=create]").click();
  await page.waitForURL((url) => url.searchParams.get("feito") === "salvo", { timeout: 15000 });
}

/** The page reloaded and shows `revision` with `version` as the one in use. */
async function published(page, section, revision, version) {
  const versions = page.locator(".table-versions");
  await until(page, async () => (await versions.locator("caption").textContent()).trim().endsWith(`revision ${revision}`), `revision ${revision} of ${section} on the page`);
  assert.match(await page.locator(".codes-alert[role=status]").textContent(), /author table section changed/);
  assert.equal(await versions.getAttribute("data-versions"), section);
  const inUse = versions.locator("tbody tr").filter({ hasText: "Generation reads this version" });
  assert.equal(Number.parseInt(await inUse.locator("td").first().textContent(), 10), version);
}

async function run(name, browser, base, dir) {
  const section = `${name}-pha`;
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // A new named section, then a second version of it.
  await (await prepare(page, base, section, "Sa 300\nSo 310\n", true)).click();
  await published(page, section, 1, 1);
  assert.deepEqual(selected(dir, section), [1, 1]);
  // A profile with the short PHA rule reads the section: declaring the next version as
  // Cutter-Sanborn is advised beside the question, in the form and before a rollback.
  await profile(page, base, section);
  const second = await prepare(page, base, section, "Sa 400\nSo 410\n", false);
  const advice = page.locator("#table-preview [data-misfit-text]");
  assert.ok(await advice.isVisible(), "the review advises before publishing");
  assert.match(await advice.textContent(), new RegExp(`Cutter-Sanborn.*${section}`));
  await second.click();
  await published(page, section, 2, 2);
  assert.deepEqual(selected(dir, section), [2, 2]);
  const versions = page.locator(".table-versions");
  assert.match(await versions.textContent(), /Generation reads this version/);
  const systems = await versions.locator("tbody tr td:nth-child(4)").allTextContents();
  assert.deepEqual(systems, ["Cutter-Sanborn", "Not declared"], "each version keeps the system declared for it");

  const summary = page.locator("#call-profiles details", { has: page.locator(`input[name=name][value="${section}"]`) }).locator("summary").first();
  assert.match(await summary.textContent(), /check the author table number/);
  assert.equal(await page.locator(".inspection-results > .digits-misfit").count(), 1);

  // Selecting the first version again asks once; Cancel changes nothing.
  const again = versions.locator('button[data-rollback="1"]');
  await again.click();
  const confirm = versions.locator("[data-go]");
  assert.ok(await confirm.evaluate((button) => button === document.activeElement), "focus on the confirmation");
  assert.match(await versions.locator("[data-confirm-text]").textContent(), /Version 1: .*keep their call numbers/);
  assert.ok(await versions.locator("[data-misfit-text]").isHidden(), "version 1 declares nothing to compare");
  await versions.locator("[data-cancel]").click();
  assert.ok(await again.evaluate((button) => button === document.activeElement), "focus back on the version");
  assert.deepEqual(selected(dir, section), [2, 2]);
  await again.click();
  await confirm.click();
  await published(page, section, 3, 1);
  assert.deepEqual(selected(dir, section), [3, 1]);

  // A review made before another change is refused with its reason, and nothing changes.
  const go = await prepare(page, base, section, "Sa 500\nSo 510\n", false);
  const other = await context.newPage();
  await other.goto(`${base}${PAGE}?section=${section}#author-table`);
  await other.locator('.table-versions button[data-rollback="2"]').click();
  assert.match(await other.locator(".table-versions [data-misfit-text]").textContent(), /Cutter-Sanborn/);
  await other.locator(".table-versions [data-go]").click();
  await published(other, section, 4, 2);
  assert.deepEqual(selected(dir, section), [4, 2]);
  await page.bringToFront();
  await go.click();
  const status = page.locator("#table-preview [role=status]");
  await until(page, async () => /Nothing was published/.test(await status.textContent()), `${name}: the refusal`);
  assert.match(await status.textContent(), /changed after the comparison/);
  assert.ok(await status.evaluate((node) => node === document.activeElement), "focus on the refusal");
  assert.deepEqual(selected(dir, section), [4, 2]);
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await run(name, browser, base, dir);
      console.log(`${name}: published, replaced, rolled back after a confirmation, and refused a stale review with its reason`);
    } finally {
      await browser.close();
    }
  }
} finally {
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
