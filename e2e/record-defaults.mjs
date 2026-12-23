// SPDX-License-Identifier: GPL-3.0-or-later
// The values a new record starts with (docs/specs/catalog/record-creation.md, items 37 to
// 46; evolution roadmap item W3-15), by keyboard: kept from the form of a new family,
// marked in the next one until the cataloger passes by them, and replaced at the second
// press of the button.
//
// Usage: node record-defaults.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node record-defaults.mjs <elzevir binary> [browser ...]");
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

async function check(name, browser, base) {
  const context = await browser.newContext({ viewport: { width: 1366, height: 768 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("[name=login]", "admin");
  await page.fill("[name=password]", password);
  await page.press("[name=password]", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  const form = page.locator("form.new-record");
  const place = form.locator('[data-part="instance"] .form-field[data-change="Place"]');
  const open = async () => {
    await page.goto(`${base}/equipe/acervo`);
    await page.locator('[data-action="new-family"]').press("Enter");
    await form.waitFor();
  };
  const keep = form.locator('[data-action="keep-defaults"]');
  const answer = form.locator(".defaults-answer");

  // Kept from the form, which stays open and creates nothing.
  await open();
  await form.locator('[data-term="title"] input').first().fill(`Cartas do cais ${name}`);
  await place.locator("input").fill(`Recife ${name}`);
  await keep.press("Enter");
  // With two browsers the second one finds the set of the first.
  await answer.waitFor();
  if ((await keep.textContent()) === "Substituir os valores padrão") await keep.press("Enter");
  await page.waitForFunction(() => document.querySelector(".defaults-answer")?.textContent.startsWith("Guardados como valores padrão de Texto"));
  assert.equal(await place.locator("input").inputValue(), `Recife ${name}`);

  // The next record starts with it, marked until the cataloger passes by the field.
  await open();
  assert.equal(await place.locator("input").inputValue(), `Recife ${name}`);
  assert.equal(await form.locator('[data-term="title"] input').first().inputValue(), "");
  assert.equal((await place.locator(".inherited-mark").textContent()).trim(), "valor padrão");
  await place.locator("input").focus();
  await page.waitForFunction(() => !document.activeElement.closest(".form-field").hasAttribute("data-inherited"));
  // Nothing was typed, so closing asks nothing.
  await form.locator('[data-action="cancel-new"]').press("Enter");
  await form.waitFor({ state: "detached" });

  // Changing the set: the first press asks, the second replaces.
  await open();
  await place.locator("input").fill(`Olinda ${name}`);
  await keep.press("Enter");
  await page.waitForFunction(() => /já tem valores padrão/.test(document.querySelector(".defaults-answer")?.textContent));
  assert.equal(await keep.textContent(), "Substituir os valores padrão");
  assert.ok(await keep.evaluate((button) => button === document.activeElement), `${name}: the focus stays on the button`);
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelector(".defaults-answer")?.textContent.startsWith("Guardados"));

  // The page of the sets, from the Administration hub.
  await page.goto(`${base}/equipe/admin`);
  await page.getByRole("link", { name: "Valores padrão do registro novo" }).first().press("Enter");
  await page.waitForURL(/valores-padrao/);
  await page.locator(".record-defaults-values", { hasText: `Olinda ${name}` }).waitFor();
  await context.close();
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-record-defaults-"));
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
