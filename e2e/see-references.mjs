// SPDX-License-Identifier: GPL-3.0-or-later
// "You searched for X; see Y" (docs/specs/opac/search-and-record.md, items 26 to 30;
// evolution roadmap item W2-31). A fictional authority record has two variant forms (`4XX`)
// and names the author of three titles. A visitor searches the OPAC for the heading and for
// each form: the three searches bring the same titles, and only the forms show the line,
// whose link opens the heading's titles by keyboard. The same holds without scripts.
// Then a cataloguer types a search-only term in the author's block, by keyboard: the term
// brings the same titles and shows no line (docs/specs/catalog/authorities.md, items 56 to 64).
// Last, from the list of headings without a record, the cataloguer merges two spellings of a
// name by keyboard (docs/specs/catalog/authority-merge.md, item 52).
// From the titles of the author, the visitor opens the author's page, a title and the page
// again (docs/specs/catalog/authorities.md, items 125 to 130).
//
// Usage: node see-references.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node see-references.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

const password = "synthetic-admin-password";
const HEADING = "Serrana, Alba";
const FORMS = ["Montanhesa, Dalva", "Peixoto, Zulmira"];
const TITLES = ["Cartas do rio", "Contos da serra", "Diario da lagoa"];
/** Two spellings of one name, a pair for each browser: the first is merged into the second. */
const spellings = (name) => [`Limeira, Theodoro ${name}`, `Limeira, Teodoro ${name}`];

/** A MARC21 record from `[tag, data]` fields, data fields with indicators and subfields. */
function marcRecord(fields) {
  let directory = "";
  let body = "";
  for (const [tag, data] of fields) {
    const field = `${data}\x1e`;
    directory += tag + String(Buffer.byteLength(field)).padStart(4, "0") + String(Buffer.byteLength(body)).padStart(5, "0");
    body += field;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  const leader = String(total).padStart(5, "0") + "nam a22" + String(base).padStart(5, "0") + " a 4500";
  return Buffer.from(leader + directory + body + "\x1d");
}

/** A library with three titles by the authority, one by another author, and its record. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-see-references-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  const records = [...TITLES.map((title) => [title, HEADING]), ["Notas soltas", "Lima, Teodoro"]];
  for (const name of browsers) records.push(...spellings(name).map((author, position) => [`Versos ${name} ${position}`, author]));
  writeFileSync(
    join(dir, "records.mrc"),
    Buffer.concat(
      records.map(([title, author], position) =>
        marcRecord([
          ["001", `e2esee${position}`],
          ["100", `1 \x1fa${author}\x1feauthor`],
          ["245", `10\x1fa${title}`],
        ]),
      ),
    ),
  );
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const agent = db.prepare("SELECT id FROM agents WHERE heading LIKE ?").get(`${HEADING}%`).id;
  const subject = db
    .prepare("INSERT INTO subjects (kind, heading, identity) VALUES (1, ?, 'fictional') RETURNING id")
    .get(HEADING).id;
  const node = db
    .prepare(
      `INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id, projection, subject_version, agent_version)
       VALUES ('marc21', 'FICTIONAL', '1', ?, ?, '{}', 1, 1) RETURNING id`,
    )
    .get(subject, agent).id;
  const form = db.prepare("INSERT INTO authority_variants (node_id, position, kind, heading, form) VALUES (?, ?, 1, ?, '{}')");
  FORMS.forEach((heading, position) => form.run(node, position, heading));
  db.close();
  // A command of the server's own hands the changed authorities to the index.
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  // The import built the catalog's index before the record existed: the server fills it again.
  rmSync(join(dir, "index"), { recursive: true });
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

const found = async (page) => (await page.locator(".opac-hit a[href^='/record/']").allInnerTexts()).map((title) => title.trim()).filter(Boolean).sort();

/** Types `text` in the bar's field and waits for its results. */
async function search(page, text) {
  const field = page.locator('input[name="q"]').first();
  await field.fill(text);
  await field.press("Enter");
  await page.waitForURL((url) => url.searchParams.get("q") === text);
  await page.locator("#results .opac-hit").first().waitFor();
}

/** The indexer reads the outbox once a second: waits until the three titles are found. */
async function indexed(page, base) {
  const deadline = Date.now() + 30000;
  for (;;) {
    await page.goto(`${base}/search?q=${encodeURIComponent(FORMS[0])}`);
    if ((await found(page)).length === TITLES.length && (await page.locator(".see-reference").count()) === 1) return;
    assert.ok(Date.now() < deadline, `timed out waiting for the indexes; found ${await found(page)}`);
    await page.waitForTimeout(250);
  }
}

async function check(browser, base, javaScriptEnabled) {
  const context = await browser.newContext({ locale: "en-US", javaScriptEnabled });
  const page = await context.newPage();
  await indexed(page, base);
  await page.goto(`${base}/`);
  for (const text of [HEADING, ...FORMS, "zulmira peixoto"]) {
    await search(page, text);
    assert.deepEqual(await found(page), TITLES, text);
    const lines = await page.locator(".see-reference").allInnerTexts();
    const expected = text === HEADING ? [] : [`You searched for “${text}”; see ${HEADING} (author, 3 titles)`];
    assert.deepEqual(lines, expected, text);
  }
  const link = page.locator(".see-reference a");
  await link.focus();
  await page.keyboard.press("Enter");
  await page.waitForURL((url) => url.searchParams.get("f") === `author:${HEADING}`);
  assert.deepEqual(await found(page), TITLES);
  assert.equal(await page.locator(".see-reference").count(), 0);
  await authorityPage(page);
  await context.close();
}

/**
 * From the results of one author to the author's page, to a title, and back by the record's
 * authorities, all by keyboard (docs/specs/catalog/authorities.md, items 125 to 130).
 */
async function authorityPage(page) {
  const opened = async (link, address) => {
    await link.focus();
    await Promise.all([page.waitForURL(address), page.keyboard.press("Enter")]);
  };
  const shown = async () => {
    assert.equal((await page.locator("h1").innerText()).trim(), HEADING);
    assert.deepEqual((await page.locator(".opac-authority dd").allInnerTexts()).sort(), FORMS);
    const titles = await page.locator(".opac-authority-titles a").allInnerTexts();
    assert.deepEqual(titles.map((title) => title.trim()).sort(), TITLES);
  };
  await opened(page.locator(".authority-line a"), "**/author/*");
  await shown();
  const width = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  assert.ok(width <= 0, `nothing leaves the page sideways: ${width}`);
  await opened(page.locator(".opac-authority-titles a").first(), "**/record/*");
  await opened(page.locator('.card-auth a[href^="/author/"]').first(), "**/author/*");
  await shown();
}

/** A page of the staff area with the cataloguer signed in, in a context of its own. */
async function cataloguer(browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  return page;
}

/** Merges one spelling into the other from the list of headings without a record. */
async function mergeUnrecorded(browser, base, [removed, kept]) {
  const page = await cataloguer(browser, base);
  await page.goto(`${base}/equipe/acervo/autoridades/sem-registro`);
  const row = (heading) => page.locator(".unused-authority").filter({ has: page.getByText(heading, { exact: true }) });
  assert.equal(await row(kept).count(), 1);
  await row(removed).locator('[data-action="merge-authority"]').press("Enter");
  await page.locator("#move-query").fill(kept);
  await page.locator("#move-query").press("Enter");
  await page.locator(".move-choice").filter({ hasText: kept }).first().press("Enter");
  const answer = page.waitForResponse((response) => response.request().method() === "POST" && response.url().endsWith("/fundir"));
  await page.locator(".merge-form[data-to] .move-confirm").press("Enter");
  assert.equal((await answer).status(), 200, "the merge is accepted from this page");
  await row(removed).waitFor({ state: "detached" });
  assert.equal(await row(kept).count(), 1);
  await page.context().close();
}

/** A cataloguer adds `term` to the author's block, and a reader finds the titles by it. */
async function searchOnlyTerm(browser, base, term) {
  const page = await cataloguer(browser, base);
  await page.goto(`${base}/equipe/acervo?q=${encodeURIComponent(TITLES[0])}`);
  await page.locator(".family-row").first().focus();
  await page.keyboard.press("ArrowRight");
  const card = page.locator('.family-focus[open] [data-block^="autoridade-"]').first();
  await card.waitFor();
  await card.focus();
  await page.keyboard.press("e");
  const terms = card.locator('[data-change="SearchTerms"]');
  await terms.locator('[data-action="add-row"]').press("Enter");
  await terms.locator(".form-rows input").last().fill(term);
  await page.keyboard.press("Control+Enter");
  await card.locator(".form-saved").waitFor();
  const deadline = Date.now() + 30000;
  for (;;) {
    await page.goto(`${base}/search?q=${encodeURIComponent(term)}`);
    const titles = await found(page);
    if (titles.length > 0) {
      assert.deepEqual(titles, TITLES, term);
      break;
    }
    assert.ok(Date.now() < deadline, `timed out waiting for the index to have ${term}`);
    await page.waitForTimeout(250);
  }
  assert.equal(await page.locator(".see-reference").count(), 0, "a search-only term is no reference");
  await page.context().close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    await check(browser, base, true);
    await check(browser, base, false);
    await searchOnlyTerm(browser, base, `alcunha${name}`);
    await mergeUnrecorded(browser, base, spellings(name));
    await browser.close();
    console.log(`${name}: the three forms bring the same titles, and the two variant forms name the heading; a term typed for the search finds them too; two spellings merge from the list of headings without a record`);
  }
} finally {
  server.kill();
  await once(server, "exit");
  rmSync(dir, { recursive: true, force: true });
}
