// SPDX-License-Identifier: GPL-3.0-or-later
// The page of an authority (docs/specs/catalog/authorities.md, items 105 to 111): a new one
// is made by keyboard from the search that did not find it, its page keeps what is typed
// after a refusal, leaving with something typed asks first, and the search finds it by
// another of its names.
//
// Usage: node authority-page.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node authority-page.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

/** A library with no record. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-authority-"));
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

async function check(name, browser, base) {
  const page = await browser.newPage();
  page.setDefaultTimeout(15000);
  await page.goto(`${base}/equipe/login`);
  await page.locator("input[name=login]").fill("admin");
  await page.locator("input[name=password]").fill(password);
  await Promise.all([page.waitForURL((url) => !url.pathname.endsWith("/login")), page.keyboard.press("Enter")]);

  // From the search that did not find it, with the name already typed.
  await page.goto(`${base}/equipe/acervo/autoridades?q=Ramos%2C+Ana`);
  await page.locator('a[href^="/equipe/acervo/autoridades/nova"]').focus();
  await Promise.all([page.waitForURL("**/nova?nome=*"), page.keyboard.press("Enter")]);
  const heading = page.locator("#authority-heading");
  assert.equal(await heading.inputValue(), "Ramos, Ana", `${name}: the name came along`);
  assert.ok(await heading.evaluate((field) => field === document.activeElement), `${name}: and has the focus`);

  // A topic has no profession: nothing typed is lost.
  await page.locator("#authority-class").selectOption("topic");
  await page.locator("#authority-variants").fill("Aninha\nRamos, A.");
  await page.locator("#authority-occupation").fill("Ilustradora");
  await page.locator(".authority-page-form button[type=submit]").click();
  await page.locator(".form-error[role=alert]").waitFor();
  assert.equal(await page.locator("#authority-variants").inputValue(), "Aninha\nRamos, A.", `${name}: kept after the refusal`);
  await page.locator("#authority-class").selectOption("person");
  await page.locator(".authority-page-form button[type=submit]").focus();
  await Promise.all([page.waitForURL("**/ficha?salvo=1"), page.keyboard.press("Enter")]);
  assert.equal((await page.locator("h1").innerText()).trim(), "Ramos, Ana");
  assert.equal(await page.locator("#authority-occupation").inputValue(), "Ilustradora");
  const address = page.url();

  // Leaving with something typed asks first; with nothing typed it does not.
  let asked = 0;
  page.on("dialog", (dialog) => {
    asked += 1;
    dialog.accept().catch(() => {});
  });
  await page.goto(`${base}/equipe/acervo/autoridades`);
  assert.equal(asked, 0, `${name}: nothing typed, nothing asked`);
  await page.goto(address);
  await page.locator("#authority-staff").click();
  await page.keyboard.type("Conferir");
  await page.goto(`${base}/equipe/acervo/autoridades`);
  assert.equal(asked, 1, `${name}: asked before leaving`);

  // A relation is added by keyboard, shows on both pages, and its circle is refused.
  await page.goto(`${base}/equipe/acervo/autoridades/nova?nome=Artistas+da+casa`);
  await page.locator("#authority-class").selectOption("topic");
  await Promise.all([page.waitForURL("**/ficha?salvo=1"), page.locator(".authority-page-form button[type=submit]").click()]);
  const topic = page.url();
  const relate = async (kind, other) => {
    await page.locator("#relation-kind").selectOption(kind);
    await page.locator("#relation-name").fill(other);
    await page.keyboard.press("Enter");
  };
  await relate("narrower", "ramos, ana");
  await page.locator('.authority-relation-list a:text-is("Ramos, Ana")').waitFor();
  await page.goto(address);
  await page.locator('.authority-relation-list a:text-is("Artistas da casa")').waitFor();
  await relate("narrower", "Artistas da casa");
  await page.locator(".authority-relations .form-error").waitFor();
  assert.ok(
    await page.locator("#relation-name").evaluate((field) => field === document.activeElement),
    `${name}: the focus is where to correct`,
  );
  await page.goto(topic);
  await page.locator(".authority-relation-list button").focus();
  await page.keyboard.press("Enter");
  await page.locator(".authority-relations .muted").waitFor();
  assert.equal(await page.locator(".authority-relation-list").count(), 0, `${name}: removed`);

  // Another of its names finds it, and the list leads to its page.
  // The index is written a moment after the save.
  const link = page.locator('.authority-line a[href$="/ficha"]');
  for (let tries = 0; tries < 20; tries += 1) {
    await page.goto(`${base}/equipe/acervo/autoridades?q=Aninha`);
    if ((await link.count()) > 0) break;
    await page.waitForTimeout(500);
  }
  await link.waitFor();
  await page.setViewportSize({ width: 360, height: 740 });
  await Promise.all([page.waitForURL("**/ficha"), link.click()]);
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  assert.ok(wide <= 0, `${name}: the page fits a phone`);
  await page.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base);
    console.log(`${name}: an authority is made, described and found by another name`);
  } finally {
    await browser.close();
    // The server writes its index as it stops; the folder goes after it exits.
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
