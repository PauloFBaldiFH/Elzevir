// SPDX-License-Identifier: GPL-3.0-or-later
// What a MARC export leaves out (docs/specs/catalog/marc-left-out.md, items 7 to 11), by
// keyboard: the export menu of an edition says it when it opens, and leads to the page with
// the value, in MARC21 and in UNIMARC; the selection leads there too.
//
// Usage: node marc-left-out.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node marc-left-out.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

async function serve(dir) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--lang", "pt-BR", "--listen", "127.0.0.1:0", "--insecure-cookies"]);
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

// The search answers with the new family once the index took it in.
async function listed(page, base, title) {
  for (let turn = 0; turn < 40; turn += 1) {
    await page.goto(`${base}/equipe/acervo?q=${encodeURIComponent(title)}`);
    if ((await page.locator("details.family-focus").count()) > 0) return;
    await page.waitForTimeout(250);
  }
  assert.fail(`${title} is not in the listing: ${(await page.innerText("main")).slice(0, 400)}`);
}

async function check(name, browser, base) {
  const context = await browser.newContext({ viewport: { width: 1366, height: 768 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("[name=login]", "admin");
  await page.fill("[name=password]", password);
  await page.press("[name=password]", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  const form = page.locator("form.new-record");
  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').press("Enter");
  await form.waitFor();
  const title = `Gravação fictícia ${name}`;
  for (const part of ["work", "instance"]) {
    await form.locator(`[data-part="${part}"] .form-field[data-change="Title"] input`).first().fill(title);
  }
  // A duration has no place in the export yet; the title has.
  const duration = form.locator('[data-part="work"] .form-field[data-property="duration"][data-change="Statements"]');
  await duration.locator(".row-add").press("Enter");
  await duration.locator(".form-row input[type=text], .form-row textarea").first().fill("Uma hora e vinte");
  await form.locator('button[type="submit"]').first().press("Enter");
  await form.waitFor({ state: "detached" });

  await listed(page, base, title);
  const menu = page.locator("details.export-menu[data-left-out]").first();
  if (!(await menu.isVisible())) await page.locator("details.family-focus > summary").first().press("Enter");
  await menu.locator("summary").press("Enter");
  const lines = menu.locator(".left-out-line");
  await lines.nth(1).waitFor();
  const said = await lines.allTextContents();
  assert.match(said[0], /MARC21: não leva Duração/, `${name}: ${said}`);
  assert.match(said[1], /UNIMARC: não leva/, `${name}: ${said}`);
  assert.ok(!said.join(" ").includes("Título"), `${name}: ${said}`);

  await lines.first().locator("a").press("Enter");
  await page.waitForURL(/fora-do-marc/);
  const row = page.locator("tbody tr", { hasText: "Uma hora e vinte" });
  assert.match(await row.innerText(), /Obra\s+Duração\s+Uma hora e vinte/);
  await page.getByRole("link", { name: "UNIMARC" }).press("Enter");
  await page.waitForURL(/format=unimarc/);
  assert.equal(await page.locator('[aria-current="page"]', { hasText: "UNIMARC" }).count(), 1);
  assert.equal(await row.count(), 1);

  // The selected families lead to the same page.
  await listed(page, base, title);
  await page.locator("input.family-select").first().focus();
  await page.keyboard.press("Space");
  await page.locator("a.selection-left-out").press("Enter");
  await page.waitForURL(/fora-do-marc\?head=/);
  assert.equal(await row.count(), 1);
  await context.close();
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-marc-left-out-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base);
      console.log(`${name}: passed`);
    } finally {
      await browser.close();
    }
  }
} finally {
  const gone = new Promise((resolve) => server.once("close", resolve));
  server.removeAllListeners("exit");
  server.kill();
  await gone;
  rmSync(dir, { recursive: true, force: true });
}
