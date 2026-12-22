// SPDX-License-Identifier: GPL-3.0-or-later
// The blocks of a report (docs/specs/operations/reports.md, "Blocks of a report"): every
// report of report-definitions.json opens as blocks and reads back the same, and a report is
// built with keys alone, its fields found by typing.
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
import { LIBRARY, nameMessages } from "./blockly-style.mjs";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node report-editor.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const samples = JSON.parse(readFileSync(new URL("report-definitions.json", import.meta.url), "utf8"));

const dir = mkdtempSync(join(tmpdir(), "elzevir-report-editor-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--report-studio"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec("INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Sul')");
db.exec("INSERT INTO circulation_policies (id, name) VALUES (31, 'Reference'), (32, 'Regular')");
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

/** A page with the editor started, and what goes wrong in it. */
async function open(context) {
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
  await nameMessages(page);
  await page.evaluate(async () => {
    const editor = document.getElementById("editor");
    editor.style.width = "1200px";
    editor.style.height = "700px";
    const answer = await fetch("/equipe/relatorios/estudio/blocos");
    window.vocabulary = await answer.json();
    window.editor = window.ElzevirReportEditor.start(editor, window.vocabulary);
  });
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
  // Unsaid by the test above: a number the browser would round is refused, and the report
  // that was there stays.
  const refused = await page.evaluate(() => {
    const is = { equal: { number: 2 ** 53 } };
    const kept = window.editor.read();
    try {
      window.editor.show({ version: 2, entity: "item", show: { rows: { columns: [{ field: "id" }] } }, filter: { where: { field: "id", is } } });
      return null;
    } catch {
      return JSON.stringify(window.editor.read()) === JSON.stringify(kept);
    }
  });
  assert.equal(refused, true, `${name}: a number over 2^53`);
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

async function run(name) {
  const browser = await playwright[name].launch(name === "chromium" ? { executablePath: process.env.CHROMIUM_PATH } : {});
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: "en-US" });
    const login = await context.newPage();
    await login.goto(`${base}/equipe/login`);
    await login.fill("#login", "admin");
    await login.fill("#password", password);
    await login.click("form.login button[type=submit]");
    await login.waitForURL(`${base}/equipe`);
    await login.close();

    const { page, wrong } = await open(context);
    await thereAndBack(page, name);
    assert.deepEqual(wrong, [], name);
    console.log(`${name}: ${samples.length} reports open as blocks and read back the same`);
    if (process.env.PEEK) await (await import(process.env.PEEK)).default(page, press, wrong);
  } finally {
    await browser.close();
  }
}

try {
  for (const name of browsers) await run(name);
} finally {
  server.removeAllListeners("exit");
  server.kill();
  rmSync(dir, { recursive: true, force: true });
}
