// SPDX-License-Identifier: GPL-3.0-or-later
// "More details" of the OPAC record and the form behind it (docs/specs/opac/
// search-and-record.md, item 7b; docs/specs/catalog/thesis.md), by keyboard: a second summary
// and a duration typed in the form show on the staff record and on the OPAC, where the
// disclosure opens with Enter and reaches no wider than the screen.
//
// Usage: node more-details.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node more-details.mjs <elzevir binary> [browser ...]");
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
  const statements = (property) =>
    form.locator(`[data-part="work"] .form-field[data-property="${property}"][data-change="Statements"]`);
  const typed = async (property, text) => {
    await statements(property).locator(".row-add").press("Enter");
    await statements(property).locator('.form-row input[type="text"], .form-row textarea').first().fill(text);
  };
  await typed("duration", "80 min");
  await typed("summary", "O segundo resumo.");
  await form.locator('[data-part="work"] [data-change="Summary"] textarea').fill("O primeiro resumo.");
  await form.locator('button[type="submit"]').first().press("Enter");
  await form.waitFor({ state: "detached" });

  await listed(page, base, title);
  const id = await page.locator("[data-left-out]").first().getAttribute("data-left-out");
  const record = `${base}/record/${id.match(/instancia\/(\d+)/)[1]}`;
  for (const width of [1366, 360]) {
    await page.setViewportSize({ width, height: 768 });
    await page.goto(record);
    const details = page.locator("details.more-details");
    assert.equal(await details.getAttribute("open"), null, `${name}: it starts closed`);
    await details.locator("summary").focus();
    await page.keyboard.press("Enter");
    assert.match(await details.innerText(), /Mais detalhes\s+Duração\s+80 min/i, name);
    const summary = await page.locator(".field-row", { hasText: "O primeiro resumo." }).first().innerText();
    assert.match(summary, /Resumo\s+O primeiro resumo\.\s+O segundo resumo\./i, name);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    assert.ok(wide <= 0, `${name}: ${wide}px too wide at ${width}`);
  }
  await context.close();
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-more-details-"));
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
