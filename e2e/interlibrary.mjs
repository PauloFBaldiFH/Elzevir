// SPDX-License-Identifier: GPL-3.0-or-later
// Interlibrary loan (docs/specs/circulation/interlibrary-loan.md; evolution roadmap item
// W6-03): the module switched on and a partner library added, corrected after a refusal,
// found and deleted, by keyboard alone, with the focus where the work goes on.
//
// Usage: node interlibrary.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node interlibrary.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-interlibrary-password";
const PARTNERS = "/equipe/circulacao/parceiras";

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-interlibrary-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--circulation"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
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
    server.on("exit", () => reject(new Error(`the server did not start:\n${output}`)));
  });
  return { server, base };
}

// The element in focus, once the page gave it.
const focused = async (page) => {
  await page.waitForFunction(() => document.activeElement !== document.body);
  return page.evaluate(() => {
    const { name, textContent } = document.activeElement;
    return { name, text: textContent.trim() };
  });
};

async function partners(name, page, base, { enter, said }) {
  assert.equal((await page.goto(base + PARTNERS)).status(), 404, `${name}: off, there is no page`);
  await page.goto(`${base}/equipe/admin/modulos?modulo=interlibrary_loan`);
  await page.getByRole("button", { name: /^Switch on/ }).focus();
  await enter(/feito=interlibrary_loan/);

  // From the hub: with no partner yet, the page starts at the way to add one.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator(`.hub-links a[href="${PARTNERS}"]`).focus();
  await enter(base + PARTNERS);
  assert.equal((await focused(page)).text, "New partner library", `${name}: the first one`);
  await enter(`${base}${PARTNERS}/nova`);
  assert.equal((await focused(page)).name, "nome", `${name}: the form starts at the name`);
  await page.keyboard.type("Fictional Library");
  await page.getByLabel("Days it usually lends for").focus();
  await page.keyboard.type("30");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${PARTNERS}/1`);
  await said("Partner library added.");
  assert.equal((await focused(page)).text, "Fictional Library", `${name}: its page starts at its name`);

  // A second one of the same name is refused, and what was typed stays.
  await page.goto(`${base}${PARTNERS}/nova`);
  assert.equal((await focused(page)).name, "nome", `${name}: ready for the name again`);
  await page.keyboard.type("fictional library");
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "already has this name" }).waitFor();
  assert.equal((await focused(page)).name, "nome", `${name}: refused, at the name`);
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("Another Library");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${PARTNERS}/2`);

  await page.goto(base + PARTNERS);
  assert.equal((await focused(page)).name, "q", `${name}: the list starts at the search`);
  await page.keyboard.type("another");
  await enter((url) => url.searchParams.get("q") === "another");
  await page.getByText("1 partner library", { exact: true }).waitFor();
  await page.getByRole("link", { name: "Another Library" }).focus();
  await enter(`${base}${PARTNERS}/2`);
  await page.getByRole("button", { name: "Delete the partner library" }).focus();
  await enter(base + PARTNERS);
  await said("Partner library deleted.");
  await page.getByRole("link", { name: "Fictional Library" }).focus();
  await enter(`${base}${PARTNERS}/1`);
  await page.getByRole("link", { name: "History", exact: true }).focus();
  await enter(`${base}${PARTNERS}/1/historico`);
  await page.getByText("Added as Fictional Library").waitFor();

  // The form and the list fit a phone.
  await page.setViewportSize({ width: 390, height: 800 });
  for (const path of [PARTNERS, `${PARTNERS}/1`]) {
    await page.goto(base + path);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    assert.equal(wide, false, `${name}: ${path} fits a phone`);
  }
}

async function walk(name, browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  const said = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  await partners(name, page, base, { enter, said });
  await page.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(name, browser, base);
    console.log(`${name}: ${PARTNERS} passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
