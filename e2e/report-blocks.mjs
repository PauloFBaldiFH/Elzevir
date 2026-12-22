// SPDX-License-Identifier: GPL-3.0-or-later
// The block editor of reports under the staff security policy
// (docs/specs/operations/reports.md, "Block editor", items 1 to 5). It starts its own
// institution, so it needs no account:
//   node report-blocks.mjs ../target/debug/elzevir [chromium|firefox ...]
// No page of Elzevir loads the editor yet (RS3-02), so the script answers one address with
// a page of its own. The policy of that page is the one the server sends with a staff page,
// and the library, its style sheet and the set-up are the files the server serves.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";
import { LIBRARY, library, nameMessages, styleSheet } from "./blockly-style.mjs";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node report-blocks.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

const dir = mkdtempSync(join(tmpdir(), "elzevir-report-blocks-"));
writeFileSync(join(dir, "elzevir.lock"), "");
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

/** One block of each kind of input and field the editor uses. */
function declareBlocks() {
  window.Blockly.defineBlocksWithJsonArray([
    {
      type: "list",
      message0: "list %1 columns %2 where %3",
      args0: [
        { type: "field_dropdown", name: "ENTITY", options: [["Items", "item"], ["Works", "work"]] },
        { type: "input_statement", name: "COLUMNS" },
        { type: "input_value", name: "WHERE" },
      ],
      colour: 210,
    },
    {
      type: "column",
      message0: "column %1 heading %2",
      args0: [
        { type: "field_dropdown", name: "FIELD", options: [["title", "title"], ["call number", "call_number"]] },
        { type: "field_input", name: "HEADING", text: "" },
      ],
      previousStatement: null,
      nextStatement: null,
      colour: 160,
    },
    {
      type: "compare",
      message0: "copies at least %1 shown %2",
      args0: [
        { type: "field_number", name: "VALUE", value: 1 },
        { type: "field_checkbox", name: "SHOWN", checked: true },
      ],
      output: null,
      colour: 20,
    },
  ]);
  return {
    kind: "categoryToolbox",
    contents: [
      { kind: "category", name: "Report", contents: [{ kind: "block", type: "list" }, { kind: "block", type: "column" }] },
      { kind: "category", name: "Conditions", contents: [{ kind: "block", type: "compare" }] },
    ],
  };
}

/** Opens a page of the editor under `policy`, and collects what the browser refuses. */
async function open(context, policy, { styled }) {
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  const refused = [];
  const errors = [];
  const missing = [];
  const asked = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("response", (response) => {
    asked.push(new URL(response.url()).pathname);
    if (response.status() >= 400) missing.push(response.url());
  });
  await page.exposeFunction("refusedByPolicy", (text) => refused.push(text));
  await page.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (event) => {
      window.refusedByPolicy(`${event.effectiveDirective} ${event.blockedURI} ${event.sourceFile}`);
    });
  });
  const address = `${base}/equipe/block-editor-proof`;
  await page.route(address, (route) =>
    route.fulfill({
      headers: { "content-type": "text/html; charset=utf-8", "content-security-policy": policy },
      body: `<!doctype html><html lang="en"><head><title>Block editor</title>
<link rel="icon" href="/static/elzevir-mark.svg"><link rel="stylesheet" href="/static/elzevir.css">
${styled ? '<link rel="stylesheet" href="/static/blockly/blockly.css">' : ""}
<script src="/static/blockly/${LIBRARY}"></script><script src="/static/elzevir-report-blocks.js"></script></head>
<body><button id="before">Before</button><div id="editor"></div><button id="after">After</button></body></html>`,
    }),
  );
  await page.goto(address);
  await nameMessages(page);
  const toolbox = await page.evaluate(declareBlocks);
  await page.evaluate(() => {
    const editor = document.getElementById("editor");
    editor.style.width = "1000px";
    editor.style.height = "560px";
  });
  // The events of the policy reach the page after the change that caused them.
  const settled = () => page.evaluate(() => new Promise((done) => setTimeout(done, 100)));
  return { page, refused, errors, missing, asked, toolbox, settled };
}

/** What the workspace holds: each block with its fields and the blocks in its inputs. */
const definition = (page) =>
  page.evaluate(() => {
    const plain = ({ type, fields, inputs, next }) => ({
      type,
      ...(fields && { fields }),
      ...(inputs && { inputs: Object.fromEntries(Object.entries(inputs).map(([name, { block }]) => [name, plain(block)])) }),
      ...(next && { next: plain(next.block) }),
    });
    const { blocks } = window.Blockly.serialization.workspaces.save(window.Blockly.getMainWorkspace());
    return (blocks?.blocks ?? []).map(plain);
  });

/**
 * Presses the keys one at a time, each after the editor has drawn what the last one did and
 * written it down for undo, which it does in a task after the next frame.
 */
const press = async (page, ...keys) => {
  for (const key of keys) {
    await page.keyboard.press(key);
    await page.evaluate(async () => {
      await window.Blockly.renderManagement.finishQueuedRenders();
      await new Promise((done) => requestAnimationFrame(() => setTimeout(() => setTimeout(done))));
    });
  }
};

/** Builds a report with keys alone, and leaves the editor by them. */
async function byKeyboard(page) {
  /** Moves with Tab until the focus is where `found` says; browsers count the stops apart. */
  const tabUntil = async (found) => {
    for (let steps = 0; steps < 6; steps += 1) {
      await press(page, "Tab");
      if (await page.evaluate(found)) return;
    }
    assert.fail(await page.evaluate(() => document.activeElement?.outerHTML.slice(0, 200)));
  };
  await page.focus("#before");
  await tabUntil(() => document.activeElement?.getAttribute("role") === "treeitem");
  // The report block, from the first category to the workspace.
  await press(page, "ArrowRight", "Enter", "Enter");
  assert.deepEqual(await definition(page), [{ type: "list", fields: { ENTITY: "item" } }]);
  // Its columns slot has the focus, and receives a column.
  await press(page, "ArrowRight", "ArrowDown", "t", "ArrowRight", "ArrowDown", "Enter", "Enter");
  // The column's list is opened, and its second choice taken.
  await press(page, "ArrowRight", "Enter", "ArrowDown", "Enter");
  const column = { type: "column", fields: { FIELD: "call_number", HEADING: "" } };
  assert.deepEqual(await definition(page), [{ type: "list", fields: { ENTITY: "item" }, inputs: { COLUMNS: column } }]);
  // Its heading is typed.
  await press(page, "ArrowRight", "Enter");
  await page.keyboard.type("Shelf");
  await press(page, "Enter");
  const headed = { ...column, fields: { FIELD: "call_number", HEADING: "Shelf" } };
  assert.deepEqual(await definition(page), [{ type: "list", fields: { ENTITY: "item" }, inputs: { COLUMNS: headed } }]);
  await press(page, "Control+z");
  assert.deepEqual(await definition(page), [{ type: "list", fields: { ENTITY: "item" }, inputs: { COLUMNS: column } }]);
  // The context menu opens and closes.
  await press(page, "ArrowLeft", "ArrowLeft", "Shift+F10");
  await page.locator(".blocklyContextMenu").waitFor();
  await press(page, "Escape");
  // Out of the editor, with no trap.
  await press(page, "w");
  await tabUntil(() => document.activeElement?.id === "after");
}

/** Drags a condition from the toolbox into the report, marks a mistake on it, and deletes it. */
async function byPointer(page) {
  await page.locator(".blocklyToolboxCategory", { hasText: "Conditions" }).click();
  const block = await page.locator(".blocklyFlyout .compare, .blocklyFlyout .blocklyDraggable").first().boundingBox();
  const slot = await page.evaluate(() => {
    const report = window.Blockly.getMainWorkspace().getTopBlocks()[0];
    const { x, y } = window.Blockly.utils.svgMath.wsToScreenCoordinates(
      report.workspace,
      new window.Blockly.utils.Coordinate(report.getInput("WHERE").connection.x, report.getInput("WHERE").connection.y),
    );
    return { x, y };
  });
  await page.mouse.move(block.x + 12, block.y + block.height / 2);
  await page.mouse.down();
  await page.mouse.move(slot.x + 40, slot.y + 20, { steps: 8 });
  await page.mouse.move(slot.x + 14, slot.y + block.height / 2, { steps: 8 });
  await page.mouse.up();
  const [report] = await definition(page);
  assert.equal(report.inputs.WHERE?.type, "compare", JSON.stringify(report));
  await page.evaluate(() => {
    const [condition] = window.Blockly.getMainWorkspace().getBlocksByType("compare");
    condition.setWarningText("This number is missing");
  });
  await page.locator(".blocklyIconGroup").first().click();
  await page.locator(".blocklyBubble").first().waitFor();
  // The condition is deleted with its open warning, and brought back.
  const kept = await definition(page);
  await page.evaluate(() => window.Blockly.getFocusManager().focusNode(window.Blockly.getMainWorkspace().getBlocksByType("compare")[0]));
  await press(page, "Delete");
  assert.equal((await definition(page))[0].inputs.WHERE, undefined);
  await press(page, "Control+z");
  assert.deepEqual(await definition(page), kept);
}

async function run(name) {
  const browser = await playwright[name].launch(name === "chromium" ? { executablePath: process.env.CHROMIUM_PATH } : {});
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const policy = (await context.request.get(`${base}/equipe/login`)).headers()["content-security-policy"];
    assert.ok(policy.includes("default-src 'self'") && !policy.includes("unsafe") && !policy.includes("data:"), policy);

    // The style sheet served is the one the library would add (item 3).
    const served = await (await context.request.get(`${base}/static/blockly/blockly.css`)).text();
    assert.equal(served, await styleSheet(browser), "run `node blockly-style.mjs --write`");
    assert.equal(await (await context.request.get(`${base}/static/blockly/${LIBRARY}`)).text(), library);

    // The library set up by itself is refused, so the test below does see violations (item 5).
    const stock = await open(context, policy, { styled: false });
    await stock.page.evaluate((toolbox) => window.Blockly.inject("editor", { toolbox, renderer: "zelos", media: "/static/blockly/" }), stock.toolbox);
    await stock.settled();
    assert.ok(stock.refused.some((text) => text.startsWith("style-src")), `${name}: ${stock.refused}`);
    await stock.page.close();

    const { page, refused, errors, missing, asked, toolbox, settled } = await open(context, policy, { styled: true });
    await page.evaluate((contents) => window.ElzevirReportBlocks.inject(document.getElementById("editor"), contents), toolbox);
    await byKeyboard(page);
    await byPointer(page);
    // The page is laid out: the toolbox beside the workspace, and both inside the editor.
    const box = (selector) => page.locator(selector).first().boundingBox();
    const [editor, tools, drawing] = [await box("#editor"), await box(".blocklyToolbox"), await box("svg.blocklySvg")];
    assert.equal(tools.height, editor.height, name);
    assert.ok(tools.width < editor.width / 2, `${name}: ${tools.width}`);
    assert.equal(drawing.height, editor.height, name);
    await settled();
    assert.deepEqual(refused, [], name);
    assert.deepEqual(errors, [], name);
    assert.deepEqual(missing, [], name);
    assert.ok(asked.includes("/static/blockly/dropdown-arrow.svg"), `${name}: ${asked}`);
    console.log(`${name}: the block editor works under "${policy}"`);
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
