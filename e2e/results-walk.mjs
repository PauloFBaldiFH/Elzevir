// SPDX-License-Identifier: GPL-3.0-or-later
// A visitor walks from one result to the next (docs/specs/opac/search-and-record.md, item
// 21a; evolution roadmap item W4-13): forward and back, over the end of a page of results,
// back to the results, and no links for a record opened any other way or without scripts.
// Then the visitor finds their searches again, forgets them, and leaves none to whoever
// signs in next (docs/specs/opac/own-searches.md, evolution roadmap item W4-12). Last, a
// patron asks the account to keep theirs (items 9 to 13).
//
// Usage: node results-walk.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node results-walk.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
/** One more than a page of results holds. */
const RECORDS = 21;
const password = "fictional password of a patron";

/** One MARC21 record (ISO 2709) with a fictional title. */
function marcRecord(number) {
  const fields = [
    ["001", `e2e-walk-${number}\x1e`],
    ["245", `10\x1faLivro de teste ${number}\x1e`],
  ];
  let directory = "";
  let body = "";
  for (const [tag, data] of fields) {
    directory += tag + String(Buffer.byteLength(data)).padStart(4, "0") + String(Buffer.byteLength(body)).padStart(5, "0");
    body += data;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  const leader = String(total).padStart(5, "0") + "nam a22" + String(base).padStart(5, "0") + " a 4500";
  return Buffer.from(leader + directory + body + "\x1d");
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

const titles = (page) => page.locator("#results a.result-title");
const addresses = (page) => titles(page).evaluateAll((links) => links.map((link) => link.href));

async function walks(browser, base) {
  const context = await browser.newContext();
  const page = await context.newPage();
  const results = `${base}/search?q=livro`;
  await page.goto(`${results}&page=2`);
  const second = await addresses(page);
  await page.goto(results);
  const first = await addresses(page);
  assert.equal(first.length + second.length, RECORDS);

  const walk = page.locator(".results-walk");
  const step = (name) => walk.getByRole("link", { name });
  await titles(page).first().focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(first[0]);
  await walk.waitFor({ state: "visible" });
  assert.ok(!(await step("Previous result").isVisible()), "nothing comes before the first");
  await step("Next result").focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(first[1]);
  await step("Previous result").click();
  await page.waitForURL(first[0]);
  await step("Back to the results").click();
  await page.waitForURL(results);

  // Over the end of the page, both ways.
  await titles(page).last().click();
  await page.waitForURL(first.at(-1));
  await step("Next result").click();
  await page.waitForURL(second[0]);
  await walk.waitFor({ state: "visible" });
  if (second.length === 1) assert.ok(!(await step("Next result").isVisible()), "nothing comes after the last");
  await step("Previous result").click();
  await page.waitForURL(first.at(-1));
  await context.close();
}

async function withoutResults(browser, base) {
  for (const javaScriptEnabled of [true, false]) {
    const context = await browser.newContext({ javaScriptEnabled });
    const page = await context.newPage();
    await page.goto(`${base}/record/1`);
    assert.ok(!(await page.locator(".results-walk").isVisible()), "links that lead nowhere");
    await context.close();
  }
}

const storage = (page) => page.evaluate(() => sessionStorage.getItem("elzevir-searches"));

async function ownSearches(browser, base) {
  const context = await browser.newContext();
  const page = await context.newPage();
  const asked = [];
  page.on("request", (request) => asked.push(`${request.url()} ${request.postData() ?? ""}`));
  await page.goto(base);
  const link = page.getByRole("link", { name: "My searches" });
  assert.ok(!(await link.isVisible()), "nothing was searched for yet");

  await page.goto(`${base}/search?q=livro`);
  await page.goto(`${base}/search?q=livro&page=2`);
  // The results page changes only the list (htmx).
  await page.locator("#q").fill("nada <b>assim</b>");
  await page.locator("#q").press("Enter");
  await page.waitForURL(/nada/);
  await page.goto(`${base}/search?q=teste`);
  await link.click();
  await page.waitForURL(`${base}/my-searches`);
  const lines = page.locator(".own-searches li a");
  assert.deepEqual(await lines.allTextContents(), ["teste", "nada <b>assim</b>", "livro"]);
  assert.match(await page.locator(".own-searches li").last().textContent(), /21/);

  const forget = (name) => page.getByRole("button", { name, exact: true });
  await forget("Forget the search nada <b>assim</b>").focus();
  await page.keyboard.press("Enter");
  assert.deepEqual(await lines.allTextContents(), ["teste", "livro"]);
  const focused = () => page.evaluate(() => document.activeElement.getAttribute("aria-label") ?? document.activeElement.textContent);
  assert.equal(await focused(), "Forget the search livro");
  await lines.last().click();
  await page.waitForURL(/q=livro/);
  await page.goto(`${base}/my-searches`);
  assert.deepEqual(await lines.allTextContents(), ["livro", "teste"], "the last one asked comes first");
  await forget("Forget all").click();
  assert.equal(await focused(), "No searches in this visit yet.");
  assert.equal(await storage(page), null);
  assert.ok(!(await link.isVisible()));

  // What another page could have left in the storage does not become a link.
  await page.evaluate(() => sessionStorage.setItem("elzevir-searches", JSON.stringify([{ said: "x", address: "javascript:alert(1)" }, 7])));
  await page.reload();
  assert.equal(await lines.count(), 0);

  // Who signs in may be somebody else, in this tab or in another.
  await page.goto(`${base}/search?q=livro`);
  const other = await context.newPage();
  await other.goto(`${base}/search?q=teste`);
  await other.goto(`${base}/conta/entrar`);
  await other.locator('.patron-login-form [name="card"]').fill("000");
  await other.locator('.patron-login-form [name="password"]').fill("nobody");
  await other.locator('.patron-login-form [type="submit"]').click();
  await other.waitForLoadState();
  assert.equal(await storage(other), null);
  await page.waitForFunction(() => sessionStorage.getItem("elzevir-searches") === null);
  assert.ok(asked.every((request) => !request.includes("elzevir-searches") && !/my-searches.*(livro|teste)/.test(request)));
  await context.close();
}

/** A fictional patron with a password, whose hash is the one of the account made with it. */
function addPatron(dir) {
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "balcao", "--circulation"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (901, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (901, 'Leitor', 12);
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires, password_hash)
      SELECT 900, '900900', 'Fictícia', 'Leitora', 901, 901, '2026-01-31', '2099-01-31', password_hash
        FROM staff_accounts WHERE login = 'balcao';
  `);
  db.close();
}

async function keptOnTheAccount(browser, base) {
  const context = await browser.newContext();
  const page = await context.newPage();
  const sent = [];
  page.on("request", (request) => request.url().endsWith("/my-searches/keep") && sent.push(request.postData()));
  await page.goto(`${base}/conta/entrar`);
  await page.locator('.patron-login-form [name="card"]').fill("900900");
  await page.locator('.patron-login-form [name="password"]').fill(password);
  await page.locator('.patron-login-form [type="submit"]').click();
  await page.waitForURL(`${base}/conta`);

  await page.goto(`${base}/search?q=livro`);
  await page.goto(`${base}/my-searches`);
  assert.equal(sent.length, 0, "nothing is sent before the patron asks");
  await page.getByRole("button", { name: "Keep my searches" }).focus();
  await page.keyboard.press("Enter");
  await page.getByText("From now on your account keeps").waitFor();

  const keep = () => page.waitForResponse((response) => response.url().endsWith("/my-searches/keep"));
  let kept = keep();
  await page.goto(`${base}/search?q=teste`);
  assert.equal((await kept).status(), 204);
  kept = keep();
  await page.locator("#q").fill("livro 7");
  await page.locator("#q").press("Enter");
  assert.equal((await kept).status(), 204);
  assert.equal(sent.length, 2);
  await page.getByRole("link", { name: "My searches" }).click();
  const account = page.locator('[aria-labelledby="kept-searches-title"]');
  await account.waitFor();
  const lines = account.locator("li a");
  assert.deepEqual(await lines.allTextContents(), ["livro 7", "teste"]);
  // The one made before asking is still only in the tab.
  assert.deepEqual(await page.locator("[data-own-searches-list] li a").allTextContents(), ["livro"]);
  await page.locator("[data-own-searches-list]").getByRole("button", { name: "Forget all" }).click();
  assert.ok(!(await page.locator("[data-own-searches-list]").isVisible()));

  // Another day, another computer, and no scripts.
  const other = await browser.newContext({ javaScriptEnabled: false, storageState: await context.storageState() });
  const plain = await other.newPage();
  await plain.goto(`${base}/my-searches`);
  await plain.getByRole("button", { name: "Forget the search teste", exact: true }).click();
  assert.deepEqual(await plain.locator('[aria-labelledby="kept-searches-title"] li a').allTextContents(), ["livro 7"]);
  await plain.getByRole("button", { name: "Stop keeping my searches" }).click();
  await plain.getByText("those it had are deleted").waitFor();
  await other.close();
  await page.goto(`${base}/search?q=livro`);
  assert.equal(sent.length, 2, "nothing is sent after they stop");
  await context.close();
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-results-walk-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  const records = Array.from({ length: RECORDS }, (_, number) => marcRecord(number + 1));
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(records));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  addPatron(dir);
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walks(browser, base);
    await withoutResults(browser, base);
    await ownSearches(browser, base);
    await keptOnTheAccount(browser, base);
    console.log(`${name}: the results are walked through, and the searches of the visit stay in it`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
