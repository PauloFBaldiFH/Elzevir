// SPDX-License-Identifier: GPL-3.0-or-later
// What a record misses, on its blocks (docs/specs/catalog/quality-rules.md, items 16 to 20;
// evolution roadmap item W3-15): the filter "To fill in" finds the record, the mark of a
// block goes by keyboard to the first field that misses a value, and the field filled and
// saved takes the mark off and the record out of the filter, without a reload. Then the
// cataloger's list (items 23 to 28): from the Catalog hub, by keyboard, to the titles
// received, to the Instance's block, and off the list with the focus on the next title.
//
// Usage: node quality-marks.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node quality-marks.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

async function serve(dir) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--lang", "pt-BR", "--listen", "127.0.0.1:0", "--insecure-cookies"]);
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

/** The property of the field with the focus, and whether nothing covers its control. */
const focused = (page) =>
  page.evaluate(() => {
    const at = document.activeElement;
    const box = at.getBoundingClientRect();
    const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
    const field = at.closest(".form-field");
    return { error: field?.dataset.error, term: field?.dataset.term, seen: at.contains(top) };
  });

async function save(form) {
  const page = form.page();
  await Promise.all([
    page.waitForResponse((response) => response.request().method() === "POST" && response.ok()),
    form.locator('button[type="submit"]').first().click(),
  ]);
}

/** Two titles received on an order, as the store leaves them, and the hub's way to them. */
async function queue(name, page, base, title) {
  const received = [`Mapa das marés ${name}`, `Diário do farol ${name}`];
  const database = new DatabaseSync(join(dir, "elzevir.db"));
  const work = database.prepare("SELECT id FROM works WHERE title = ?").get(title).id;
  database.exec("PRAGMA busy_timeout = 5000; DELETE FROM quality_rules; DELETE FROM instances_to_catalog");
  for (const [at, text] of received.entries()) {
    const { lastInsertRowid } = database.prepare("INSERT INTO instances (work_id, title) VALUES (?, ?)").run(work, text);
    database.prepare("INSERT INTO instances_to_catalog (instance_id, origin, since) VALUES (?, 'order', ?)").run(lastInsertRowid, `2027-01-0${at + 1}`);
  }
  database.close();

  await page.goto(`${base}/equipe/modulo/catalogo`);
  const line = page.getByRole("link", { name: "2 títulos recebidos a catalogar" });
  await line.press("Enter");
  await page.waitForURL(/a-catalogar/);
  const active = () => page.evaluate(() => (document.activeElement.ariaLabel ?? document.activeElement.textContent).trim());
  assert.equal(await active(), received[0], `${name}: the list starts on the title that waits longest`);

  // Enter opens it in the catalog, with the focus on its Instance.
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement?.dataset.level === "instance");
  const focusedTitle = await page.evaluate(() => document.activeElement.textContent);
  assert.ok(focusedTitle.includes(received[0]), `${name}: ${focusedTitle}`);

  // Done: the focus goes to the button of the title that took its place.
  await page.goBack();
  await page.waitForURL(/a-catalogar/);
  await page.getByRole("button", { name: `Catalogação pronta: ${received[0]}` }).press("Enter");
  await page.waitForURL(/feito=/);
  assert.match(await page.locator(".codes-saved").textContent(), new RegExp(received[0]));
  assert.equal(await active(), `Catalogação pronta: ${received[1]}`);
  await page.keyboard.press("Enter");
  await page.getByText("Nenhum título espera catalogação.").waitFor();
}

async function check(name, browser, base) {
  const context = await browser.newContext({ viewport: { width: 1366, height: 768 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("[name=login]", "admin");
  await page.fill("[name=password]", password);
  await page.press("[name=password]", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  // A fictional record with its titles and nothing else.
  const title = `Cartas do cais ${name}`;
  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').press("Enter");
  const created = page.locator("form.new-record");
  await created.locator('[data-term="title"] input').first().fill(title);
  // The page goes to the new record by itself.
  await Promise.all([page.waitForEvent("load"), save(created)]);

  // Three properties expected, saved on their page by their marks.
  await page.goto(`${base}/equipe/admin/qualidade`);
  for (const rule of ["obra:subject", "obra:summary", "instancia:provisionActivity.date"]) {
    const mark = page.locator(`input[name="regra"][value="${rule}"]`);
    await mark.evaluate((input) => { input.closest("details").open = true; });
    await mark.check();
  }
  await page.locator('button[value="salvar"]').click();
  await page.waitForURL(/feito=salvo/);

  // The menu of the strip, once the index has the record.
  const family = page.locator(".family", { hasText: title });
  const list = `${base}/equipe/acervo?q=${encodeURIComponent(title)}`;
  for (let tries = 0; tries < 100 && !(await family.count()); tries += 1) {
    await page.goto(list);
    await page.waitForTimeout(100);
  }
  const menu = page.locator('[data-menu="incomplete"]');
  await menu.locator("summary").press("Enter");
  await menu.getByRole("link", { name: "Instância: Data de publicação" }).press("Enter");
  await page.waitForURL(/incomplete=instancia/);
  const filtered = page.url();
  assert.equal(await family.count(), 1, `${name}: the filter keeps the text searched`);

  // The Work's block: two missing, and the button goes to the first of them.
  const work = family.locator(".card-work");
  const instance = family.locator(".card-instance");
  assert.match(await work.locator(".missing-mark").textContent(), /^\s*faltam 2: /);
  await work.locator(".missing-mark").focus();
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement?.closest(".form-field[data-expected]"));
  let at = await focused(page);
  assert.ok(at.seen, `${name}: the field is covered`);
  const first = await work.locator(".form-field[data-expected]").first().getAttribute("data-error");
  assert.equal(at.error, first, `${name}: the first field that misses a value`);
  assert.equal(await work.locator(".expected-mark").count(), 2);

  // The summary filled and saved: one still missing, said by the block with no reload.
  await work.locator('.form-field[data-error="summary"] textarea').fill("Um resumo fictício.");
  await save(work.locator(".record-form"));
  await page.waitForFunction((card) => /falta 1:/.test(card.querySelector(".missing-mark")?.textContent ?? ""), await work.elementHandle());

  // The Instance's date: its only one, so the mark leaves, and the record leaves the filter.
  await page.goto(filtered);
  await instance.locator(".missing-mark").focus();
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement?.closest(".form-field[data-expected]"));
  at = await focused(page);
  assert.deepEqual([at.error, at.seen], ["date", true], `${name}: the date`);
  await page.keyboard.type("2001");
  await save(instance.locator(".record-form"));
  await instance.locator(".missing-mark").waitFor({ state: "detached" });
  await page.goto(filtered);
  assert.equal(await family.count(), 0, `${name}: filled, and off the list`);
  // Its chip says the filter, and drops it.
  const chip = page.locator(".chip-filter", { hasText: "Falta preencher: Instância: Data de publicação" });
  await chip.click();
  await page.locator('.advanced-stale button').click();
  await family.waitFor();
  assert.ok(!page.url().includes("incomplete="), `${name}: ${page.url()}`);
  await queue(name, page, base, title);
  await context.close();
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-quality-marks-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base);
      console.log(`${name}: passed`);
    } finally {
      await browser.close();
    }
  }
} finally {
  const gone = new Promise((resolve) => server.once("close", resolve));
  server.removeAllListeners("exit");
  server.kill();
  await gone;
  rmSync(dir, { recursive: true, force: true });
}
