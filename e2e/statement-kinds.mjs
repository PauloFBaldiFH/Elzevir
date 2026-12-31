// SPDX-License-Identifier: GPL-3.0-or-later
// The kind of a number and of a provision (docs/specs/catalog/editing.md, items 59a and
// 59b), by keyboard: the printer and the number of a disc are saved in an edition and read
// again, and a row without its type is refused by its number, with the focus on it.
//
// Usage: node statement-kinds.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node statement-kinds.mjs <elzevir binary> [browser ...]");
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

// Chooses in a select as a person does with the keyboard: the letters, then the value.
async function choose(row, page, letters, wanted) {
  const type = row.getByLabel("Tipo", { exact: true });
  await type.focus();
  await page.keyboard.type(letters);
  assert.equal(await type.inputValue(), wanted);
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
  const title = `Disco fictício ${name}`;
  for (const part of ["work", "instance"]) {
    await form.locator(`[data-part="${part}"] .form-field[data-change="Title"] input`).first().fill(title);
  }
  const field = (property) => form.locator(`[data-part="instance"] .form-field[data-property="${property}"][data-change="Statements"]`);

  // The printer: the row asks its type, and where, by whom and when.
  const provision = field("provisionActivity");
  await provision.locator(".row-add").press("Enter");
  const printer = provision.locator(".form-row").first();
  assert.deepEqual(
    await printer.locator(".detail-line").evaluateAll((lines) => lines.map((line) => line.dataset.property)),
    ["place", "agent", "date"],
  );
  await choose(printer, page, "Fab", "Manufacture");
  await printer.locator('[data-property="agent"] .detail-value').fill("Gráfica Fictícia");

  // The number of the disc, and a second one without its type.
  const number = field("identifiedBy");
  for (const value of ["BR-ABC-12-00001", "123"]) {
    await number.locator(".row-add").press("Enter");
    await number.locator(".form-row").last().getByLabel("Número", { exact: true }).fill(value);
  }
  await choose(number.locator(".form-row").first(), page, "ISRC", "Isrc");
  const save = form.locator('button[type="submit"]').first();
  await save.press("Enter");
  const refused = number.locator(".field-error");
  await refused.waitFor();
  assert.equal(await refused.textContent(), "Linha 2: Escolha o tipo.");
  assert.ok(await number.locator(".form-row.invalid-row").last().evaluate((row) => row.contains(document.activeElement)), `${name}: the focus is on the refused row`);

  await number.locator(".form-row").last().locator('[data-action="remove-row"]').press("Enter");
  await save.press("Enter");
  await form.waitFor({ state: "detached" });

  // Read again: the block says the kind of each value.
  await page.goto(`${base}/equipe/acervo?q=${encodeURIComponent(title)}`);
  const text = await page.locator("main").innerText();
  for (const said of ["BR-ABC-12-00001", "ISRC", "Gráfica Fictícia", "Fabricação"]) {
    assert.ok(text.includes(said), `${name}: ${said} in ${text}`);
  }
  await context.close();
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-statement-kinds-"));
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
