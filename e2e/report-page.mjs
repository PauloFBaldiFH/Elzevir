// SPDX-License-Identifier: GPL-3.0-or-later
// The page of the block editor (docs/specs/operations/reports.md, "Page of the block editor"):
// a report is built with keys on the page itself, saved, run, opened again, and changed, and
// what is not finished or is behind another revision is not saved and not lost.
//
//   npm run report-page -- ../target/debug/elzevir chromium firefox
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve as resolvePath } from "node:path";
import { chromium, firefox } from "playwright";
import { find, press, put, reach } from "./block-keys.mjs";

const [, , given, ...names] = process.argv;
const binary = resolvePath(given ?? "../target/debug/elzevir");
const browsers = { chromium, firefox };
const password = "synthetic-e2e-password";

const dir = mkdtempSync(join(tmpdir(), "elzevir-report-page-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--report-studio"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies", "--lang", "en"]);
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

/** The definition the last form carried, as the server gives it back. */
const carried = (page) => page.evaluate(() => JSON.parse(document.querySelector("[name=definition]").value));
const ready = (page) => page.locator("#report-editor button:enabled").waitFor();
const inBoard = (page) => page.evaluate(() => document.getElementById("report-board").contains(document.activeElement));

async function run(name) {
  const browser = await browsers[name].launch(name === "chromium" ? { executablePath: process.env.CHROMIUM_PATH } : {});
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    const wrong = [];
    context.on("page", (page) => {
      page.setDefaultTimeout(10_000);
      page.on("pageerror", (error) => wrong.push(error.message));
      // The browser itself notes an answer such as 409, which is expected below.
      const expected = /the server responded with a status of 409/;
      page.on("console", (message) => message.type() === "error" && !expected.test(message.text()) && wrong.push(message.text()));
    });
    const page = await context.newPage();
    await page.goto(`${base}/equipe/login`);
    await page.fill("#login", "admin");
    await page.fill("#password", password);
    await page.click("form.login button[type=submit]");
    await page.waitForURL(`${base}/equipe`);

    await page.goto(`${base}/equipe/relatorios/estudio`);
    await page.getByRole("link", { name: "Report from blocks" }).click();
    await ready(page);
    const title = `Titles in ${name}`;
    assert.equal(await page.evaluate(() => document.activeElement.id), "report-name", name);
    await page.keyboard.type(title);

    // An empty board is not a report, and the page goes to where it is built.
    await press(page, "Enter");
    assert.match(await page.locator("#report-said").textContent(), /^Not saved: a block has an empty place/);
    assert.ok(await inBoard(page), name);

    // The first block of the first group lists the Items. Its column has no field yet.
    await press(page, "t", "Home", "ArrowRight", "Enter", "Enter");
    await page.getByRole("button", { name: "Save privately" }).click();
    assert.match(await page.locator("#report-said").textContent(), /^Not saved: /);
    assert.ok(await inBoard(page), name);
    assert.ok(page.url().endsWith("/estudio/montar"), page.url());

    await reach(page, "ArrowDown", "stack COLUMNS");
    await put(page, "What it shows", "column");
    await find(page, "FIELD0", "barcode", "Barcode");
    const barcodes = { version: 2, entity: "item", show: { rows: { columns: [{ field: "barcode" }] } } };
    await page.getByRole("button", { name: "Save privately" }).click();
    await page.waitForURL(/\/estudio\/\d+\/montar\?saved=true$/);
    await ready(page);
    assert.equal(await page.locator("#report-said").textContent(), "Saved as revision 1.");
    assert.deepEqual(await carried(page), barcodes, name);
    assert.ok(await inBoard(page), name);
    const own = page.url().replace("?saved=true", "");

    // It runs from its own page, which leads back to the blocks.
    await page.getByRole("link", { name: "Run report" }).click();
    await page.waitForURL(/\/rodar$/);
    assert.equal(await page.locator("h1").textContent(), title);
    await page.getByRole("link", { name: "Change the blocks" }).click();
    await page.waitForURL(own);
    await ready(page);

    // Another page of the same report, opened before it changes, is refused and keeps its blocks.
    const late = await context.newPage();
    await late.goto(own);
    await ready(late);
    await reach(page, "ArrowDown", "block column");
    await find(page, "FIELD0", "policy", "Circulation policy");
    await page.getByRole("button", { name: "Save privately" }).click();
    await page.waitForURL(`${own}?saved=true`);
    await ready(page);
    assert.equal(await page.locator("#report-said").textContent(), "Saved as revision 2.");
    assert.equal((await carried(page)).show.rows.columns[0].field, "policy");

    await late.fill("#report-name", `${title}, late`);
    await late.getByRole("button", { name: "Save privately" }).click();
    const refusal = late.getByRole("alert");
    assert.match(await refusal.textContent(), /^Not saved: revision 2 was saved after/);
    await ready(late);
    assert.ok(await refusal.evaluate((said) => said === document.activeElement), name);
    assert.deepEqual(await carried(late), barcodes, name);
    assert.equal(await late.inputValue("#report-name"), `${title}, late`);
    await context.close();
    return wrong;
  } finally {
    await browser.close();
  }
}

try {
  for (const name of names.length > 0 ? names : ["chromium"]) {
    assert.deepEqual(await run(name), [], name);
    console.log(`${name}: a report is built, saved, run, and changed on its page`);
  }
} finally {
  server.kill();
  rmSync(dir, { recursive: true, force: true });
}
