// SPDX-License-Identifier: GPL-3.0-or-later
// The values a new record starts with (docs/specs/catalog/record-creation.md, items 37 to
// 46; evolution roadmap item W3-15), by keyboard: kept from the form of a new family,
// marked in the next one until the cataloger passes by them, and replaced at the second
// press of the button. Then the record templates (docs/specs/catalog/record-templates.md,
// items 13 to 15), by keyboard too: made from the Administration page, its fields moved with
// the focus staying on the button, counted, saved and turned on. Last, the form of a record
// drawn by the template (items 1b to 1e, 4 and 6): what it hides is named, found and kept.
//
// Usage: node record-defaults.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node record-defaults.mjs <elzevir binary> [browser ...]");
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

async function check(name, browser, base) {
  const context = await browser.newContext({ viewport: { width: 1366, height: 768 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("[name=login]", "admin");
  await page.fill("[name=password]", password);
  await page.press("[name=password]", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  const form = page.locator("form.new-record");
  const place = form.locator('[data-part="instance"] .form-field[data-change="Place"]');
  const open = async () => {
    await page.goto(`${base}/equipe/acervo`);
    await page.locator('[data-action="new-family"]').press("Enter");
    await form.waitFor();
  };
  const keep = form.locator('[data-action="keep-defaults"]');
  const answer = form.locator(".defaults-answer");

  // Kept from the form, which stays open and creates nothing.
  await open();
  await form.locator('[data-term="title"] input').first().fill(`Cartas do cais ${name}`);
  await place.locator("input").fill(`Recife ${name}`);
  await keep.press("Enter");
  // With two browsers the second one finds the set of the first.
  await answer.waitFor();
  if ((await keep.textContent()) === "Substituir os valores padrão") await keep.press("Enter");
  await page.waitForFunction(() => document.querySelector(".defaults-answer")?.textContent.startsWith("Guardados como valores padrão de Texto"));
  assert.equal(await place.locator("input").inputValue(), `Recife ${name}`);

  // The next record starts with it, marked until the cataloger passes by the field.
  await open();
  assert.equal(await place.locator("input").inputValue(), `Recife ${name}`);
  assert.equal(await form.locator('[data-term="title"] input').first().inputValue(), "");
  assert.equal((await place.locator(".inherited-mark").textContent()).trim(), "valor padrão");
  await place.locator("input").focus();
  await page.waitForFunction(() => !document.activeElement.closest(".form-field").hasAttribute("data-inherited"));
  // Nothing was typed, so closing asks nothing.
  await form.locator('[data-action="cancel-new"]').press("Enter");
  await form.waitFor({ state: "detached" });

  // Changing the set: the first press asks, the second replaces.
  await open();
  await place.locator("input").fill(`Olinda ${name}`);
  await keep.press("Enter");
  await page.waitForFunction(() => /já tem valores padrão/.test(document.querySelector(".defaults-answer")?.textContent));
  assert.equal(await keep.textContent(), "Substituir os valores padrão");
  assert.ok(await keep.evaluate((button) => button === document.activeElement), `${name}: the focus stays on the button`);
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelector(".defaults-answer")?.textContent.startsWith("Guardados"));

  // The page of the sets, from the Administration hub.
  await page.goto(`${base}/equipe/admin`);
  await page.getByRole("link", { name: "Valores padrão do registro novo" }).first().press("Enter");
  await page.waitForURL(/valores-padrao/);
  await page.locator(".record-defaults-values", { hasText: `Olinda ${name}` }).waitFor();
  await templates(page, name, base);
  await page.setViewportSize({ width: 1366, height: 768 });
  await drawn(page, name, base);
  await context.close();
}

/** The form of a new record, and then of the stored one, by the template. */
async function drawn(page, name, base) {
  const form = page.locator("form.new-record");
  const field = (within, change) => within.locator(`.form-field[data-change="${change}"]`).first();
  const choice = form.locator(".form-lens-choice");
  const all = form.locator(".form-show-all");
  const told = () => page.locator(".form-outside:not([hidden]) .form-outside-list button").allTextContents();
  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').press("Enter");
  await form.waitFor();
  assert.equal(await choice.locator("option:checked").textContent(), `Pelo tipo de registro: Tese ${name}`);
  const title = field(form.locator('[data-part="work"]'), "Title").locator("input");
  const summary = field(form, "Summary");
  const place = field(form, "Place");
  assert.ok(!(await summary.isVisible()), `${name}: the summary is out of sight`);
  // The default place is out of the template, and the form says so.
  const before = await told();
  assert.ok(before.includes(await place.getAttribute("data-name")), `${name}: ${before}`);
  await title.fill(`O farol de sal ${name}`);

  // Found by its name, it shows with the others; a second press puts them away.
  await page.keyboard.press("Control+/");
  await page.keyboard.type("resumo");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement.closest(".form-field")?.dataset.change === "Summary");
  assert.equal(await all.getAttribute("aria-pressed"), "true");
  assert.deepEqual(await told(), []);
  await page.keyboard.type("Um farol que ninguém vê.");
  await all.press("Enter");
  assert.ok(!(await summary.isVisible()));
  assert.deepEqual(new Set(await told()), new Set([...before, await summary.getAttribute("data-name")]));
  // The keys between groups pass over what does not show.
  await title.focus();
  for (let at = 0; at < 6; at++) await page.keyboard.press("Alt+PageDown");
  assert.ok(await page.evaluate(() => !document.activeElement.closest(".form-section-out")), `${name}: the keys stay in the template`);

  // Another choice, by keyboard: the form changes and what was typed does not.
  const choose = async (label) => {
    await choice.focus();
    const drawn = page.waitForResponse((answer) => answer.url().includes("modelo="));
    await choice.selectOption({ label });
    await drawn;
    await page.waitForFunction(() => {
      const select = document.querySelector("form.new-record .form-lens-choice");
      return select.value === select.dataset.drawn && document.activeElement === select;
    });
  };
  await choose("Completo");
  assert.ok(await summary.isVisible());
  assert.equal(await all.count(), 0);
  assert.equal(await summary.locator("textarea, input").inputValue(), "Um farol que ninguém vê.");
  await choose(`Tese ${name}`);
  assert.ok(!(await summary.isVisible()));
  assert.equal(await title.inputValue(), `O farol de sal ${name}`);

  // Created with what is out of sight, and the choice goes with it.
  const kept = page.waitForResponse((answer) => /instancia\/\d+\/modelo$/.test(answer.url()));
  await title.press("Control+Enter");
  const instance = (await kept).url().match(/instancia\/(\d+)/)[1];
  assert.equal((await kept).status(), 204);
  await form.waitFor({ state: "detached" });
  const card = page.locator('.family-focus[open] .card[data-level="work"]').first();
  await card.waitFor();
  const edit = card.locator("form.record-form");
  await card.focus();
  await page.keyboard.press("F2");
  await edit.waitFor();
  assert.equal(await edit.locator(".form-lens-choice option:checked").textContent(), `Tese ${name}`);
  assert.ok(!(await field(edit, "Summary").isVisible()));
  const named = await page.locator(".card .form-outside:not([hidden]) button").allTextContents();
  assert.ok(named.includes(await field(edit, "Summary").getAttribute("data-name")), `${name}: ${named}`);

  // Saving another field sends that field alone.
  await field(edit, "Title").locator("input").fill(`O farol de vidro ${name}`);
  const sent = page.waitForRequest((request) => request.method() === "POST" && /\/obra\/\d+$/.test(request.url()));
  await field(edit, "Title").locator("input").press("Control+Enter");
  const body = (await sent).postDataJSON();
  assert.deepEqual(body.changes, [{ Title: `O farol de vidro ${name}` }]);
  await page.waitForFunction((title) => document.querySelector('.card form.record-form [data-change="Title"] input')?.defaultValue === title, `O farol de vidro ${name}`);
  const stored = await page.request.get(`${base}/equipe/acervo/instancia/${instance}/campos?level=work`);
  assert.match(await stored.text(), /Um farol que ninguém vê\./);
  // The button of the notice goes to the field.
  await edit.locator(".form-outside button", { hasText: await field(edit, "Summary").getAttribute("data-name") }).press("Enter");
  await page.waitForFunction(() => document.activeElement.closest(".form-field")?.dataset.change === "Summary");

  await asks(page, name, base);
  await sources(page, name, base);

  // Off, so that the next browser starts with no template on.
  await page.goto(`${base}/equipe/admin/modelos-de-cadastro`);
  const row = page.locator(".form-template-list > li", { hasText: `Tese ${name}` });
  await row.locator('button[value="desliga"]').press("Enter");
  await page.waitForFunction(() => document.activeElement?.textContent.includes("desligado"));
}

/** What the template requires, names, helps with and starts, in the form of a new record. */
async function asks(page, name, base) {
  await page.goto(`${base}/equipe/admin/modelos-de-cadastro`);
  await page.locator(".form-template-list > li", { hasText: `Tese ${name}` }).locator("a").first().press("Enter");
  for (const value of ["obra:summary", "instancia:extent"]) {
    const mark = page.locator(`input[name="inclui"][value="${value}"]`);
    await page.locator("details.rule-group", { has: mark }).locator("summary").press("Enter");
    await mark.press("Space");
  }
  await page.locator('button[value="incluir"]').press("Enter");
  await page.waitForFunction(() => document.activeElement?.textContent.includes("Campos postos"));
  const line = (value) => page.locator(".form-template-fields > li", { has: page.locator(`input[name="campo"][value="${value}"]`) });
  const open = async (value) => {
    await line(value).locator("details > summary").press("Enter");
    return line(value);
  };
  const thesis = await open("obra:summary");
  await thesis.locator('[name="exigencia"]').selectOption("required");
  await thesis.locator('[name="rotulo"]').fill("Resumo da tese");
  await thesis.locator('[name="ajuda"]').fill("Até 300 palavras.");
  await (await open("instancia:extent")).locator('[name="inicio_valor"]').fill("1 v.");
  await page.locator('.form-actions button[value="salvar"]').press("Enter");
  await page.waitForFunction(() => document.activeElement?.textContent.includes("Modelo salvo."));

  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').press("Enter");
  const form = page.locator("form.new-record");
  await form.waitFor();
  const field = (change) => form.locator(`.form-field[data-change="${change}"]`).first();
  const summary = field("Summary");
  const text = summary.locator("textarea");
  const extent = field("Extent").locator("input");
  const label = () => summary.locator(".form-label > span").textContent();
  const describedBy = () => text.evaluate((one) => document.getElementById(one.getAttribute("aria-describedby"))?.textContent ?? null);
  assert.match(await label(), /^Resumo da tese .*obrigatório$/s);
  assert.equal(await describedBy(), "Até 300 palavras.");
  assert.equal(await extent.inputValue(), "1 v.");

  // Another choice takes the starting value nobody confirmed, and the library's words.
  const choice = form.locator(".form-lens-choice");
  const choose = async (label) => {
    await choice.selectOption({ label });
    await page.waitForFunction(() => {
      const select = document.querySelector("form.new-record .form-lens-choice");
      return select.value === select.dataset.drawn;
    });
  };
  await choose("Completo");
  assert.equal(await extent.inputValue(), "");
  assert.match(await label(), /^Resumo .*obrigatório$/s);
  assert.doesNotMatch(await label(), /tese/);
  assert.equal(await describedBy(), null);
  await choose(`Tese ${name}`);
  assert.equal(await extent.inputValue(), "1 v.");
  assert.equal(await describedBy(), "Até 300 palavras.");
  // Written over, it is the person's.
  await extent.fill("2 v.");
  await choose("Completo");
  assert.equal(await extent.inputValue(), "2 v.");
  await choose(`Tese ${name}`);

  // Without the summary nothing is created: the field is named and has the focus.
  const title = form.locator('[data-part="work"] .form-field[data-change="Title"] input').first();
  await title.fill(`O farol de areia ${name}`);
  await title.press("Control+Enter");
  await page.waitForFunction(() => document.activeElement.closest(".form-field")?.dataset.change === "Summary");
  assert.match(await summary.locator(".field-error").textContent(), /exige “Resumo da tese”/);
  await page.keyboard.type("Areia e luz.");
  const created = page.waitForResponse((answer) => answer.request().method() === "POST" && /acervo\/nova$/.test(answer.url()));
  await page.keyboard.press("Control+Enter");
  assert.equal((await created).status(), 201);
  await form.waitFor({ state: "detached" });
}

/**
 * Where the values of a field come from: a list of the library, one value only, and what
 * another template does to what was typed (record-templates.md, items 21 to 26).
 */
async function sources(page, name, base) {
  const pages = `${base}/equipe/admin/modelos-de-cadastro`;
  const said = (text) => page.waitForFunction((wanted) => document.activeElement?.textContent.includes(wanted), text);
  await page.goto(pages);
  await page.locator('#content a[href$="/listas"], main a[href$="/listas"]').first().press("Enter");
  await page.waitForURL(/listas$/);
  await page.locator('input[name="nome"]').fill(`Editoras ${name}`);
  await page.locator('textarea[name="valores"]').fill("Aurora\nFarol");
  await page.locator('.form-actions button').press("Enter");
  await said("Lista criada.");

  // A template without the source, to pick by hand.
  await page.goto(pages);
  await page.fill('input[name="nome"]', `Livre ${name}`);
  await page.locator('input[name="base"][value="titulos"]').press("Space");
  await page.locator('button[value="novo"]').press("Enter");
  await said("Modelo criado");
  await page.goto(pages);
  await page.locator(".form-template-list > li", { hasText: `Livre ${name}` }).locator('button[value="liga"]').press("Enter");
  await said("O modelo está ligado.");

  await page.locator(".form-template-list > li", { hasText: `Tese ${name}` }).locator("a").first().press("Enter");
  const agent = "instancia:provisionActivity.agent";
  const mark = page.locator(`input[name="inclui"][value="${agent}"]`);
  await page.locator("details.rule-group", { has: mark }).locator("summary").press("Enter");
  await mark.press("Space");
  await page.locator('button[value="incluir"]').press("Enter");
  await said("Campos postos");
  const line = (value) => page.locator(".form-template-fields > li", { has: page.locator(`input[name="campo"][value="${value}"]`) });
  for (const value of [agent, "obra:contribution"]) await line(value).locator("details > summary").press("Enter");
  await line(agent).locator('[name="fonte"]').selectOption({ label: `Lista da biblioteca: Editoras ${name}` });
  await line("obra:contribution").locator('[name="unico"]').press("Space");
  await line("obra:contribution").locator('[name="tipo"][value="person"]').press("Space");
  await page.locator('.form-actions button[value="salvar"]').press("Enter");
  await said("Modelo salvo.");

  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').press("Enter");
  const form = page.locator("form.new-record");
  await form.waitFor();
  const field = (change) => form.locator(`.form-field[data-change="${change}"]`).first();
  const choose = async (label) => {
    await form.locator(".form-lens-choice").selectOption({ label });
    await page.waitForFunction(() => {
      const select = document.querySelector("form.new-record .form-lens-choice");
      return select.value === select.dataset.drawn;
    });
  };
  const publisher = field("Publisher");
  const labels = () => publisher.locator("option").allTextContents();
  assert.deepEqual(await labels(), ["", "Aurora", "Farol"]);
  await publisher.locator("select").selectOption("Farol");

  // One contributor, and only a person: no second row.
  const people = field("Contributions");
  const add = people.locator(".row-add");
  await add.press("Enter");
  assert.equal(await people.locator(".form-rows > .form-row").count(), 1);
  assert.equal(await add.isVisible(), false);
  assert.deepEqual(await people.locator(".form-rows .cell-kind option").evaluateAll((all) => all.map((one) => one.value)), ["person"]);
  await people.locator(".cell-heading").first().fill("Lima, Ana");

  // The other template takes any text, and what was chosen stays; then back.
  await choose(`Livre ${name}`);
  const typed = publisher.locator("input");
  assert.equal(await typed.inputValue(), "Farol");
  assert.equal(await people.locator(".form-rows .cell-heading").inputValue(), "Lima, Ana");
  await typed.fill("Outra", { force: true }).catch(() => typed.evaluate((one) => { one.value = "Outra"; }));
  await choose(`Tese ${name}`);
  assert.equal(await publisher.locator("select").inputValue(), "Outra");
  assert.equal((await labels()).at(-1), "Outra (fora da lista)");
  assert.equal(await people.locator(".form-rows .cell-heading").inputValue(), "Lima, Ana");

  // From outside the list nothing is created; the field is named and has the focus.
  await field("Summary").locator("textarea").fill("Luz.");
  const title = form.locator('[data-part="work"] .form-field[data-change="Title"] input').first();
  await title.fill(`O farol de sal ${name}`);
  await title.press("Control+Enter");
  await page.waitForFunction(() => document.activeElement.closest(".form-field")?.dataset.change === "Publisher");
  assert.match(await publisher.locator(".field-error").textContent(), /“Outra” não está na lista/);
  await publisher.locator("select").selectOption("Aurora");
  const created = page.waitForResponse((answer) => answer.request().method() === "POST" && /acervo\/nova$/.test(answer.url()));
  await publisher.locator("select").press("Control+Enter");
  assert.equal((await created).status(), 201);
  await form.waitFor({ state: "detached" });
}

async function templates(page, name, base) {
  const asked = [];
  page.on("dialog", async (dialog) => {
    asked.push(dialog.type());
    await dialog.accept();
  });
  // The value of the focused button, once the page answered.
  const focused = async (value) => {
    await page.waitForFunction((wanted) => document.activeElement?.value === wanted, value);
  };
  const said = (text) => page.waitForFunction((wanted) => document.activeElement?.textContent.includes(wanted), text);
  const press = (value) => page.locator(`button[value="${value}"]:not([aria-hidden])`).first().press("Enter");
  const order = () => page.locator('input[name="campo"]').evaluateAll((fields) => fields.map((field) => field.value));

  await page.goto(`${base}/equipe/admin`);
  await page.getByRole("link", { name: "Modelos de cadastro" }).first().press("Enter");
  await page.waitForURL(/modelos-de-cadastro$/);
  await page.fill('input[name="nome"]', `Tese ${name}`);
  await page.locator('input[name="base"][value="titulos"]').focus();
  await page.keyboard.press("Space");
  await press("novo");
  await page.waitForURL(/modelos-de-cadastro\/\d+/);
  await said("Modelo criado, desligado.");
  assert.deepEqual(await order(), ["obra:title", "instancia:title"]);

  // Two fields from the list of what is not shown, and one of them up.
  for (const field of ["obra:contribution", "obra:subject"]) {
    const mark = page.locator(`input[name="inclui"][value="${field}"]`);
    await page.locator("details.rule-group", { has: mark }).locator("summary").press("Enter");
    await mark.press("Space");
  }
  await press("incluir");
  await said("Campos postos no fim da seção escolhida.");
  assert.deepEqual(await order(), ["obra:title", "obra:contribution", "obra:subject", "instancia:title"]);
  await press("campo-sobe/obra:subject");
  await focused("campo-sobe/obra:subject");
  assert.deepEqual(await order(), ["obra:title", "obra:subject", "obra:contribution", "instancia:title"]);
  await press("campo-desce/obra:contribution");
  await focused("campo-desce/obra:contribution");
  // The last of its section goes to the start of the next one, before the title there.
  assert.deepEqual(await order(), ["obra:title", "obra:subject", "obra:contribution", "instancia:title"]);
  const sections = await page.locator(".form-template-section").evaluateAll((all) => all.map((one) => one.querySelectorAll('input[name="campo"]').length));
  assert.deepEqual(sections, [2, 2]);
  assert.deepEqual(asked, [], `${name}: the buttons of the form ask nothing`);

  // For the texts: the preview counts, and Enter in a field counts too and saves nothing.
  const text = page.locator('input[name="uso"][value="conteudo:txt"]');
  await page.locator("details.rule-group", { has: text }).locator("summary").press("Enter");
  await text.press("Space");
  await page.locator('input[name="nome"]').press("Enter");
  // The browsers before this one left their texts in the catalog.
  await said(name === browsers[0] ? "Prévia, ainda sem salvar: hoje nenhum registro é dos tipos marcados." : "Prévia, ainda sem salvar: este modelo se destina a");
  assert.ok(await page.locator("#form-template-unsaved").isVisible());
  await press("salvar");
  await said("Modelo salvo.");
  assert.equal(await page.locator("#form-template-unsaved").count(), 0);

  // On, from the list.
  await page.locator('main a[href="/equipe/admin/modelos-de-cadastro"], #content a[href="/equipe/admin/modelos-de-cadastro"]').first().press("Enter");
  const row = page.locator(".form-template-list > li", { hasText: `Tese ${name}` });
  await row.locator('button[value="liga"]').press("Enter");
  await said("O modelo está ligado.");
  assert.match(await row.textContent(), /Ligado/);
  // The page is as wide as a phone when the window is.
  await page.setViewportSize({ width: 360, height: 740 });
  await row.locator("a").first().press("Enter");
  await page.locator('input[name="campo"]').first().waitFor({ state: "attached" });
  const wider = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  assert.ok(wider <= 0, `${name}: the page is ${wider}px wider than a phone`);
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-record-defaults-"));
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
