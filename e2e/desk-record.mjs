// SPDX-License-Identifier: GPL-3.0-or-later
// A book nobody cataloged is registered and lent at the desk, and reviewed in the catalog
// (docs/specs/circulation/desk-record.md; evolution roadmap item W3-18). A simulated
// barcode reader types a code and presses Enter; the rest is done by keyboard. The focus
// stays in the barcode box while the offer is closed, Enter never confirms a finding, and
// the cataloger's list gives the next record its focus.
//
// Usage: node desk-record.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node desk-record.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-desk-password";
const RECORD = "/equipe/leitores/900";
const LIST = "/equipe/acervo/registros-minimos";

/** A library with a policy, a fictional patron and no book. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-desk-record-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "balcao", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO circulation_rules (kind, value) VALUES ('issuelength', '14'), ('lengthunit', 'days'), ('maxissueqty', '9');
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
      VALUES (900, '900900', 'Fictícia', 'Leitora', 1, 1, '2026-01-31', '2099-01-31');
  `);
  db.close();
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

// The browser gives the focus (`autofocus`) as it draws the page, which may be after the page
// is loaded: it is read once some element has it.
const focused = async (page) => {
  await page.waitForFunction(() => document.activeElement !== document.body);
  return page.evaluate(() => {
    const at = document.activeElement;
    return at.id || at.getAttribute("name") || at.textContent.trim();
  });
};

/** What the reader does: a code and Enter, wherever the focus is. The answer comes as a page, or in its place. */
async function scan(page, code) {
  await page.keyboard.type(code);
  await page.evaluate(() => {
    document.querySelector("main").dataset.before = "";
  });
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.readyState === "complete" && document.querySelector("main:not([data-before])"));
}

async function lend(page, base) {
  await page.goto(base + RECORD);
  assert.equal(await focused(page), "checkout-barcode");
  await scan(page, "AB-0042");
  // The code was refused; the next reading would still go to the box.
  const offer = page.locator(".desk-record-offer");
  assert.equal(await offer.getAttribute("open"), null);
  assert.equal(await focused(page), "checkout-barcode");

  // Opened and filled by keyboard: the barcode is there, and the only policy is chosen.
  await offer.locator("summary").focus();
  await page.keyboard.press("Enter");
  assert.equal(await offer.locator('[name="codigo"]').inputValue(), "AB-0042");
  await offer.locator('[name="titulo"]').focus();
  await scan(page, "Mareluz");
  await page.getByText("“Mareluz” has a minimal record now").waitFor();
  await page.getByText(/^Lent until/).first().waitFor();
  assert.equal(await focused(page), "checkout-barcode", "ready for the next book");

  // Reloading neither creates nor lends again.
  await page.reload();
  assert.equal(await page.getByText("has a minimal record now").count(), 0);

  // A worn label: the same code without its hyphen stops once, and Enter confirms nothing.
  await scan(page, "ab0042");
  await offer.locator("summary").focus();
  await page.keyboard.press("Enter");
  await offer.locator('[name="titulo"]').focus();
  await scan(page, "Outro livro");
  assert.notEqual(await offer.getAttribute("open"), null, "it comes back open");
  assert.equal(await focused(page), "codigo");
  const again = page.waitForNavigation();
  await page.keyboard.press("Enter");
  await again;
  assert.equal(await page.locator('.desk-record-offer [name="confirmado"]').count(), 1);
  assert.equal(await page.getByText("has a minimal record now").count(), 0);
  const created = page.waitForNavigation();
  await page.locator('.desk-record-offer [name="confirmado"]').focus();
  await page.keyboard.press("Enter");
  await created;
  await page.getByText("“Outro livro” has a minimal record now").waitFor();
}

async function review(page, base) {
  await page.goto(`${base}/equipe/modulo/catalogo`);
  await page.locator(`main a[href="${LIST}"], #content a[href="${LIST}"]`).first().focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(base + LIST);
  assert.equal(await focused(page), "Mareluz", "the first record");
  const show = page.locator('button[name="mostrar"][value="1"]');
  assert.equal(await show.count(), 2);
  await show.first().focus();
  await page.keyboard.press("Enter");
  await page.getByText("Off the list: Mareluz.").waitFor();
  assert.equal(await show.count(), 1);
  // The focus is on the record that took the line.
  assert.match(
    await page.evaluate(() => document.activeElement.getAttribute("aria-label")),
    /Outro livro$/,
  );
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1100, height: 800 } });
    await page.goto(`${base}/equipe/login`);
    await page.fill("#login", "balcao");
    await page.fill("#password", password);
    await page.press("#password", "Enter");
    await page.waitForURL((url) => !url.pathname.endsWith("/login"));
    await lend(page, base);
    await review(page, base);
    console.log(`${name}: a book nobody cataloged is lent and reviewed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
