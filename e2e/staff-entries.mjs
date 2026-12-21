// SPDX-License-Identifier: GPL-3.0-or-later
// No staff entry without a destination (docs/UI_BIBFRAME_INTERACTION_SPEC.md, §22 items 16
// and 17; evolution roadmap item W1-2). By keyboard only: the Administration module of the
// home opens its page, the Circulation module its hub page and that page its screens and the
// other hubs (item 19, W1-5b), Alt+L opens the library's lists, "Show all" and the "Go to" scope
// find a screen by a word (item 18, W1-5c), and an address nothing answers shows the not-found
// page with the focus in the header's field.
//
// Usage: node staff-entries.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node staff-entries.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-entries-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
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

const focused = (page) => page.evaluate(() => document.activeElement?.id ?? "");

async function check(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US" });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // The Administration module, reached and opened by keyboard.
  const module = page.locator('a.module-card[href="/equipe/admin"]');
  await module.focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/admin`);
  await page.locator("main h1").waitFor();
  assert.equal(await page.locator("main h1").textContent(), "Administration", name);
  assert.ok((await page.locator("main .hub-section a").count()) >= 3, `${name}: the administration screens`);
  assert.equal(await focused(page), "bar-query", `${name}: the focus on the Administration page`);
  // Each screen it lists opens.
  for (const href of await page.locator("main .hub-section a").evaluateAll((links) => links.map((link) => link.getAttribute("href")))) {
    const answer = await context.request.get(`${base}${href}`, { headers: { Accept: "text/html" } });
    assert.equal(answer.status(), 200, `${name}: ${href}`);
  }

  // A hub page by keyboard (§22 item 19, W1-5b): from the home, the Circulation module opens
  // its page; "Do now" comes first, and its first entry opens the check-in desk.
  await page.goto(`${base}/equipe`);
  await page.locator('main a[href="/equipe/modulo/circulacao"]').first().focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/modulo/circulacao`);
  assert.equal(await page.locator("main h1").textContent(), "Circulation", name);
  assert.equal(await page.locator("main .hub-section h2").first().textContent(), "Do now", name);
  assert.equal(await focused(page), "bar-query", `${name}: the focus on the hub page`);
  await page.locator("main .hub-section a").first().focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/circulacao/devolucao`);
  // Every other hub is one step away, by the line under the sections.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator('main .hub-others a[href="/equipe/modulo/catalogo"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/modulo/catalogo`);
  assert.equal(await page.locator("main h1").textContent(), "Catalog", name);

  // Alt+L opens the lists from any staff page, a text field included.
  assert.equal(await focused(page), "bar-query", name);
  await page.keyboard.press("Alt+KeyL");
  await page.waitForURL(`${base}/equipe/listas`);

  // The system map and "Go to" (§22 item 18, W1-5c): "Show all" opens the map with the focus
  // in its filter, a word typed there opens the one screen it names, and the bar's "Go to"
  // scope does the same from any page. Alt+M is not bound until the browser and screen
  // reader check, so the scope is chosen as any other without a letter.
  await page.goto(`${base}/equipe`);
  await page.locator('main a.sub-action[href="/equipe/mapa"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/mapa`);
  assert.equal(await page.locator("main h1").textContent(), "System map", name);
  assert.equal(await focused(page), "map-query", `${name}: the focus on the map`);
  await page.keyboard.type("feriado");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/admin/calendario**`);
  await page.goto(`${base}/equipe/modulo/catalogo`);
  await page.locator('#staff-bar label:has(input[name=escopo][value=ir])').click();
  await page.locator("#bar-query").fill("holiday");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/admin/calendario**`);

  // An address nothing answers: the page in the frame, ready for a search.
  const missing = await page.goto(`${base}/equipe/nao-existe`);
  assert.equal(missing.status(), 404, name);
  assert.equal(await page.locator("main h1").textContent(), "Nothing at this address", name);
  assert.equal(await focused(page), "bar-query", `${name}: the focus on the not-found page`);
  assert.ok(await page.locator("#staff-bar details.menu").first().isVisible(), `${name}: the full header`);
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base);
    } finally {
      await browser.close();
    }
    console.log(`${name}: the staff entries lead somewhere and the not-found page is ready for a search`);
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
