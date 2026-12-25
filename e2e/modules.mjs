// SPDX-License-Identifier: GPL-3.0-or-later
// The page where the library switches its modules (docs/specs/operations/modules.md, items
// 21 to 26; evolution roadmap item W7-01): reached and used by keyboard from the
// Administration page, the focus on what the page answers, below the fixed header.
//
// Usage: node modules.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node modules.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-modules-password";
const PAGE = "/equipe/admin/modulos";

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
    server.on("exit", () => reject(new Error(`the server did not start:\n${output}`)));
  });
  return { server, base };
}

// The focused element, and whether nothing covers it. The browser gives the focus to the
// answer (`autofocus`) as it draws the page, which may be after the page is loaded.
const focus = async (page) => {
  await page.waitForFunction(() => document.activeElement !== document.body);
  return page.evaluate(() => {
    const at = document.activeElement;
    const { top, left } = at.getBoundingClientRect();
    return { text: at.textContent.trim(), seen: document.elementFromPoint(left + 5, top + 5) === at };
  });
};

async function walk(browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  // How many scopes of the search bar are the repository's.
  const scopes = async () => {
    await page.goto(`${base}/equipe`);
    const found = await page.locator('[value="repositorios"]').count();
    await page.goto(base + PAGE);
    return found;
  };
  // Follows the link or presses the button in focus, and waits for the page it brings.
  const enter = async (locator, address) => {
    await locator.focus();
    await page.keyboard.press("Enter");
    await page.waitForURL(base + address);
  };
  const switched = async (ask, before, press, after) => {
    await enter(page.getByRole("link", { name: ask }).and(page.locator('[href$="modulo=repository"]')), `${PAGE}?modulo=repository`);
    let answer = await focus(page);
    assert.match(answer.text, before);
    assert.ok(answer.seen, "no header over the preview");
    // The button is the next stop after what it does.
    await page.keyboard.press("Tab");
    const button = await page.evaluate(() => document.activeElement.textContent.trim());
    assert.match(button.replace(/[\u2068\u2069]/g, ""), press);
    await page.keyboard.press("Enter");
    await page.waitForURL(`${base}${PAGE}?feito=repository`);
    answer = await focus(page);
    assert.match(answer.text.replace(/[\u2068\u2069]/g, ""), after);
    assert.ok(answer.seen, "no header over the answer");
  };

  await page.goto(`${base}/equipe/admin`);
  await enter(page.locator(`main a[href="${PAGE}"], #content a[href="${PAGE}"]`).first(), PAGE);
  assert.ok((await scopes()) > 0, "the bar searches the repository");
  await switched(/^Switch off/, /^Before switching off/, /^Switch off: Digital repository$/, /is off\.$/);
  assert.equal(await scopes(), 0, "the bar says nothing of it");
  await switched(/^Switch on/, /^Before switching on/, /^Switch on: Digital repository$/, /is on\.$/);
  assert.ok((await scopes()) > 0, "the scope is back");
  await enter(page.locator(`a[href="${PAGE}/historico"]`), `${PAGE}/historico`);
  await page.getByText("switched off").waitFor();
  await page.close();
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-modules-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(browser, base);
    console.log(`${name}: ${PAGE} passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
