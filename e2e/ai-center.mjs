// SPDX-License-Identifier: GPL-3.0-or-later
// The AI Center by keyboard (docs/specs/interface/assistant.md, section 2). From the
// Administration page: chooses a provider, types a fictional key, reads that the provider
// did not answer, types a model, turns a function on, sees the photo button in a new record
// with no restart, turns AI off and removes the key. Then registers a key that is only of
// whoever types it, and sees in the panel whose key answers. The key is on no page, and every page
// fits a phone's width in both languages.
//
// The provider's name never resolves (`.invalid`, RFC 2606), so nothing leaves the machine.
// What only a real answer proves, that a model reads images, is written to the database.
//
// Usage: node ai-center.mjs <elzevir binary> [browser ...]
// With ELZEVIR_SHOTS=<folder outside the repository>, it leaves pictures of each state there.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node ai-center.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const key = "fictional-key-0123456789-wxyz";
const center = "/equipe/admin/ia";
const shots = process.env.ELZEVIR_SHOTS;

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-ai-center-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT OR IGNORE INTO staff_permissions SELECT id, 'assistant' FROM staff_accounts");
  db.close();
  return dir;
}

async function serve(dir, lang) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies", "--lang", lang]);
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

async function signIn(browser, base) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 2 });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  return page;
}

/** Every width from a phone's up: nothing wider than the screen, and no key on the page. */
async function look(page, name, state) {
  assert.ok(!(await page.content()).includes(key.slice(0, -4)), `${name}: the key is on the page (${state})`);
  for (const width of [320, 390, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    const wide = await page.evaluate(() => {
      const edge = document.documentElement.clientWidth;
      return [...document.querySelectorAll("main *")]
        .filter((one) => one.checkVisibility() && one.getBoundingClientRect().right > edge + 1)
        .map((one) => `${one.tagName}.${one.className}#${one.id}`);
    });
    assert.deepEqual(wide, [], `${name}: wider than ${width}px (${state})`);
    if (shots && width !== 320) {
      await page.screenshot({ path: join(shots, `${name}-${state}-${width}.png`), fullPage: true });
    }
  }
}

async function check(name, browser, base, dir) {
  const page = await signIn(browser, base);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const focused = () => page.evaluate(() => document.activeElement?.getAttribute("role"));
  const arrives = async (done, act) => {
    await Promise.all([page.waitForURL(`${base}${center}?feito=${done}`), act()]);
    await page.waitForLoadState();
    // The browser gives the initial focus when it first draws the page, which may be after
    // the page has loaded.
    await page
      .waitForFunction(() => document.activeElement?.matches("[role]"), null, { timeout: 5000 })
      .catch(() => {});
    assert.equal(await focused(), "status", `${name}: the focus goes to what happened (${done})`);
  };
  const press = (selector) => page.locator(selector).press("Enter");
  const state = () => page.getAttribute("[data-ai-state]", "data-ai-state");
  const offered = async () => {
    // The address sends the browser to the catalog, which opens the form.
    await page.goto(`${base}/equipe/acervo/nova`);
    await page.waitForSelector(".new-record-panel .record-form");
    const found = await page.locator('[data-action="photo-open"]').count();
    await page.goto(base + center);
    return found > 0;
  };

  await page.goto(`${base}/equipe/admin`);
  await press(`main a[href="${center}"]`);
  await page.waitForURL(base + center);
  assert.equal(await state(), "off");
  assert.equal(await page.isVisible("#ai-address"), false, `${name}: only "other" asks for an address`);
  assert.equal(await page.locator("#ai-model-photos").count(), 0, `${name}: models wait for the key`);
  assert.equal(await page.isVisible("[data-ai-first]"), true, `${name}: the page explains before it asks`);
  await look(page, name, "empty");

  await page.selectOption("#ai-preset", "other");
  await page.fill("#ai-name", "Fictional provider");
  await page.fill("#ai-address", "https://provider.invalid/v1/chat/completions");
  await page.fill("#ai-key", key);
  const asked = page.waitForEvent("dialog");
  const leaving = press('main a[href$="/historico"]');
  const question = await asked;
  assert.equal(question.type(), "beforeunload", `${name}: leaving with a key typed asks first`);
  await question.dismiss();
  await leaving;
  assert.equal(await page.inputValue("#ai-key"), key, `${name}: and staying keeps what was typed`);
  // The first key says whose it is, and nothing comes marked.
  assert.equal(await page.locator('input[name="whose"]:checked').count(), 0, `${name}: nobody answers for the person`);
  await page.press("#ai-key", "Enter");
  assert.equal(await page.evaluate(() => document.querySelector(".ai-center-provider").checkValidity()), false);
  await page.locator('input[name="whose"][value="library"]').press("Space");
  await arrives("provedor", () => page.press("#ai-key", "Enter"));
  assert.equal(await page.locator('input[name="whose"]').count(), 0, `${name}: it is asked only once`);
  assert.match(await page.innerText("[data-ai-key]"), /wxyz/);
  assert.equal(await page.inputValue("#ai-key"), "", `${name}: the field comes back empty`);
  assert.match(await page.innerText("[data-ai-listing]"), /did not answer/);

  await page.fill("#ai-model-photos", "fictional-vision");
  await page.fill("#ai-model-suggestions", "fictional-text");
  await arrives("testado", () => press('button[value="test"]'));
  assert.ok((await page.locator('[data-ai-step="failed"]').count()) > 0);
  assert.equal(await page.isDisabled('input[name="photos"][type="checkbox"]'), true, `${name}: photos wait for the test`);
  assert.equal(await page.isDisabled('input[name="suggestions"][type="checkbox"]'), true, `${name}: and suggestions for photos`);
  await look(page, name, "failed");

  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("UPDATE ai_center SET photos_proven = 1");
  db.close();
  await page.goto(base + center);
  assert.equal(await page.isChecked('input[name="photos"][type="checkbox"]'), true, `${name}: what may be on comes marked`);
  await arrives("ligada", () => press('form[action$="/funcoes"] button'));
  assert.equal(await state(), "on");
  await look(page, name, "on");
  assert.equal(await offered(), true, `${name}: the photo button appears with no restart`);

  await press('main a[href$="/uso#ai-limits"]');
  await page.waitForURL(`${base}${center}/uso#ai-limits`);
  await page.fill("#ai-limit-institution", "40");
  await page.fill("#ai-limit-operator", "10");
  await Promise.all([page.waitForURL(`${base}${center}/uso?feito=limites`), page.press("#ai-limit-operator", "Enter")]);
  assert.equal(await page.innerText("[data-daily-limit]"), "40");
  const used = new DatabaseSync(join(dir, "elzevir.db"));
  const write = used.prepare("INSERT INTO audit_log (at, kind, command, actor) VALUES (?, ?, ?, 1)");
  const at = new Date().toISOString();
  const sent = write.run(at, "catalog.capture_authorized", '{"operation":{"photos":{"images":1,"bytes":9}}}').lastInsertRowid;
  const tokens = { input_tokens: 1234, output_tokens: 56, cache_creation_input_tokens: null, cache_read_input_tokens: null };
  const ended = { authorization: Number(sent), outcome: "proposed", usage: tokens };
  write.run(at, "catalog.capture_finished", JSON.stringify(ended));
  used.close();
  await press('.ai-periods a[href$="dias=7"]');
  await page.waitForURL(`${base}${center}/uso?dias=7`);
  assert.match(await page.innerText("main tbody"), /admin[^]*1234[^]*56/);
  await look(page, name, "use");
  await page.goto(base + center);
  await press(".ai-diagnosis summary");
  assert.match(await page.innerText(".ai-diagnosis dl"), /provider\.invalid[^]*40[^]*10/);
  await look(page, name, "diagnosis");

  await arrives("desligada", () => press('form[action$="/desligar"] button'));
  assert.equal(await state(), "off");
  assert.equal(await offered(), false, `${name}: the photo button leaves with AI off`);

  await page.goto(`${base}${center}/historico`);
  assert.match(await page.innerText("main"), /Fictional provider/);
  await look(page, name, "history");
  await page.goto(base + center);
  await press(".ai-center-remove summary");
  await page.locator('.ai-center-remove input[name="confirm"]').press("Space");
  await arrives("removida", () => press(".ai-center-remove button"));
  assert.equal(await page.locator("[data-ai-key]").count(), 0);
  assert.equal(existsSync(join(dir, "ai-key.json")), false, `${name}: the key's file is gone`);
  assert.deepEqual(errors, [], name);
  await page.context().close();
}

/** The other answer: a key that is only of whoever types it (item 2.11). */
async function ownKey(name, browser, base, dir) {
  const page = await signIn(browser, base);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const own = "/equipe/ia/minha-chave";
  const arrives = (address, act) => Promise.all([page.waitForURL(base + address), act()]);
  const state = () => page.getAttribute("[data-own-key-state]", "data-own-key-state");
  const files = () => (existsSync(join(dir, "ai-keys")) ? readdirSync(join(dir, "ai-keys")).length : 0);
  await page.goto(base + center);
  await page.selectOption("#ai-preset", "other");
  await page.fill("#ai-name", "Fictional provider");
  await page.fill("#ai-address", "https://provider.invalid/v1/chat/completions");
  await page.fill("#ai-key", key);
  await page.locator('input[name="whose"][value="mine"]').press("Space");
  await look(page, name, "whose");
  await arrives(`${own}?feito=provedor`, () => page.press("#ai-key", "Enter"));
  assert.equal(existsSync(join(dir, "ai-key.json")), false, `${name}: it is not the library's`);
  assert.equal(files(), 1);
  assert.equal(await state(), "none");
  assert.match(await page.innerText("[data-ai-key]"), /wxyz/);
  await look(page, name, "own-untested");

  // Nobody answers yet, and the panel says where to go, with the focus on it.
  await page.keyboard.press("Alt+i");
  await page.waitForSelector(".assistant-no-key");
  assert.equal(await page.evaluate(() => document.activeElement.getAttribute("href")), own);
  await page.setViewportSize({ width: 390, height: 900 });
  if (shots) await page.screenshot({ path: join(shots, `${name}-own-panel-none.png`) });
  await page.setViewportSize({ width: 1280, height: 900 });

  await page.fill("#own-key-model", "fictional-talker");
  await arrives(`${own}?feito=testado`, () => page.press("#own-key-model", "Enter"));
  assert.ok((await page.locator('[data-ai-step="failed"]').count()) > 0);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("UPDATE ai_own_keys SET proven = 1");
  db.close();
  // Saving the choice again puts in service what the database says.
  const offer = 'form[action$="/chaves-pessoais"]';
  await page.goto(base + center);
  assert.equal(await page.isChecked(`${offer} input[name="offered"]`), true, `${name}: "only mine" opened it to all`);
  assert.match(await page.innerText("[data-ai-own-count]"), /One person/);
  await arrives(`${center}?feito=pessoais`, () => page.locator(`${offer} button`).press("Enter"));
  await look(page, name, "own-center");
  await page.goto(base + own);
  assert.equal(await state(), "own");
  await look(page, name, "own-on");

  // The panel names the key, and goes on naming the right one when it changes.
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.waitForSelector('#assistant [data-key="own"]');
  assert.match(await page.innerText("#assistant .assistant-key"), /Only you use it/);
  if (shots) await page.screenshot({ path: join(shots, `${name}-own-panel.png`) });
  await page.goto(`${base}/equipe/acervo`);
  await page.waitForSelector('#assistant [data-key="own"]');
  await page.fill("#assistant-input", "a question not sent");
  const revision = new DatabaseSync(join(dir, "elzevir.db")).prepare("SELECT revision FROM ai_own_keys").get().revision;
  await page.evaluate(async ([address, revision]) => {
    const csrf = document.querySelector('#staff-bar input[name="csrf"]').value;
    await fetch(address, { method: "POST", body: new URLSearchParams({ csrf, revision, confirm: "yes" }) });
  }, [`${own}/remover`, revision]);
  assert.equal(files(), 0, `${name}: the file is gone`);
  await page.press("#assistant-input", "Enter");
  await page.waitForSelector(".assistant-no-key");
  assert.deepEqual(errors, [], name);

  // From here on nobody has one, as at the start.
  await page.goto(base + center);
  await page.locator(`${offer} input[name="offered"]`).press("Space");
  await arrives(`${center}?feito=pessoais`, () => page.locator(`${offer} button`).press("Enter"));
  assert.equal(await page.getAttribute(".ai-btn", "aria-controls"), "staff-help");
  await page.context().close();
}

async function inPortuguese(name, browser, base) {
  const page = await signIn(browser, base);
  await page.goto(base + center);
  assert.equal(await page.innerText("main h1"), "Central de IA");
  await look(page, name, "portuguese");
  await page.goto(`${base}/equipe/ia/minha-chave`);
  assert.equal(await page.innerText("main h1"), "Minha chave de IA");
  await look(page, name, "own-portuguese");
  await page.context().close();
}

for (const name of browsers) {
  const dir = library();
  try {
    for (const [lang, visit] of [["en", check], ["en", ownKey], ["pt-BR", inPortuguese]]) {
      const { server, base } = await serve(dir, lang);
      try {
        const browser = await playwright[name].launch();
        try {
          await visit(name, browser, base, dir);
        } finally {
          await browser.close();
        }
      } finally {
        // The server writes its index as it stops; go on after it exits.
        const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
        server.kill();
        await exited;
      }
    }
    console.log(`${name}: AI goes on and off from the AI Center by keyboard, and the key is on no page`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
