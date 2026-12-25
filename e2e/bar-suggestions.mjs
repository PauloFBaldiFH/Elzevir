// SPDX-License-Identifier: GPL-3.0-or-later
// Suggestions while typing in the top bar (docs/specs/interface/bar-suggestions.md;
// evolution roadmap item W4-20). A simulated barcode reader, which types a code and presses
// Enter, is never disturbed: not in an operation scope, not in the Catalog scope, not with a
// suggestion marked. Typing shows titles and agents, the arrows choose, Esc keeps the text,
// Enter alone sends what was typed, and an answer that comes late is dropped. The OPAC's field
// suggests to a visitor without a sign-in.
//
// Usage: node bar-suggestions.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node bar-suggestions.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

function marcRecord(number, author, title) {
  let directory = "";
  let body = "";
  for (const [tag, data] of [
    ["001", `e2e000${number}\x1e`],
    ["100", `1 \x1fa${author}\x1e`],
    ["245", `10\x1fa${title}\x1e`],
  ]) {
    const start = Buffer.byteLength(body);
    directory += tag + String(Buffer.byteLength(data)).padStart(4, "0") + String(start).padStart(5, "0");
    body += data;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  return `${String(total).padStart(5, "0")}nam a22${String(base).padStart(5, "0")} a 4500${directory}${body}\x1d`;
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-suggestions-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(
  binary,
  ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
  { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
);
writeFileSync(
  join(dir, "records.mrc"),
  marcRecord(1, "Quintela, Íris", "Quintal de águas") + marcRecord(2, "Quaresma, Davi", "Quinta lua"),
);
execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO branches (id, name) VALUES (1, 'Central');
  INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
  INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
    SELECT id, 'QUI000' || id, 1, 1, 1 FROM instances;
`);
db.close();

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

/** What a barcode reader does: the code, then Enter, with no pause for the screen. */
async function scan(page, code) {
  await page.keyboard.type(code, { delay: 2 });
  await page.keyboard.press("Enter");
}

async function check(browser, name) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const asked = [];
  page.on("request", (request) => {
    const url = new URL(request.url());
    if (url.pathname === "/equipe/barra/sugestoes") asked.push(url.searchParams.get("q"));
  });
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe`);

  const query = page.locator("#bar-query");
  const options = page.locator("#bar-suggestions [role=option]");
  const marked = page.locator('#bar-suggestions [aria-selected="true"]');
  const choose = (scope) => page.locator(`#staff-bar input[name="escopo"][value="${scope}"]`).check({ force: true });
  const fresh = async (scope) => {
    await page.goto(`${base}/equipe`);
    await choose(scope);
    asked.length = 0;
  };

  // The index may still be reading the two records.
  await fresh("acervo");
  for (let tries = 0; ; tries++) {
    await query.fill("");
    await query.pressSequentially("quint");
    if (await options.first().waitFor({ timeout: 1000 }).then(() => true, () => false)) break;
    assert.ok(tries < 20, "no suggestion came");
  }
  // Typing shows titles, then agents, and marks nothing; the focus stays in the field.
  await page.waitForFunction(() => document.querySelectorAll("#bar-suggestions [role=option]").length === 3);
  const texts = await options.locator(".suggestion-heading").allTextContents();
  assert.deepEqual(texts.slice(0, 2).sort(), ["Quinta lua", "Quintal de águas"]);
  assert.equal(texts[2], "Quintela, Íris");
  assert.equal(await marked.count(), 0);
  assert.equal(await query.getAttribute("aria-expanded"), "true");
  assert.match(await page.locator("#bar-suggestions-said").textContent(), /^3 /);
  const focused = () => page.evaluate(() => document.activeElement?.id);
  assert.equal(await focused(), "bar-query");

  // The arrows walk the list and pass by the text; the marked one is named to the field.
  await page.keyboard.press("ArrowUp");
  assert.equal(await marked.locator(".suggestion-heading").textContent(), "Quintela, Íris");
  assert.equal(await query.getAttribute("aria-activedescendant"), await marked.getAttribute("id"));
  await page.keyboard.press("ArrowDown");
  assert.equal(await marked.count(), 0);

  // Esc closes the list and keeps the text; Enter then sends it.
  await page.keyboard.press("Escape");
  assert.equal(await options.count(), 0);
  assert.equal(await query.inputValue(), "quint");
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/equipe\/acervo\?q=quint$/);

  // Enter with the list open and nothing marked sends the text, not the first suggestion.
  await fresh("acervo");
  await query.pressSequentially("quinta");
  await options.first().waitFor();
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/equipe\/acervo\?q=quinta$/);

  // A marked suggestion opens with Enter, and another with a click.
  await fresh("acervo");
  await query.pressSequentially("quintela");
  await options.first().waitFor();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/equipe\/acervo\?f=author%3AQuintela/);
  await fresh("autoridades");
  await query.pressSequentially("quare");
  await options.first().click();
  await page.waitForURL(/\/equipe\/acervo\?f=author%3AQuaresma/);

  // A reading in the Catalog scope, with letters and with a suggestion marked, is sent whole.
  await fresh("acervo");
  await query.pressSequentially("quint");
  await options.first().waitFor();
  await page.keyboard.press("ArrowDown");
  assert.equal(await marked.count(), 1);
  await page.keyboard.press("Control+A");
  await scan(page, "QUI0001");
  await page.waitForURL(/\/equipe\/acervo\?q=QUI0001$/);

  // Digits ask nothing.
  await fresh("acervo");
  await query.pressSequentially("9788535902775");
  await page.waitForTimeout(500);
  assert.deepEqual(asked, []);

  // An answer that comes after more typing is dropped.
  await fresh("acervo");
  await page.route("**/equipe/barra/sugestoes?*", async (route) => {
    if (new URL(route.request().url()).searchParams.get("q") === "quintal") {
      await new Promise((resolve) => setTimeout(resolve, 1200));
    }
    await route.continue().catch(() => {});
  });
  await query.pressSequentially("quintal");
  await page.waitForTimeout(350);
  await query.fill("");
  await query.pressSequentially("quaresma");
  await options.first().waitFor();
  await page.waitForTimeout(1300);
  assert.deepEqual(asked, ["quintal", "quaresma"]);
  assert.deepEqual(await options.locator(".suggestion-heading").allTextContents(), ["Quaresma, Davi"]);
  // A server that does not answer leaves the search as it was.
  await page.unroute("**/equipe/barra/sugestoes?*");
  await page.route("**/equipe/barra/sugestoes?*", (route) => route.abort());
  await fresh("acervo");
  await query.pressSequentially("quint");
  await page.waitForTimeout(400);
  assert.equal(await options.count(), 0);
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/equipe\/acervo\?q=quint$/);
  await page.unroute("**/equipe/barra/sugestoes?*");

  // In an operation scope a burst of readings is one line each, and nothing is suggested,
  // not even when the reader stops for longer than the pause of the list.
  await fresh("devolucao");
  for (const code of ["QUI0001", "QUI0002", "QUI0001"]) await scan(page, code);
  await page.waitForFunction(() => document.querySelectorAll("#bar-strip .strip-lines > li").length === 3);
  await page.keyboard.type("QUI0002");
  await page.waitForTimeout(400);
  assert.equal(await options.count(), 0);
  assert.equal(await query.inputValue(), "QUI0002");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelectorAll("#bar-strip .strip-lines > li").length === 4);
  assert.deepEqual(asked, []);
  // Nor in the Patrons scope.
  await fresh("leitores");
  await query.pressSequentially("quint");
  await page.waitForTimeout(400);
  assert.deepEqual(asked, []);
  await checkOpac(browser, errors);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(`${name}: ok`);
}

/** The OPAC's field, for a visitor without a sign-in (items 12 to 15). */
async function checkOpac(browser, errors) {
  const context = await browser.newContext();
  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(base);
  const field = page.locator("#q");
  const options = page.locator("#bar-suggestions [role=option]");
  await field.pressSequentially("quint");
  await options.first().waitFor();
  assert.equal(await options.count(), 3);
  assert.equal(await field.getAttribute("aria-expanded"), "true");
  // The list is inside the window and over the page.
  const seen = await options.first().evaluate((option) => {
    const { left, top } = option.getBoundingClientRect();
    return option.contains(document.elementFromPoint(left + 12, top + 12));
  });
  assert.ok(seen, "something covers the list");
  // Enter with nothing marked searches for the text, and the results page suggests too.
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/search\?q=quint/);
  await field.fill("");
  await field.pressSequentially("quint");
  await options.first().waitFor();
  await page.keyboard.press("Escape");
  assert.equal(await options.count(), 0);
  assert.equal(await field.inputValue(), "quint");
  // On that page Enter changes the list of results alone; the suggestions close with it.
  await field.pressSequentially("ela");
  await options.first().waitFor();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/search\?f=author%3AQuintela/);
  await field.fill("");
  await field.pressSequentially("quinta lua");
  await options.first().click();
  await page.waitForURL(/\/record\/\d+$/);
  // A code asks nothing.
  let asked = 0;
  page.on("request", (request) => {
    if (new URL(request.url()).pathname === "/search/sugestoes") asked += 1;
  });
  await field.fill("");
  await field.pressSequentially("9788535902775");
  await page.waitForTimeout(400);
  assert.equal(asked, 0);
  await context.close();
}

try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(browser, name);
    } finally {
      await browser.close();
    }
  }
} finally {
  server.kill();
  await once(server, "exit").catch(() => {});
  rmSync(dir, { recursive: true, force: true });
}
