// SPDX-License-Identifier: GPL-3.0-or-later
// The blocks of a report (docs/specs/operations/reports.md, "Blocks of a report"): every
// report of report-definitions.json opens as blocks and reads back the same, and a report is
// built with keys alone, its fields found by typing. In Portuguese, nothing the editor shows
// or says is in English ("Texts of the library", item 4).
//
// It starts its own institution, with a fictional account:
//   node report-editor.mjs ../target/debug/elzevir [chromium|firefox ...]
// No page of Elzevir loads the editor yet, so the script answers one address with a page of
// its own, under the policy the server sends with a staff page.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";
import { LIBRARY, messages } from "./blockly-style.mjs";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node report-editor.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const samples = JSON.parse(readFileSync(new URL("report-definitions.json", import.meta.url), "utf8"));

const dir = mkdtempSync(join(tmpdir(), "elzevir-report-editor-"));
writeFileSync(join(dir, "elzevir.lock"), "");
// The staff note of an Item is a field for catalogers only.
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing", "--report-studio"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec("INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Sul')");
// The model shows an account what it may read, and the samples read every part of it.
for (const permission of [
  "see_patrons", "operate_desk", "circulation_back_office", "holds", "receive_issues",
  "all_funds", "all_orders", "invoices", "purchase_suggestions",
]) {
  db.prepare("INSERT OR IGNORE INTO staff_permissions (staff_id, permission) SELECT id, ? FROM staff_accounts").run(permission);
}
db.exec("INSERT INTO circulation_policies (id, name) VALUES (31, 'Reference'), (32, 'Regular')");
db.close();
const servers = [];
/** A server of that institution in one language. */
async function serve(language) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies", "--lang", language]);
  servers.push(server);
  return new Promise((resolve, reject) => {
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
}
/** Stops the servers, one at a time on the same institution. */
async function stop() {
  for (const server of servers.splice(0)) {
    server.removeAllListeners("exit");
    const gone = new Promise((done) => server.once("exit", done));
    server.kill();
    await gone;
  }
}

/** A page with the editor started, and what goes wrong in it. */
async function open(context, base) {
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  const wrong = [];
  page.on("pageerror", (error) => wrong.push(error.message));
  page.on("console", (message) => ["error", "warning"].includes(message.type()) && wrong.push(message.text()));
  await page.exposeFunction("refusedByPolicy", (text) => wrong.push(text));
  await page.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (event) => {
      window.refusedByPolicy(`${event.effectiveDirective} ${event.blockedURI} ${event.sourceFile}`);
    });
  });
  const policy = (await context.request.get(`${base}/equipe`)).headers()["content-security-policy"];
  const address = `${base}/equipe/report-editor-proof`;
  await page.route(address, (route) =>
    route.fulfill({
      headers: { "content-type": "text/html; charset=utf-8", "content-security-policy": policy },
      body: `<!doctype html><html lang="en"><head><title>Report</title>
<link rel="icon" href="/static/elzevir-mark.svg"><link rel="stylesheet" href="/static/elzevir.css">
<link rel="stylesheet" href="/static/blockly/blockly.css"><link rel="stylesheet" href="/static/elzevir-report-editor.css">
<script src="/static/blockly/${LIBRARY}"></script><script src="/static/elzevir-report-blocks.js"></script>
<script src="/static/elzevir-report-editor.js"></script></head>
<body><button id="before">Before</button><div id="editor"></div></body></html>`,
    }),
  );
  await page.goto(address);
  await page.exposeFunction("notWritten", (name) => wrong.push(`the library asks for ${name}`));
  await page.evaluate(async (names) => {
    const editor = document.getElementById("editor");
    editor.style.width = "1200px";
    editor.style.height = "700px";
    const answer = await fetch("/equipe/relatorios/estudio/blocos");
    const vocabulary = await answer.json();
    for (const name of names.filter((one) => !Object.hasOwn(vocabulary.library, one))) {
      const get = () => {
        window.notWritten(name);
        return name;
      };
      Object.defineProperty(window.Blockly.Msg, name, { get });
    }
    window.editor = window.ElzevirReportEditor.start(editor, vocabulary);
  }, messages);
  return { page, wrong };
}

/** Opens each report as blocks and reads it back. */
async function thereAndBack(page, name) {
  const read = await page.evaluate(async (all) => {
    const done = [];
    for (const { definition } of all) {
      try {
        window.editor.show(definition);
        // The changes the library notes as the blocks appear must not change the report.
        await new Promise((next) => setTimeout(next));
        await window.Blockly.renderManagement.finishQueuedRenders();
        done.push(window.editor.read());
      } catch (error) {
        done.push({ failed: String(error.stack) });
      }
    }
    return done;
  }, samples);
  for (const [at, sample] of samples.entries()) {
    assert.deepEqual(read[at], { definition: sample.definition, gaps: [] }, `${name}: ${sample.name}`);
  }
  // Unsaid by the test above: what the blocks do not hold is refused, not lost, and the report
  // that was there stays.
  const rows = { columns: [{ field: "id" }] };
  const summary = { groups: [{ field: "policy" }], measures: [{ of: { count: "id" } }] };
  const refused = {
    "a number over 2^53": { show: { rows }, filter: { where: { field: "id", is: { equal: { number: 2 ** 53 } } } } },
    "the order of a summary": { show: { summary: { ...summary, order: [{ by: { measure: summary.measures[0].of } }] } } },
    "a column over a list": { show: { rows: { columns: [{ list: { of: "instance.identifiers" }, read: { joined: "value" } }] } } },
  };
  for (const [what, part] of Object.entries(refused)) {
    const stays = await page.evaluate((definition) => {
      const kept = JSON.stringify(window.editor.read());
      try {
        window.editor.show(definition);
        return false;
      } catch {
        return JSON.stringify(window.editor.read()) === kept;
      }
    }, { version: 2, entity: "item", ...part });
    assert.equal(stays, true, `${name}: ${what}`);
  }
}

/** Presses the keys one at a time, each after the editor has drawn and noted the last one. */
const press = async (page, ...keys) => {
  for (const key of keys) {
    await page.keyboard.press(key);
    await page.evaluate(async () => {
      await window.Blockly.renderManagement.finishQueuedRenders();
      await new Promise((done) => requestAnimationFrame(() => setTimeout(() => setTimeout(done))));
    });
  }
};

/** What fits where, and what is said of a report not finished. */
async function rules(page, name) {
  const show = (sample) => page.evaluate((definition) => window.editor.show(definition), samples.find((one) => one.name === sample).definition);
  await show("C-14");
  const fits = await page.evaluate(() => {
    const { workspace } = window.editor;
    const [, test] = workspace.getBlocksByType("test");
    const slot = test.getInput("VALUE").connection;
    const allowed = (type) => {
      const block = workspace.newBlock(type);
      const fit = workspace.connectionChecker.canConnect(slot, block.outputConnection, false);
      block.dispose();
      return fit;
    };
    const values = ["text", "number", "amount", "choice", "day", "today", "answer"].filter(allowed);
    // Without the answer, the box of the type of the field is there.
    slot.targetBlock().dispose(false);
    return { values, box: slot.targetBlock().type };
  });
  assert.deepEqual(fits, { values: ["day", "today", "answer"], box: "day" }, name);
  const gaps = async () => {
    const { gaps: found } = await page.evaluate(() => window.editor.read());
    return found.map(({ what }) => what);
  };
  assert.deepEqual(await gaps(), ["value", "unused"], name);

  // A copy of a question is another question; what is outside the report, or has nothing in
  // it, is said.
  await show("C-14");
  const asked = await page.evaluate(() => {
    const { workspace } = window.editor;
    const { blocks } = window.Blockly.serialization;
    const [question] = workspace.getBlocksByType("question");
    const copy = blocks.append(blocks.save(question, { saveIds: false }), workspace);
    question.nextConnection.connect(copy.previousConnection);
    const group = blocks.append({ type: "any" }, workspace);
    workspace.getBlocksByType("any")[0].nextConnection.connect(group.previousConnection);
    blocks.append({ type: "column", fields: { FIELD0: "barcode" } }, workspace);
    return workspace.getBlocksByType("question").map((block) => block.asked);
  });
  assert.equal(new Set(asked).size, 2, `${name}: ${asked}`);
  assert.deepEqual(await gaps(), ["condition", "unused", "loose"], name);

  // Another entity keeps what was chosen, and says what it no longer has.
  await show("C-07");
  await page.evaluate(() => window.editor.workspace.getBlocksByType("rows")[0].setFieldValue("work", "ENTITY"));
  assert.ok((await gaps()).every((what) => what === "field"), name);
  await page.evaluate(() => window.editor.workspace.getBlocksByType("rows")[0].setFieldValue("item", "ENTITY"));
  const { definition } = await page.evaluate(() => window.editor.read());
  assert.deepEqual(definition, samples.find((one) => one.name === "C-07").definition, name);
}

/** What has the focus: a part of the toolbox, a block, a field, or the end of a stack. */
const focused = (page) =>
  page.evaluate(() => {
    const node = window.Blockly.getFocusManager().getFocusedNode();
    if (node instanceof window.Blockly.Field) return `field ${node.name}`;
    if (node instanceof window.Blockly.Block) return `block ${node.type}`;
    if (node instanceof window.Blockly.Connection) return `stack ${node.getParentInput()?.name ?? "next"}`;
    return document.activeElement.textContent.trim();
  });

/** Presses a key until the focus is there. */
async function reach(page, key, there) {
  const seen = [];
  for (let steps = 0; steps < 12; steps += 1) {
    await press(page, key);
    seen.push(await focused(page));
    if (seen.at(-1) === there) return;
  }
  assert.fail(`${key} never reached "${there}": ${seen.join(", ")}`);
}

/** Puts a block of the toolbox where the focus is. */
async function put(page, part, block) {
  await press(page, "t");
  if ((await focused(page)) !== part) {
    await press(page, "Home");
    if ((await focused(page)) !== part) await reach(page, "ArrowDown", part);
  }
  await press(page, "ArrowRight");
  if ((await focused(page)) !== `block ${block}`) await reach(page, "ArrowDown", `block ${block}`);
  await press(page, "Enter", "Enter");
  assert.equal(await focused(page), `block ${block}`);
}

/** Opens a choice with many offers and takes the first one left by what is typed. */
async function find(page, field, typed, taken) {
  if ((await focused(page)) !== `field ${field}`) await reach(page, "ArrowRight", `field ${field}`);
  await press(page, "Enter");
  await page.keyboard.type(typed);
  const active = await page.evaluate(() => document.getElementById(document.activeElement.getAttribute("aria-activedescendant"))?.textContent);
  assert.equal(active, taken);
  await press(page, "Enter");
  assert.equal(await focused(page), `field ${field}`);
}

/** Builds a report with keys alone: withdrawn or not, Items whose call number, or else the
 * classification of the Work, begins with 86, by their title. */
async function byKeyboard(page, name) {
  const read = () => page.evaluate(() => window.editor.read());
  await page.evaluate(() => {
    window.editor.workspace.clear();
    window.editor.workspace.clearUndo();
  });
  assert.deepEqual(await read(), { gaps: [{ block: null, what: "report" }] });
  await page.focus("#before");
  await press(page, "Tab");
  for (let steps = 0; (await focused(page)) !== "Report"; steps += 1) {
    assert.ok(steps < 6, `${name}: ${await focused(page)}`);
    await press(page, "Tab");
  }
  await press(page, "ArrowRight", "Enter", "Enter");
  assert.deepEqual((await read()).gaps.map(({ what }) => what), ["column"]);

  await reach(page, "ArrowDown", "stack COLUMNS");
  await put(page, "What it shows", "column");
  // Any word of the name or of the way to it finds a field, without accents or case.
  await find(page, "FIELD0", "TÍTLE pref", "Instance · Work · Preferred title");

  await reach(page, "ArrowDown", "stack WHERE");
  await put(page, "Conditions", "test");
  await find(page, "FIELD0", "call", "Call number");
  // The condition already has a test, and the place for a text.
  const written = { rows: { columns: [{ field: "instance.work.title" }] } };
  const where = (field, is) => ({ version: 2, entity: "item", show: written, filter: { where: { field, is } } });
  assert.deepEqual((await read()).definition, where("call_number", { contains: { text: "" } }));
  await reach(page, "ArrowRight", "field TEST");
  await find(page, "TEST", "starts", "starts with");
  await reach(page, "ArrowRight", "block text");
  await press(page, "Enter");
  await page.keyboard.type("86");
  await press(page, "Enter");
  assert.deepEqual((await read()).definition, where("call_number", { starts_with: { text: "86" } }));

  // Another field to read in its place, from the menu of the block.
  await reach(page, "ArrowLeft", "block test");
  await press(page, "Shift+F10");
  const menu = page.locator(".blocklyContextMenu .blocklyMenuItem");
  const at = (await menu.allTextContents()).findIndex((text) => text.includes("read another field"));
  assert.ok(at >= 0, `${name}: ${await menu.allTextContents()}`);
  for (let steps = 0; !(await menu.nth(at).evaluate((item) => item.classList.contains("blocklyMenuItemHighlight"))); steps += 1) {
    assert.ok(steps <= at + 1, `${name}: the menu`);
    await press(page, "ArrowDown");
  }
  await press(page, "Enter");
  assert.deepEqual((await read()).gaps.map(({ what }) => what), ["instead"]);
  await reach(page, "ArrowRight", "field FIELD1");
  // Only what is of the same type is offered, few enough for a plain list.
  await press(page, "Enter", "ArrowDown", "Enter");
  const either = where("call_number|instance.work.classification", { starts_with: { text: "86" } });
  assert.deepEqual((await read()).definition, either);
  await press(page, "Control+z", "Control+z");
  const plain = where("call_number", { starts_with: { text: "86" } });
  assert.deepEqual((await read()).definition, plain);

  // A field of another type takes other tests and another kind of value, picked by its name,
  // and undoing brings back what was typed.
  await reach(page, "ArrowRight", "field FIELD0");
  await find(page, "FIELD0", "policy", "Circulation policy");
  assert.deepEqual((await read()).gaps.map(({ what }) => what), ["value"]);
  await reach(page, "ArrowRight", "block choice");
  await press(page, "Enter", "ArrowDown", "Enter");
  assert.deepEqual((await read()).definition, where("policy", { equal: { number: 31 } }));
  await press(page, "Control+z", "Control+z");
  assert.deepEqual((await read()).definition, plain);
  await press(page, "Control+y", "Control+y");
  assert.deepEqual((await read()).definition, where("policy", { equal: { number: 31 } }));
}

/** Every text and label of the editor, on a walk through its parts. */
async function said(page) {
  const all = new Set();
  const note = async () => {
    const found = await page.evaluate(() => {
      const parts = document.querySelectorAll("#editor, .blocklyDropDownDiv, .blocklyWidgetDiv, .blocklyToastDiv, [aria-live]");
      const texts = [];
      for (const part of parts) {
        const walk = document.createTreeWalker(part, NodeFilter.SHOW_TEXT);
        while (walk.nextNode()) texts.push(walk.currentNode.data);
        for (const name of ["aria-label", "aria-roledescription", "placeholder", "title"]) {
          for (const element of part.querySelectorAll(`[${name}]`)) texts.push(element.getAttribute(name));
        }
      }
      return texts;
    });
    // A label joins the texts of the fields of a block.
    for (const text of found) for (const piece of text.split(/, |\u00a0/)) if (/\p{L}{2}/u.test(piece)) all.add(piece.trim());
  };
  for (const sample of ["odd", "C-01", "C-16"]) {
    await page.evaluate((definition) => window.editor.show(definition), samples.find((one) => one.name === sample).definition);
    await page.evaluate(() => window.Blockly.renderManagement.finishQueuedRenders());
    await note();
  }
  const focus = (type) =>
    page.evaluate((wanted) => {
      const { workspace } = window.editor;
      window.Blockly.getFocusManager().focusNode(wanted ? workspace.getBlocksByType(wanted)[0] : workspace);
    }, type);
  for (const type of [null, "summary", "measure"]) {
    await focus(type);
    await note();
    for (const key of ["i", "Shift+I", "m", "Escape", "Shift+F10"]) {
      await press(page, key);
      await note();
    }
    await press(page, "Escape");
  }
  await focus("measure");
  await press(page, "ArrowRight", "Enter");
  await note();
  await press(page, "Escape", "ArrowRight", "Enter");
  await note();
  await press(page, "Escape", "t");
  for (let part = 0; part < 4; part += 1) {
    await press(page, "ArrowRight");
    await note();
    await press(page, "ArrowLeft", "ArrowDown");
  }
  return all;
}

/** The same in both languages: names of the ontology and of keys, */
const SHARED = ["BIBFRAME", "ID", "Control + Y", "Control + Z", "Delete"];
/** and what a person typed in the sample reports, or named in the library. */
const TYPED = ["Codes", '"more"', 'Codes <b> & "more"', "no", "Shelf", "Título", "Titles"];

async function run(name) {
  const browser = await playwright[name].launch(name === "chromium" ? { executablePath: process.env.CHROMIUM_PATH } : {});
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: "en-US" });
    const signIn = async (base) => {
      const login = await context.newPage();
      await login.goto(`${base}/equipe/login`);
      await login.fill("#login", "admin");
      await login.fill("#password", password);
      await login.click("form.login button[type=submit]");
      await login.waitForURL(`${base}/equipe`);
      await login.close();
      return open(context, base);
    };

    const { page, wrong } = await signIn(await serve("en"));
    await thereAndBack(page, name);
    assert.deepEqual(wrong, [], name);
    console.log(`${name}: ${samples.length} reports open as blocks and read back the same`);
    await rules(page, name);
    await byKeyboard(page, name);
    assert.deepEqual(wrong, [], name);
    console.log(`${name}: a report is built with keys alone`);

    const english = await said(page);
    assert.deepEqual(wrong, [], name);
    await stop();
    const other = await signIn(await serve("pt-BR"));
    const portuguese = await said(other.page);
    assert.deepEqual(other.wrong, [], name);
    assert.ok(portuguese.size > 100, `${name}: ${portuguese.size}`);
    const same = [...portuguese].filter((text) => english.has(text));
    assert.deepEqual(same.sort(), [...SHARED, ...TYPED].sort(), `${name}: the same in both languages`);
    console.log(`${name}: ${portuguese.size} texts and labels in Portuguese, none of them in English`);
  } finally {
    await browser.close();
    await stop();
  }
}

try {
  for (const name of browsers) await run(name);
} finally {
  await stop();
  rmSync(dir, { recursive: true, force: true });
}
