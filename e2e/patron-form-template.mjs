// SPDX-License-Identifier: GPL-3.0-or-later
// The library's template of the patron form by keyboard
// (docs/specs/circulation/patron-form.md, items 15 to 28): a field moves and keeps the focus,
// Enter in a field writes nothing, leaving with changes asks first, and the form of a new
// patron opens as the template says, with the focus in its first field. With a template for a
// category, the form starts with the category and is drawn again on leaving it.
//
// Usage: node patron-form-template.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node patron-form-template.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

const dir = mkdtempSync(join(tmpdir(), "elzevir-patron-template-"));
writeFileSync(join(dir, "elzevir.lock"), "");
const password = "synthetic-admin-password";
execFileSync(
  binary,
  ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation"],
  { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
);
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO branches (id, name) VALUES (1, 'Central');
  INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12), (2, 'Visitante', 1);
  INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown, searchable)
    VALUES (1, 'Turma', 3, 0, 0, 0, 0, 0), (2, 'Entrada', 2, 0, 0, 0, 0, 0);
  INSERT INTO patron_field_options (id, field_id, label, position) VALUES (1, 1, '7A', 1), (2, 1, '8A', 2);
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

async function walk(name) {
  const browser = await playwright[name].launch();
  const page = await (await browser.newContext({ locale: "pt-BR" })).newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(`${base}/equipe/login`);
  await page.fill('[name="login"]', "admin");
  await page.fill('[name="password"]', password);
  await Promise.all([page.waitForURL(/\/equipe(?!\/login)/), page.keyboard.press("Enter")]);

  const address = `${base}/equipe/leitores/modelo`;
  const fields = () => page.locator('[name="campo"]').evaluateAll((all) => all.map((one) => one.value));
  const button = (value) => page.locator(`button[value="${value}"]`);
  const press = async (locator) => {
    await locator.focus();
    await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  };
  await page.goto(address);
  assert.deepEqual((await fields()).slice(0, 2), ["cardnumber", "surname"], name);

  // Twice up by keyboard: the focus goes with the field.
  await press(button("campo-sobe/surname"));
  assert.deepEqual((await fields()).slice(0, 2), ["surname", "cardnumber"], name);
  assert.equal(await page.evaluate(() => document.activeElement.value), "campo-sobe/surname", name);

  // Enter in a name sends the form and writes nothing.
  const phone = page.locator("li", { has: page.locator('[name="campo"][value="phone"]') });
  await phone.locator("summary").focus();
  await page.keyboard.press("Enter");
  await phone.locator('[name="rotulo"]').fill("WhatsApp");
  await phone.locator('[name="inicio_valor"]').fill("(77) ");
  await press(phone.locator('[name="rotulo"]'));
  assert.equal(await phone.locator('[name="rotulo"]').inputValue(), "WhatsApp", name);
  assert.ok(await page.locator("#patron-template-unsaved").isVisible(), name);

  // Leaving with changes asks first; staying keeps them.
  const asked = page.waitForEvent("dialog");
  const leaving = page.goto(address).catch(() => {});
  const dialog = await asked;
  assert.equal(dialog.type(), "beforeunload", name);
  await dialog.dismiss();
  await leaving;
  assert.equal(await phone.locator('[name="rotulo"]').inputValue(), "WhatsApp", name);

  // A new section by Enter in its name, and two marked fields into it.
  await page.fill('[name="secao_nova"]', "Escola");
  await press(page.locator('[name="secao_nova"]'));
  await page.check('[name="marcado"][value="extra:1"]');
  await page.check('[name="marcado"][value="extra:2"]');
  await page.selectOption('[name="levar_para"]', "1");
  await press(button("levar"));
  const line = (entry) => page.locator("li", { has: page.locator(`[name="campo"][value="${entry}"]`) });
  for (const [entry, control, value] of [["extra:1", "inicio_valor", "2"], ["extra:2", "inicio", "hoje"]]) {
    await line(entry).locator("summary").click();
    await line(entry).locator(`select[name="${control}"]`).selectOption(value);
  }
  await line("address").locator('[name="exigencia"]').selectOption("folded");
  await press(button("salvar"));
  assert.match(page.url(), /feito=salvo$/, name);
  assert.equal(await page.evaluate(() => document.activeElement.id), "patron-template-said", name);

  // The form of a new patron.
  await page.goto(`${base}/equipe/leitores/novo`);
  assert.equal(await page.evaluate(() => document.activeElement.name), "surname", name);
  assert.equal(await page.getByLabel("WhatsApp").inputValue(), "(77) ".trim(), name);
  const school = page.locator(".patron-section", { hasText: "Escola" });
  assert.equal(await school.locator("select").inputValue(), "2", name);
  assert.match(await school.locator('[type="date"]').inputValue(), /^\d{4}-\d\d-\d\d$/, name);
  assert.ok(await page.locator('.patron-more [name="address"]').count(), name);
  // Nothing wider than the screen of a phone.
  await page.setViewportSize({ width: 375, height: 800 });
  for (const path of ["/equipe/leitores/novo", "/equipe/leitores/modelo"]) {
    await page.goto(`${base}${path}`);
    const wider = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    assert.ok(wider <= 0, `${name}: ${path} is ${wider}px wider than the screen`);
  }
  await page.setViewportSize({ width: 1280, height: 800 });

  // A category with its own form, which has no phone.
  const visitor = `${address}?categoria=2`;
  await page.goto(visitor);
  await line("phone").locator('[name="exigencia"]').selectOption("hidden");
  await press(button("salvar"));
  assert.match(page.url(), /categoria=2&feito=salvo$/, name);
  await page.goto(`${base}/equipe/leitores/novo`);
  const focused = () => page.evaluate(() => document.activeElement.name);
  assert.equal(await focused(), "category", name);
  await page.getByLabel("WhatsApp").fill("(77) 3333");
  await page.fill('[name="surname"]', "Lima");
  // An arrow chooses and draws nothing yet; leaving the category draws its form.
  await page.locator('[name="category"]').focus();
  await page.keyboard.press("ArrowDown");
  assert.equal(await page.locator('[name="phone"]').count(), 1, name);
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Tab")]);
  assert.equal(await page.locator('[name="phone"]').count(), 0, name);
  assert.equal(await page.inputValue('[name="surname"]'), "Lima", name);
  assert.equal(await focused(), "surname", name);
  // With the mouse it is drawn on choosing, and what was typed comes back.
  await Promise.all([page.waitForEvent("load"), page.selectOption('[name="category"]', "1")]);
  assert.equal(await page.getByLabel("WhatsApp").inputValue(), "(77) 3333", name);
  await page.goto(visitor);
  await page.locator(".content-remove summary").click();
  await press(button("original"));

  // Back to the original form, for the next browser.
  await page.goto(address);
  await page.locator(".content-remove summary").click();
  await press(button("original"));
  assert.deepEqual((await fields()).slice(0, 2), ["cardnumber", "surname"], name);
  await line("address").locator('[name="exigencia"]').selectOption("optional");
  await press(button("salvar"));
  assert.deepEqual(errors, [], name);
  await browser.close();
  console.log(`${name}: the template of the patron form works by keyboard`);
}

try {
  for (const name of browsers) await walk(name);
} finally {
  const gone = once(server, "exit");
  server.kill();
  await gone;
  rmSync(dir, { recursive: true, force: true });
}
