// SPDX-License-Identifier: GPL-3.0-or-later
// The hold queue of a title by keyboard (docs/specs/circulation/holds.md, items 53 to 60;
// evolution roadmap item W2-21): the page opens on the first hold, the arrows choose one,
// Alt+Up and Alt+Down show where it would go without saving, Enter asks for the reason and
// then moves it, and the focus stays on the hold moved.
//
// Usage: node hold-queue.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node hold-queue.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-desk-password";
const TITLE = "Synthetic queue copy";

// Fictional patrons, in the order of the queue.
const PATRONS = ["Alves", "Brito", "Costa"];

function marcRecord() {
  const fields = [
    ["001", "e2e0401\x1e"],
    ["245", "10\x1faSynthetic queue copy\x1e"],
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

/** One branch, one record, and the three patrons in its queue. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-hold-queue-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "desk", "--circulation"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  writeFileSync(join(dir, "record.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
  `);
  PATRONS.forEach((surname, at) => {
    db.exec(`
      INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
        VALUES (${at + 1}, '90040${at}', '${surname}', 'Ana', 1, 1, '2020-01-31', '2099-12-31');
      INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
        SELECT ${at + 1}, id, 1, ${at + 1}, '2026-12-01', '2026-12-01T10:00:00-03:00' FROM instances LIMIT 1;
    `);
  });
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
    server.on("exit", (code) => reject(new Error(`server exited ${code}: ${output}`)));
  });
  return { server, base };
}

/** Waits until `found` answers something, and returns it. */
async function until(page, found, what) {
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

/** The rows as shown: position and surname. */
const queue = (page) =>
  page.locator("form[data-hold-queue] tbody tr").evaluateAll((rows) =>
    rows.map((row) => `${row.cells[1].textContent} ${row.cells[2].textContent.split(",")[0]}`),
  );

/** The surname of the row whose choice has the focus. */
const chosen = (page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    return active?.name === "reserva" && active.checked ? active.closest("tr").cells[2].textContent.split(",")[0] : active?.name;
  });

function saved(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const order = db.prepare("SELECT p.surname FROM holds h JOIN patrons p ON p.id = h.patron_id ORDER BY h.priority").all();
  db.close();
  return order.map((row) => row.surname);
}

async function run(name) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(`${base}/equipe/login`);
    await page.fill("input[name=login]", "desk");
    await page.fill("input[name=password]", password);
    await page.press("input[name=password]", "Enter");
    await page.waitForURL(`${base}/equipe`);

    // The columns and the order of the list for this account, by keyboard
    // (docs/specs/interface/account-preferences.md, items 16 to 24; W4-08).
    const titles = `${base}/equipe/circulacao/filas`;
    const oldest = page.getByRole("columnheader", { name: "Oldest" });
    const cells = () => page.locator("main tbody tr:first-child > td").evaluateAll((all) => all.filter((cell) => cell.checkVisibility()).length);
    await page.goto(`${titles}?ordem=espera`);
    assert.ok(await oldest.isVisible());
    assert.ok(await page.getByRole("columnheader", { name: "Items to buy" }).isVisible());
    assert.equal(await cells(), 5);
    await page.locator("#colunas > summary").focus();
    await page.keyboard.press("Enter");
    await page.getByLabel(await oldest.textContent()).focus();
    await page.keyboard.press("Space");
    await page.getByLabel("Always open this list in the order it has now").focus();
    await page.keyboard.press("Space");
    await page.getByRole("button", { name: "Keep my choice" }).focus();
    await page.keyboard.press("Enter");
    await page.waitForURL(`${titles}?ordem=espera#colunas`);
    assert.equal(await oldest.count(), 0, `${name}: the heading left out is not announced`);
    assert.equal(await cells(), 4, `${name}: its cells are left out too`);
    await page.goto(titles);
    assert.equal(page.url(), `${titles}?ordem=espera`, `${name}: the kept order`);
    await page.locator("#colunas > summary").click();
    await page.getByRole("button", { name: "Back to the standard" }).click();
    await page.waitForURL(`${titles}?ordem=espera#colunas`);
    assert.equal(await cells(), 5, `${name}: back to the standard`);

    // From the list, which opens on its first title, Enter opens the queue.
    await page.goto(`${base}/equipe/circulacao/filas`);
    await until(page, () => page.evaluate((title) => document.activeElement.textContent === title, TITLE), "the first title");
    await page.keyboard.press("Enter");
    await page.waitForURL(/filas\/\d+$/);
    assert.deepEqual(await queue(page), ["1 Alves", "2 Brito", "3 Costa"]);
    await until(page, () => page.evaluate(() => document.activeElement.name === "reserva"), "the first hold");

    // The arrows choose; Alt with them shows the move, says it, and saves nothing.
    await page.keyboard.press("ArrowDown");
    assert.equal(await chosen(page), "Brito");
    await page.keyboard.press("Alt+ArrowUp");
    assert.deepEqual(await queue(page), ["1 Brito", "2 Alves", "3 Costa"]);
    assert.equal(await chosen(page), "Brito");
    assert.equal(await page.inputValue("input[name=posicao]"), "1");
    assert.match(await page.locator("[data-queue-said]").textContent(), /^Position 1, not saved yet/);
    assert.deepEqual(saved(dir), PATRONS);

    // Past the end nothing happens, and choosing another hold puts the rows back.
    await page.keyboard.press("Alt+ArrowUp");
    assert.deepEqual(await queue(page), ["1 Brito", "2 Alves", "3 Costa"]);
    await page.keyboard.press("ArrowDown");
    assert.deepEqual(await queue(page), PATRONS.map((surname, at) => `${at + 1} ${surname}`));
    assert.equal(await page.inputValue("input[name=posicao]"), "");
    assert.equal(await chosen(page), "Alves");

    // Down twice and back up twice is no move.
    for (const key of ["ArrowDown", "ArrowDown", "ArrowUp", "ArrowUp"]) await page.keyboard.press(`Alt+${key}`);
    assert.equal(await page.inputValue("input[name=posicao]"), "");

    // A position filled in and not saved is not lost by leaving: the browser asks first.
    await page.keyboard.press("Alt+ArrowDown");
    const asked = page.waitForEvent("dialog");
    const left = page.click(`a[href="/equipe/circulacao/filas"]`, { noWaitAfter: true });
    const dialog = await asked;
    assert.equal(dialog.type(), "beforeunload");
    await dialog.dismiss();
    await left;
    assert.equal(await page.inputValue("input[name=posicao]"), "2");
    await page.focus("input[name=reserva]:checked");
    await page.keyboard.press("Alt+ArrowUp");

    // Enter goes to the reason, and from there moves the hold, with the focus kept on it.
    for (const key of ["ArrowDown", "ArrowDown"]) await page.keyboard.press(`Alt+${key}`);
    assert.deepEqual(await queue(page), ["1 Brito", "2 Costa", "3 Alves"]);
    await page.keyboard.press("Enter");
    assert.equal(await chosen(page), "motivo");
    await page.keyboard.type("Synthetic reason");
    await Promise.all([page.waitForNavigation(), page.keyboard.press("Enter")]);
    assert.match(await page.locator(".codes-alert").textContent(), /from position 1 to position 3/);
    await until(page, async () => (await chosen(page)) === "Alves", "the hold moved");
    assert.deepEqual(await queue(page), ["1 Brito", "2 Costa", "3 Alves"]);
    assert.deepEqual(saved(dir), ["Brito", "Costa", "Alves"]);

    // The block of the title in the catalog counts its holds and opens the same queue
    // (docs/specs/catalog/listing.md, item 45n).
    await page.goto(`${base}/equipe/acervo`);
    const holds = page.locator('.instance-use[data-use="holds"] a');
    assert.equal(await holds.textContent(), "3 holds");
    await page.locator(".family-focus > summary").first().click();
    await holds.waitFor({ state: "visible" });
    await holds.focus();
    await page.keyboard.press("Enter");
    await page.waitForURL(/filas\/\d+$/);
    assert.deepEqual(await queue(page), ["1 Brito", "2 Costa", "3 Alves"]);
    assert.deepEqual(errors, []);
    console.log(`ok ${name}: the hold queue by keyboard`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit").catch(() => {});
    rmSync(dir, { recursive: true, force: true });
  }
}

for (const name of browsers) await run(name);
