// SPDX-License-Identifier: GPL-3.0-or-later
// The assistant's panel by keyboard (docs/specs/interface/assistant.md, section 3). Opens it
// with Alt+I, asks, reads the answer, goes to another page with a question half written,
// goes back to the panel, starts again and closes it. The answer shows as it is written and
// can be stopped, and the record open on the catalog screen, or the name of the screen,
// goes with the question unless it is taken off. A patron is found by the search of the
// panel, by name or by card, once the library accepts such questions. The card of a report
// opens it filled in and runs nothing, and the card of a new one opens it as blocks, saved
// only when the person saves it. Then what is refused: a provider that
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
const card = (name) => readFileSync(new URL(`../crates/elzevir/tests/snapshots/assistant-${name}-en.html`, import.meta.url), "utf8");
/** The proposals as the server draws them, by their numbers here. */
const cards = new Map([["4", card("edit")], ["5", card("name")], ["6", card("deposit")]]);
const answer = readFileSync(kept, "utf8");

/** A fictional MARC21 record with this title. */
function record(title) {
  let directory = "";
  let body = "";
  for (const [tag, data] of [["001", title], ["245", `10\x1fa${title}`], ["260", "  \x1fbEditora Ficticia,\x1fc1999"]]) {
    const field = `${data}\x1e`;
    directory += tag + String(field.length).padStart(4, "0") + String(body.length).padStart(5, "0");
    body += field;
  }
  directory += "\x1e";
  const base = 24 + directory.length;
  const leader = `${String(base + body.length + 1).padStart(5, "0")}nam a22${String(base).padStart(5, "0")} a 4500`;
  return Buffer.from(`${leader}${directory}${body}\x1d`, "ascii");
}

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-assistant-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing", "--circulation", "--report-studio"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(["Fictional porch", "Fictional bridge"].map(record)));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT OR IGNORE INTO staff_permissions SELECT id, 'assistant' FROM staff_accounts");
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Comunidade', 12);
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires) VALUES
      (1, '900401', 'Quintanilha de Albuquerque e Vasconcelos', 'Zuleica', 1, 1, '2020-01-31', '2099-12-31'),
      (2, '900402', 'Quintanilha', 'Bento', 1, 1, '2020-01-31', '2099-12-31');
  `);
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
  await page.check('input[name="whose"][value="library"]');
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

const turn = (inside) =>
  `<ol class="assistant-turns" data-waiting><li class="assistant-turn"><p class="assistant-question">who wrote it</p>${inside}</li></ol>`;
const live = (seen, text) => `<div class="assistant-live" data-seen="${seen}"><p>${text}</p></div>`;

/** The record open on the catalog screen goes with the question, by its number only, and
    without one the screen, by its route in the registry. */
async function withRecord(page, name, base) {
  const tag = "#assistant .assistant-open";
  const field = "#assistant-input";
  await page.goto(`${base}/equipe/acervo`);
  await page.waitForSelector("#assistant:not([hidden])");
  assert.equal(await page.innerText(tag), "Open screen: Catalog ×");
  const summaries = page.locator(".family-focus > summary");
  await summaries.nth(0).press("Enter");
  // The tag is on the page already, with the screen: wait for the record to take its place.
  await page.waitForFunction((tag) => document.querySelector(tag)?.innerText.startsWith("Open record:"), tag);
  const title = (await page.innerText(".family-focus[open] .card-instance .title-main")).trim();
  assert.equal(await page.innerText(tag), `Open record: ${title} ×`);
  await look(page, name, "record");
  await page.setViewportSize({ width: 1280, height: 900 });

  const bodies = [];
  await page.route("**/equipe/ia/assistente", (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    bodies.push(new URLSearchParams(route.request().postData()));
    return route.fulfill({ status: 422, contentType: "text/plain", body: "Only a test." });
  });
  const ask = async (text) => {
    await page.fill(field, text);
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.getElementById("assistant-refused").textContent === "Only a test.");
    return bodies.pop();
  };
  const inScreen = async (path, route, screen) => {
    await page.goto(base + path);
    await page.waitForSelector("#assistant:not([hidden])");
    if (screen) assert.equal(await page.innerText(tag), `Open screen: ${screen} ×`);
    else assert.equal(await page.isVisible(tag), false, `${name}: the home is no place`);
    assert.equal((await ask("what is this")).get("tela"), route);
  };
  const id = await page.getAttribute(".family-focus[open] .card-instance", "data-node");
  const sent = await ask("who wrote it");
  assert.deepEqual([...sent.keys()], ["pergunta", "destino", "registro"]);
  assert.equal(sent.get("registro"), id.slice(1));

  // Taken off, it stays off until another record opens.
  await page.locator('[data-assistant="leave"]').press("Enter");
  assert.equal(await page.isVisible(tag), false);
  assert.equal(await focused(page), "assistant-input");
  assert.deepEqual([...(await ask("and that one")).keys()], ["pergunta", "destino"]);
  await summaries.nth(1).press("Enter");
  await page.waitForSelector(tag);
  assert.notEqual(await page.innerText(`${tag} bdi`), title);
  await inScreen("/equipe/admin/ia", "/equipe/admin/ia", "AI Center");
  await inScreen("/equipe", null);
  await page.unrouteAll();
  await page.fill(field, "");
}

/** The library accepts questions about patrons, one is chosen by keyboard, and only the
    patron's own number goes with the question, to Elzevir. */
async function withPatron(page, name, base) {
  const tag = "#assistant .assistant-chosen";
  const field = "#assistant-input";
  const search = "#assistant-patron-search";
  const choose = '[data-assistant="patrons"]';
  assert.equal(await page.locator(choose).count(), 0, `${name}: off until the library chooses`);
  await page.goto(base + center);
  const offered = 'form[action$="/leitores"] input[name="offered"]';
  assert.equal(await page.isChecked(offered), false);
  await page.focus(offered);
  await page.keyboard.press("Space");
  await Promise.all([page.waitForURL(`${base}${center}?feito=leitores`), page.locator('form[action$="/leitores"] button').press("Enter")]);
  assert.equal(await page.isChecked(offered), true);

  await page.goto(`${base}/equipe`);
  await page.waitForSelector("#assistant:not([hidden])");
  assert.match(await page.innerText("#assistant-privacy"), /only numbers and dates go/);
  assert.equal(await page.isVisible(tag), false);
  await page.locator(choose).press("Enter");
  assert.equal(await focused(page), "assistant-patron-search");
  // Esc closes the search and not the panel.
  await page.keyboard.press("Escape");
  assert.equal(await page.isVisible(search), false);
  assert.equal(await page.isVisible("#assistant"), true);
  assert.equal(await page.evaluate(() => document.activeElement.dataset.assistant), "patrons");

  await page.keyboard.press("Enter");
  await page.keyboard.type("quintanilha");
  await page.keyboard.press("Enter");
  await page.waitForSelector("#assistant [data-patron]");
  assert.equal(await page.locator("#assistant [data-patron]").count(), 2);
  await look(page, name, "patrons");
  await page.locator('#assistant [data-patron="1"]').press("Enter");
  assert.equal(await page.innerText(`${tag} bdi`), "Quintanilha de Albuquerque e Vasconcelos, Zuleica");
  assert.equal(await focused(page), "assistant-input", `${name}: ready for the question`);
  await look(page, name, "patron");
  await page.setViewportSize({ width: 1280, height: 900 });

  // A card read whole needs no choice from a list.
  await page.locator(choose).press("Enter");
  await page.keyboard.type("900402");
  await page.keyboard.press("Enter");
  await page.waitForFunction((tag) => document.querySelector(`${tag} bdi`).textContent === "Quintanilha, Bento", tag);
  assert.equal(await focused(page), "assistant-input");

  // The conversation has the place of the card, and the card comes by its own address.
  const bodies = [];
  await page.route("**/equipe/ia/assistente", (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    bodies.push(new URLSearchParams(route.request().postData()));
    const place = (number) => `<div class="assistant-patron" data-patron-card="${number}"><p>…</p></div>`;
    const places = place(7) + place(8);
    return route.fulfill({ status: 202, contentType: "text/html", body: turn(places).replace(" data-waiting", "") });
  });
  const reason = "The patron owes more than the limit of the library, which stops a checkout.";
  await page.route("**/equipe/ia/assistente/leitor/7", (route) =>
    route.fulfill({
      status: 200,
      contentType: "text/html",
      body: `<p><a href="/equipe/leitores/2"><bdi>Quintanilha, Bento</bdi></a></p><ul class="assistant-reasons"><li><strong>Checkout</strong> ${reason}</li></ul>`,
    }));
  await page.fill(field, "is anything overdue");
  await page.keyboard.press("Enter");
  await page.waitForSelector("#assistant .assistant-reasons");
  // The other card is asked of Elzevir, which has no such conversation any more.
  await page.waitForFunction(() => /no longer here/.test(document.querySelector("#assistant .assistant-patron:last-child").textContent));
  assert.equal(bodies[0].get("leitor"), "2");
  assert.ok(![...bodies[0].values()].some((value) => value.includes("Quintanilha")), `${name}: no name in the question`);
  await look(page, name, "patron-card");
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.unrouteAll();
  await proposal(page, name, field);

  await page.locator('[data-assistant="leave-patron"]').press("Enter");
  assert.equal(await page.isVisible(tag), false);
  assert.equal(await focused(page), "assistant-input");
  // On the record of a patron, that patron is the one the question is about.
  await page.goto(`${base}/equipe/leitores/2`);
  await page.waitForSelector(`${tag}:not([hidden])`);
  assert.equal(await page.innerText(`${tag} bdi`), "Bento Quintanilha");
  await page.goto(`${base}/equipe`);
  await page.waitForSelector("#assistant:not([hidden])");
  assert.equal(await page.isVisible(tag), false);
}

/** A proposal: the answer never moves the focus to its button, an Enter in the question
    confirms nothing, and one press is one request. */
async function proposal(page, name, field) {
  const pressed = [];
  await page.route("**/equipe/ia/assistente", (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    const places = [3, 4, 5, 6].map((number) => `<div class="assistant-patron" data-proposal-card="${number}"><p>…</p></div>`);
    return route.fulfill({ status: 202, contentType: "text/html", body: turn(places.join("")).replace(" data-waiting", "") });
  });
  await page.route(/\/equipe\/ia\/assistente\/proposta\/\d+/, async (route) => {
    const path = new URL(route.request().url()).pathname;
    const waits = route.request().method() === "GET";
    if (!waits) {
      pressed.push(path.split("/proposta/")[1]);
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
    const number = path.split("/proposta/")[1].split("/")[0];
    const button = (action, text) => `<button type="button" class="tool-btn assistant-${action}" data-assistant="${action}" data-proposal="${number}">${text}</button>`;
    const drawn = cards.get(number)?.replaceAll('data-proposal="1"', `data-proposal="${number}"`);
    const body = waits && drawn ? drawn : waits
      ? `<p><strong>Renewal of loans:</strong> <bdi>Quintanilha, Bento</bdi></p><div class="assistant-actions">${button("confirm", "Renew 2 loans")}${button("discard", "Discard")}</div>`
      : `<div class="assistant-outcome" tabindex="-1"><p>${path.endsWith("/descartar") ? "Discarded. Nothing was changed." : "Confirmed. 2 loans renewed."}</p></div>`;
    return route.fulfill({ status: 200, contentType: "text/html", body });
  });
  await page.fill(field, "renew the loans");
  await page.keyboard.press("Enter");
  const confirm = '#assistant [data-assistant="confirm"]';
  await page.waitForFunction((confirm) => document.querySelectorAll(confirm).length === 4, confirm);
  assert.equal(await focused(page), "assistant-input", `${name}: the focus stays in the question`);
  await page.keyboard.press("Enter");
  assert.deepEqual(pressed, []);
  await look(page, name, "proposal");
  await page.setViewportSize({ width: 1280, height: 900 });

  // The keyboard reaches both buttons, and a second Enter while it is being done is nothing.
  await page.locator(`${confirm}[data-proposal="3"]`).focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => /2 loans renewed/.test(document.activeElement.textContent));
  assert.equal(await page.evaluate(() => document.activeElement.className), "assistant-outcome");
  assert.match(await page.innerText('#assistant [role="status"]'), /2 loans renewed/);
  assert.deepEqual(pressed, ["3"]);
  await page.locator('#assistant [data-assistant="discard"][data-proposal="4"]').press("Enter");
  await page.waitForFunction(() => /Nothing was changed/.test(document.activeElement.textContent));
  assert.deepEqual(pressed, ["3", "4/descartar"]);
  await page.unrouteAll();
}

/** A report found by the assistant: its card, reached by keyboard, opens the page of the
    report with the answers filled in, and nothing runs until the person says so. */
async function withReport(page, name, base, dir) {
  const definition = JSON.stringify({
    version: 2,
    entity: "item",
    questions: [{ name: "since", title: "Bought <since> Iolanda left" }, { name: "where" }, { name: "codes" }],
    show: { rows: { columns: [{ field: "barcode" }] } },
    filter: { all: [
      { where: { field: "acquired_on", is: { at_least: { question: "since" } } } },
      { where: { field: "home_branch.id", is: { equal: { question: "where" } } } },
      { where: { field: "barcode", is: { one_of_answers: "codes" } } },
    ] },
  });
  const csrf = await page.evaluate(() => document.querySelector('#staff-bar input[name="csrf"]').value);
  const saved = await page.evaluate(async (form) => {
    const reply = await fetch("/equipe/relatorios/estudio/montar", { method: "POST", body: new URLSearchParams(form) });
    return reply.url;
  }, { csrf, revision: "0", name: "Bought <lately>", definition });
  const { pathname } = new URL(saved);
  const run = pathname.replace("/montar", "/rodar");
  assert.match(run, /\/estudio\/\d+\/rodar$/, `${name}: the report was saved, at ${saved}`);
  const drawn = card("report").replace('value="token"', `value="${csrf}"`).replace("/equipe/relatorios/estudio/1/rodar", run);
  await page.route("**/equipe/ia/assistente", (route) =>
    route.request().method() === "POST"
      ? route.fulfill({ status: 202, contentType: "text/html", body: drawn })
      : route.fallback());
  await page.fill("#assistant-input", "what did we buy since november");
  await page.keyboard.press("Enter");
  await page.waitForSelector('#assistant input[name="fill"]', { state: "attached" });
  assert.equal(await focused(page), "assistant-input", `${name}: the focus stays in the question`);
  await look(page, name, "report");
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.unrouteAll();
  await Promise.all([page.waitForURL(`${base}${run}`), page.locator("#assistant form.assistant-actions button").press("Enter")]);
  assert.equal(await page.inputValue('[name="q.since"]'), "2026-11-01");
  assert.equal(await page.inputValue('[name="q.where"]'), "1");
  assert.equal(await page.inputValue('[name="q.codes"]'), "FIC00\nFIC01");
  assert.equal(await page.isVisible("#assistant"), true, `${name}: the conversation stays beside the report`);
  const runs = () => {
    const db = new DatabaseSync(join(dir, "elzevir.db"));
    const { count } = db.prepare("SELECT count(*) AS count FROM audit_log WHERE kind = 'reports.run'").get();
    db.close();
    return count;
  };
  assert.equal(runs(), 0, `${name}: nothing ran`);
  await page.locator("form.report-questions button").press("Enter");
  await page.waitForFunction(() => /No line passes/.test(document.querySelector(".report-studio").innerText));
  assert.equal(runs(), 1, `${name}: the person ran it`);
  await page.goto(`${base}/equipe`);
  await page.waitForSelector("#assistant:not([hidden])");
}

/** A new report the assistant wrote: its card opens it as blocks, whole and not saved, and it
    is saved only when the person says so. */
async function withNewReport(page, name, base, dir) {
  const csrf = await page.evaluate(() => document.querySelector('#staff-bar input[name="csrf"]').value);
  const drawn = card("new-report").replace('value="token"', `value="${csrf}"`);
  await page.route("**/equipe/ia/assistente", (route) =>
    route.request().method() === "POST"
      ? route.fulfill({ status: 202, contentType: "text/html", body: drawn })
      : route.fallback());
  await page.fill("#assistant-input", "a list of our dear items");
  await page.keyboard.press("Enter");
  await page.waitForSelector('#assistant input[name="definition"]', { state: "attached" });
  assert.equal(await focused(page), "assistant-input", `${name}: the focus stays in the question`);
  await look(page, name, "new-report");
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.unrouteAll();
  await Promise.all([page.waitForURL(`${base}/equipe/relatorios/estudio/montar`), page.locator("#assistant form.assistant-actions button").press("Enter")]);
  await page.locator("#report-editor [data-does=undo]:enabled").waitFor();
  assert.equal(await page.inputValue("#report-name"), "Dear <items>");
  assert.equal(await page.locator("#report-editor").getAttribute("data-unsaved"), "true", `${name}: leaving asks first`);
  // The blocks are drawn with no-break spaces.
  const board = (await page.locator("#report-board").innerText()).replaceAll("\u00a0", " ");
  for (const word of ["Dearer <than>", "Made up"]) assert.ok(board.includes(word), `${name}: ${word} is not in the blocks: ${board}`);
  const reports = () => {
    const db = new DatabaseSync(join(dir, "elzevir.db"));
    const { count } = db.prepare("SELECT count(*) AS count FROM report_definitions WHERE name = 'Dear <items>'").get();
    db.close();
    return count;
  };
  assert.equal(reports(), 0, `${name}: nothing was saved`);
  await Promise.all([page.waitForURL(/\/estudio\/\d+\/montar\?saved=true$/), page.press("#report-name", "Enter")]);
  assert.equal(reports(), 1, `${name}: the person saved it`);
  await page.locator("#report-editor [data-does=undo]:enabled").waitFor();
  await page.goto(`${base}/equipe`);
  await page.waitForSelector("#assistant:not([hidden])");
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
  assert.match(await page.innerText(".assistant-key"), /library's key/);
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
      ? route.fulfill({ status: 202, contentType: "text/html", body: turn(live(1, "…")) })
      : route.fallback());
  const asked = [];
  await page.route("**/equipe/ia/assistente/resposta*", async (route) => {
    const seen = new URL(route.request().url()).searchParams.get("visto");
    asked.push(seen);
    if (Number(seen) < 3) {
      const next = Number(seen) + 1;
      return route.fulfill({ status: 202, contentType: "text/html", body: live(next, "It is by Iolanda Prado.".slice(0, next * 6)) });
    }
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
  await page.waitForSelector('#assistant [data-seen="3"]');
  assert.equal(await page.innerText("#assistant .assistant-live"), "It is by Iolanda P");
  assert.equal(await status(), "Looking for the answer…", `${name}: the pieces are not announced`);
  while (asked.length < 3) await page.waitForTimeout(50);
  assert.deepEqual(asked, ["1", "2", "3"], `${name}: only what is new is asked for`);
  await look(page, name, "writing");

  // Stop is one Tab after Send, and the focus goes back to the field.
  let stopped = 0;
  await page.route("**/equipe/ia/assistente/parar", async (route) => {
    stopped += 1;
    await route.fulfill({ status: 204 });
    release();
  });
  await page.focus(".assistant-send");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.dataset.assistant), "stop");
  await page.keyboard.press("Enter");
  await page.waitForSelector("#assistant .assistant-records");
  assert.equal(stopped, 1);
  assert.equal(await focused(page), "assistant-input");
  assert.equal(await page.isVisible('[data-assistant="stop"]'), false, `${name}: nothing to stop any more`);
  assert.equal(await page.inputValue(field), "and then", `${name}: what was typed meanwhile stays`);
  assert.match(await status(), /Answer ready\. Open Catalog\./);
  assert.equal(await page.getAttribute(".assistant-turn:last-child .assistant-records a", "href"), "/equipe/acervo");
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

  await withRecord(page, name, base);
  await withPatron(page, name, base);
  await withReport(page, name, base, dir);
  await withNewReport(page, name, base, dir);
  await page.focus("#bar-query");
  await page.keyboard.press("Alt+i");
  await page.fill(field, "and then");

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
    console.log(`${name}: the assistant opens, answers as it writes, stops, knows the open record and screen, follows the person across pages and closes by keyboard`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
