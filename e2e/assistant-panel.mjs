// SPDX-License-Identifier: GPL-3.0-or-later
// The assistant's panel by keyboard (docs/specs/interface/assistant.md, section 3). Opens it
// with Alt+I, asks, reads the answer, goes to another page with a question half written,
// goes back to the panel, starts again and closes it. Then what is refused: a provider that
// does not answer and an AI that was turned off. The panel fits a phone and leaves room for
// the page on a wide screen, in both languages.
//
// The provider's name never resolves (`.invalid`, RFC 2606), so nothing leaves the machine.
// What only a real answer proves, that a model asks for data, is written to the database.
// The answer itself is the one that `crates/elzevir/tests/assistant_page.rs` keeps, drawn by
// the server from a simulated provider.
//
// Usage: node assistant-panel.mjs <elzevir binary> [browser ...]
// With ELZEVIR_SHOTS=<folder outside the repository>, it leaves pictures of each state there.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node assistant-panel.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const center = "/equipe/admin/ia";
const shots = process.env.ELZEVIR_SHOTS;
const kept = new URL("../crates/elzevir/tests/snapshots/assistant-answer-en.html", import.meta.url);
const answer = readFileSync(kept, "utf8");

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-assistant-"));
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

/** Turns the conversation on by the AI Center. */
async function connect(page, base, dir) {
  await page.goto(base + center);
  assert.equal(await page.getAttribute(".ai-btn", "aria-controls"), "staff-help", "with AI off the button is the local help");
  const arrives = (done, selector) =>
    Promise.all([page.waitForURL(`${base}${center}?feito=${done}`), page.locator(selector).press("Enter")]);
  await page.selectOption("#ai-preset", "other");
  await page.fill("#ai-name", "Fictional provider");
  await page.fill("#ai-address", "https://provider.invalid/v1/chat/completions");
  await page.fill("#ai-key", "fictional-key-0123456789-wxyz");
  await arrives("provedor", "#ai-key");
  await page.fill("#ai-model-conversation", "fictional-talker");
  await arrives("testado", 'button[value="test"]');
  assert.equal(await page.isDisabled('input[name="conversation"][type="checkbox"]'), true, "the conversation waits for the test");
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("UPDATE ai_center SET conversation_proven = 1");
  db.close();
  await page.goto(base + center);
  assert.equal(await page.isChecked('input[name="conversation"][type="checkbox"]'), true);
  await arrives("ligada", 'form[action$="/funcoes"] button');
}

const focused = (page) => page.evaluate(() => document.activeElement?.id || document.activeElement?.className || "");

/** The panel inside the window at every width, and the page beside it on a wide one. */
async function look(page, name, state) {
  for (const width of [320, 390, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    const measured = await page.evaluate(() => {
      const edge = document.documentElement.clientWidth;
      const panel = document.getElementById("assistant").getBoundingClientRect();
      return {
        outside: [...document.querySelectorAll("#assistant, #assistant *")]
          .filter((one) => one.checkVisibility() && !one.classList.contains("visually-hidden"))
          .map((one) => [one, one.getBoundingClientRect()])
          .filter(([, box]) => box.right > edge + 1 || box.left < panel.left - 1)
          .map(([one]) => `${one.tagName}.${one.className}`),
        covered: document.querySelector("main").getBoundingClientRect().right - panel.left,
        send: document.querySelector(".assistant-send").getBoundingClientRect().bottom,
      };
    });
    assert.deepEqual(measured.outside, [], `${name}: outside the panel at ${width}px (${state})`);
    assert.ok(measured.send <= 900, `${name}: the send button is below the window at ${width}px (${state})`);
    if (width === 1280) assert.ok(measured.covered <= 1, `${name}: the panel covers the page (${state})`);
    if (shots) await page.screenshot({ path: join(shots, `${name}-assistant-${state}-${width}.png`) });
  }
}

async function check(name, browser, base, dir) {
  const page = await signIn(browser, base);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await connect(page, base, dir);
  const field = "#assistant-input";
  const status = () => page.innerText('#assistant [role="status"]');

  await page.goto(`${base}/equipe/acervo`);
  await page.focus("#bar-query");
  await page.keyboard.press("Alt+i");
  await page.waitForSelector("#assistant:not([hidden])");
  assert.equal(await focused(page), "assistant-input", `${name}: the field is ready`);
  assert.equal(await page.getAttribute(".ai-btn", "aria-expanded"), "true");
  assert.match(await page.innerText("#assistant-privacy"), /Fictional provider \(fictional-talker\)/);
  await look(page, name, "start");

  // From the panel the key closes it, and the focus goes back where it was.
  await page.keyboard.press("Alt+i");
  assert.equal(await page.isVisible("#assistant"), false);
  assert.equal(await focused(page), "bar-query");
  await page.keyboard.press("Alt+i");
  await page.click("[data-example]");
  assert.equal(await focused(page), "assistant-input");
  assert.notEqual(await page.inputValue(field), "", `${name}: an example only fills the field`);

  // Nobody answers: the reason is shown and the next question can be asked.
  await page.fill(field, "first line");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("second line");
  await page.keyboard.press("Enter");
  await page.waitForSelector("#assistant .assistant-problem:not([hidden])");
  assert.match(await page.innerText(".assistant-question"), /first line\nsecond line/);
  assert.match(await page.innerText(".assistant-answer"), /The AI provider did not answer/);
  assert.equal(await page.inputValue(field), "", `${name}: the field is ready for the next one`);
  assert.equal(await focused(page), "assistant-input");
  assert.match(await status(), /Answer ready\. The AI provider did not answer/);

  // An answer that takes its time: what is typed meanwhile stays and nothing else is sent.
  let release;
  const held = new Promise((resolve) => (release = resolve));
  let sent = 0;
  page.on("request", (one) => (sent += one.method() === "POST" && one.url().endsWith("/equipe/ia/assistente") ? 1 : 0));
  await page.route("**/equipe/ia/assistente", (route) =>
    route.request().method() === "POST"
      ? route.fulfill({ status: 202, contentType: "text/html", body: '<ol class="assistant-turns" data-waiting><li class="assistant-turn"><p class="assistant-question">who wrote it</p><p class="assistant-waiting">…</p></li></ol>' })
      : route.fallback());
  await page.route("**/equipe/ia/assistente/resposta", async (route) => {
    await held;
    await route.fulfill({ status: 200, contentType: "text/html", body: answer });
  });
  await page.fill(field, "who wrote it");
  await page.keyboard.press("Enter");
  await page.waitForSelector("#assistant [data-waiting]");
  assert.equal(await status(), "Looking for the answer…");
  await page.keyboard.type("and then");
  await page.keyboard.press("Enter");
  assert.equal(sent, 1, `${name}: one question at a time`);
  release();
  await page.waitForSelector("#assistant .assistant-records");
  assert.equal(await page.inputValue(field), "and then", `${name}: what was typed meanwhile stays`);
  assert.match(await status(), /Answer ready\. It is by Iolanda Prado\./);
  await page.locator(".assistant-searches summary").press("Enter");
  await look(page, name, "answer");
  await page.unrouteAll();

  // Another page keeps the panel and the text, and does not lose its own focus to it.
  await page.setViewportSize({ width: 1280, height: 900 });
  for (const go of [
    () => page.locator(".assistant-records a").first().press("Enter"),
    () => page.goto(`${base}/equipe/admin`),
    () => page.reload(),
  ]) {
    await go();
    await page.waitForSelector("#assistant .assistant-turn");
    assert.equal(await page.inputValue(field), "and then", `${name}: the text goes along`);
    assert.equal(await page.getAttribute(".ai-btn", "aria-expanded"), "true");
    assert.equal(await page.evaluate(() => document.getElementById("assistant").contains(document.activeElement)), false);
  }
  await page.keyboard.press("Alt+i");
  assert.equal(await focused(page), "assistant-input", `${name}: from the page the key reaches the field`);

  await page.locator('[data-assistant="new"]').press("Enter");
  await page.waitForSelector("#assistant .assistant-start");
  assert.equal(await page.inputValue(field), "and then");
  assert.equal(await focused(page), "assistant-input");

  // The local help opens over the panel, and Esc closes one at a time.
  await page.locator('#assistant button[aria-controls="staff-help"]').press("Enter");
  await page.waitForSelector("#staff-help[open]");
  await page.keyboard.press("Escape");
  await page.waitForSelector("#staff-help", { state: "hidden" });
  assert.equal(await page.isVisible("#assistant"), true);
  await page.focus(field);

  // Turned off by someone else: the question stays, with the reason.
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const revision = db.prepare("SELECT revision FROM ai_center").get().revision;
  db.close();
  await page.evaluate(async ([address, revision]) => {
    const csrf = document.querySelector('#staff-bar input[name="csrf"]').value;
    await fetch(address, { method: "POST", body: new URLSearchParams({ csrf, revision }) });
  }, [`${center}/desligar`, revision]);
  await page.keyboard.press("Enter");
  await page.waitForSelector("#assistant-refused:not([hidden])");
  assert.match(await page.innerText("#assistant-refused"), /turned off/);
  assert.equal(await page.inputValue(field), "and then", `${name}: a refused question is not lost`);
  await look(page, name, "refused");
  await page.keyboard.press("Escape");
  assert.equal(await page.isVisible("#assistant"), false);
  assert.equal(await focused(page), "bar-query", `${name}: the focus goes back to where the panel was opened`);
  await page.goto(`${base}/equipe`);
  assert.equal(await page.getAttribute(".ai-btn", "aria-controls"), "staff-help");
  assert.equal(await page.locator("#assistant").count(), 0);

  const again = new DatabaseSync(join(dir, "elzevir.db"));
  const { revision: now } = again.prepare("SELECT revision FROM ai_center").get();
  again.close();
  await page.goto(base + center);
  await Promise.all([page.waitForURL(`${base}${center}?feito=ligada`), page.locator('form[action$="/funcoes"] button').press("Enter")]);
  assert.ok(now > revision);
  assert.deepEqual(errors, [], name);
  await page.context().close();
}

async function inPortuguese(name, browser, base) {
  const page = await signIn(browser, base);
  await page.keyboard.press("Alt+i");
  await page.waitForSelector("#assistant:not([hidden])");
  assert.equal(await page.innerText("#assistant-title"), "Assistente de IA");
  await look(page, name, "portuguese");
  await page.context().close();
}

for (const name of browsers) {
  const dir = library();
  try {
    for (const [lang, visit] of [["en", check], ["pt-BR", inPortuguese]]) {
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
    console.log(`${name}: the assistant opens, answers, follows the person across pages and closes by keyboard`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
