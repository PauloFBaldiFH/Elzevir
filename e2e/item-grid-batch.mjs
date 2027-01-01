// SPDX-License-Identifier: GPL-3.0-or-later
// The item grid's batch values and refusals in text (docs/specs/catalog/items.md, items 30
// to 35; evolution roadmap item W1-21). Pass 3 scanned six Items into an Instance with
// none and needed 35 keys besides the scans, because each row asked for its home branch
// and policy in a library that has one of each, and the refusal said only "see the marked
// cells" (findings C5 and C6). Inverted: the same six scans save with Ctrl+Enter alone;
// where the library has a choice, the refusal names each cell and its reason, and fixing
// a refused cell in the middle of the batch saves every row, none lost.
// Its Items, given no location, start at the one the branch chose (items 44 and 45).
// Then a block copied from a spreadsheet fills the grid (items 36 to 43, item W3-10).
// Last, the grid and the form of one copy by a record template: keys, scans and paste over
// the columns on the screen (docs/specs/catalog/record-templates.md, items 27 to 32).
//
// Usage: node item-grid-batch.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node item-grid-batch.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

function marcRecord(id, title) {
  const fields = [
    ["001", `${id}\x1e`],
    ["245", `10\x1fa${title}\x1e`],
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

/** A library with one record per browser and no Items, and `branches` branches and policies. */
function library(branches) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-grid-batch-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  writeFileSync(join(dir, "records.mrc"), Buffer.concat([marcRecord("e2egrid1", "Synthetic grid chromium"), marcRecord("e2egrid2", "Synthetic grid firefox")]));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  for (let id = 1; id <= branches; id++) {
    db.prepare("INSERT INTO branches (id, name) VALUES (?, ?)").run(id, `Branch ${id}`);
    db.prepare("INSERT INTO circulation_policies (id, name) VALUES (?, ?)").run(id, `Policy ${id}`);
    // The same shelving place in every branch: its name alone does not say which.
    db.prepare("INSERT INTO sublocations (id, branch_id, name) VALUES (?, ?, 'Tall shelf')").run(id, id);
  }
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

async function until(page, found, what) {
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

/** What a barcode reader does: the code, then Enter. */
async function scan(page, code) {
  await page.keyboard.type(code, { delay: 2 });
  await page.keyboard.press("Enter");
}

/** The Items of the record titled `title`: barcode, home branch, policy, price and shelving place. */
function items(dir, title) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const rows = db
    .prepare(
      "SELECT barcode, home_branch, policy_id AS policy, price_cents AS price, sublocation_id AS place FROM items WHERE instance_id = (SELECT id FROM instances WHERE title LIKE ?) ORDER BY id",
    )
    .all(`${title}%`);
  db.close();
  return rows.map((row) => ({ ...row }));
}

async function signIn(browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  return { context, page };
}

/** Signs in and opens the grid of the record titled `title`, as the Pass 3 script did. */
async function openGrid(browser, base, title) {
  const { context, page } = await signIn(browser, base);
  await page.goto(`${base}/equipe/acervo?q=${encodeURIComponent(`"${title}"`)}`);
  // The search opens a single family; another click would close it.
  await page.evaluate(() => {
    const family = document.querySelector(".family-focus");
    if (family) family.open = true;
  });
  await page.locator('.family-focus[open] button[data-action="edit-items"]:visible').first().click();
  await until(page, () => page.evaluate(() => document.activeElement?.matches("elz-item-grid td[role=gridcell]")), "the grid's first cell");
  return { context, page };
}

/** The only branch starts its new Items at its only shelving place (items 44 and 45). */
async function startAtTheShelf(browser, base) {
  const { context, page } = await signIn(browser, base);
  await page.goto(`${base}/equipe/admin/cadastros`);
  const place = page.locator("select[name=new_item_place]");
  await place.selectOption({ label: "Tall shelf" });
  await page.locator('button[value="new-item-place"]').click();
  await page.waitForURL(/saved=1/);
  assert.equal(await place.evaluate((select) => select.selectedOptions[0].textContent), "Tall shelf", "the choice is kept");
  await context.close();
}

/** C5 inverted: one branch and one policy, six scans and Ctrl+Enter. */
async function oneOfEach(name, browser, base, dir) {
  const title = `Synthetic grid ${name}`;
  await startAtTheShelf(browser, base);
  const { context, page } = await openGrid(browser, base, title);
  const column = await page.locator("elz-item-grid thead th").evaluateAll((all) => all.findIndex((th) => th.dataset.col === "location"));
  const start = page.locator("elz-item-grid tbody tr").first().locator("td").nth(column);
  assert.deepEqual([await start.textContent(), await start.getAttribute("data-placeholder")], ["", "Tall shelf"], `${name}: the new row says where it starts`);
  const codes = name === "chromium" ? ["000301", "000302", "000303", "000304", "000305", "000306"] : ["000401", "000402", "000403", "000404", "000405", "000406"];
  for (const code of codes) await scan(page, code);
  // The keys besides the scans, counted as Pass 3 counted them.
  const keys = 1;
  await page.keyboard.press("Control+Enter");
  await until(page, async () => items(dir, title).length === 6, `${name}: six Items saved`);
  assert.ok(keys < 35, `${name}: ${keys} keys besides the scans, against 35 in Pass 3`);
  assert.deepEqual(
    items(dir, title).map((row) => [row.barcode, row.home_branch, row.policy, row.place]),
    codes.map((code) => [code, 1, 1, 1]),
    `${name}: each Item has the only branch, the only policy and the place where new Items start`,
  );
  await context.close();
  return keys;
}

/** C6 inverted: two branches and two policies; the refusal names each cell. */
async function aChoice(name, browser, base, dir) {
  const title = `Synthetic grid ${name}`;
  const { context, page } = await openGrid(browser, base, title);
  const home = page.locator('select.grid-batch-value[data-col="home_branch"]');
  assert.equal(await home.inputValue(), "", `${name}: with two branches, the batch does not choose one`);
  const codes = name === "chromium" ? ["000501", "000502", "000503"] : ["000601", "000602", "000603"];
  for (const code of codes) await scan(page, code);
  await page.keyboard.press("Control+Enter");
  const alert = page.locator(".item-grid .grid-alert");
  await until(page, () => alert.isVisible(), `${name}: the refusal`);
  const text = await alert.textContent();
  for (const row of [1, 2, 3]) {
    assert.ok(text.includes(`Row ${row}, Home branch: This column cannot be empty.`), `${name}: row ${row}'s home branch in "${text}"`);
  }
  assert.match(text, /Row 1, Circulation policy: This column cannot be empty\./, `${name}: the policy too`);
  const reason = page.locator(".item-grid .grid-cell-reason");
  assert.equal(await reason.textContent(), "Row 1, Home branch: This column cannot be empty.", `${name}: the focused cell says its reason`);
  assert.equal(items(dir, title).length, 0, `${name}: nothing saved`);

  // The batch values fill every new row; a bad price in the middle row is refused alone.
  await home.selectOption("2");
  await page.locator('select.grid-batch-value[data-col="policy"]').selectOption("2");
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    const row = grid.querySelector("tbody").rows[1];
    const price = grid.columns.findIndex((column) => column.name === "price");
    grid.place(grid.cells(row)[price]);
  });
  await page.keyboard.type("abc");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+Enter");
  await until(page, async () => (await alert.textContent()).includes("Row 2, Price:"), `${name}: the price refused alone`);
  assert.ok(!(await alert.textContent()).includes("Home branch"), `${name}: the batch filled the branches`);
  assert.match(await reason.textContent(), /^Row 2, Price: /, `${name}: the focus on the refused price`);
  assert.equal(items(dir, title).length, 0, `${name}: still nothing saved`);
  // Fixed in place: the three rows go in, the ones around it included.
  await page.keyboard.press("F2");
  await page.keyboard.press("Control+a");
  await page.keyboard.type("12,50");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+Enter");
  await until(page, async () => items(dir, title).length === 3, `${name}: three Items saved`);
  assert.deepEqual(
    items(dir, title).map((row) => [row.barcode, row.home_branch, row.policy]),
    codes.map((code) => [code, 2, 2]),
    `${name}: every row kept and the batch values in each`,
  );
  await context.close();
}

/** What Ctrl+V does with `text` on the clipboard, wherever the focus is. */
async function paste(page, text) {
  await page.evaluate((copied) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", copied);
    const event = new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true });
    // Firefox gives a synthetic event an empty clipboard of its own.
    if (!event.clipboardData?.getData("text/plain")) Object.defineProperty(event, "clipboardData", { value: clipboardData });
    document.activeElement.dispatchEvent(event);
  }, text);
}

/** Moves the focus to the cell of `column` in row `row`, both from zero. */
async function cell(page, row, column) {
  await page.evaluate(([at, name]) => {
    const grid = document.querySelector("elz-item-grid");
    grid.place(grid.cells(grid.querySelector("tbody").rows[at])[grid.columns.findIndex((each) => each.name === name)]);
  }, [row, column]);
}

/** The text of each cell of the grid, row by row. */
function shown(page) {
  return page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    return [...grid.querySelector("tbody").rows].map((row) => grid.cells(row).map((each) => each.textContent));
  });
}

/** Items 36 to 43 (W3-10): a block copied from a spreadsheet, and all that can be wrong in it. */
async function pasting(name, browser, base, dir) {
  const title = `Synthetic grid ${name}`;
  const { context, page } = await openGrid(browser, base, title);
  const alert = page.locator(".item-grid .grid-alert");
  const code = (n) => `000${name === "chromium" ? 7 : 8}0${n}`;
  const line = (...cells) => cells.join("\t");

  // Lines as a spreadsheet copies them, over the one waiting row: names in any letter
  // case, a quoted cell with a line break and quotes, a blank line and blank places.
  await paste(page, [
    line(code(1), "2026/1", '"028.5\nS1 ""a"""', "branch 2", "", "TALL SHELF"),
    line(code(2), "2026/2", "028.5 S2", "Branch 1", "Branch 2", "Tall shelf"),
    "",
    line(code(3), "", "", "Branch 2", "", ""),
    "",
  ].join("\r\n"));
  await until(page, () => alert.isVisible(), `${name}: the paste answered`);
  assert.match(await alert.textContent(), /^Rows filled: 3, 2 of them new\. Nothing is saved yet/, name);
  assert.deepEqual((await shown(page)).map((row) => row.slice(0, 6)), [
    [code(1), "2026/1", '028.5 S1 "a"', "Branch 2", "", "Tall shelf"],
    [code(2), "2026/2", "028.5 S2", "Branch 1", "Branch 2", "Tall shelf"],
    [code(3), "", "", "Branch 2", "", ""],
  ], `${name}: the block, and a blank cell never takes the row above`);
  assert.equal(items(dir, title).length, 0, `${name}: a paste saves nothing`);

  // Names the library does not have stay in their cells, refused, and hold the batch.
  await cell(page, 0, "policy");
  await paste(page, "Policy 1\npolicy 9\n2\n");
  const text = await alert.textContent();
  assert.ok(text.includes("Row 2, Circulation policy: “policy 9” is not a name"), `${name}: ${text}`);
  assert.ok(text.includes("Row 3, Circulation policy: “2” is not a name"), `${name}: a stored number is no name`);
  let sent = 0;
  page.on("request", (request) => { if (request.method() === "POST") sent += 1; });
  await page.keyboard.press("Control+Enter");
  assert.equal(sent, 0, `${name}: not sent while a cell is refused`);
  assert.equal((await shown(page))[1][7], "policy 9", `${name}: the pasted text is still there`);
  assert.match(await page.locator(".item-grid .grid-cell-reason").textContent(), /^Row 2, Circulation policy: “policy 9”/, `${name}: the focus and its reason`);
  await paste(page, "Policy 2\nPolicy 2");
  assert.equal(await page.locator(".item-grid td.invalid").count(), 0, `${name}: another value takes the refusal away`);
  await page.keyboard.press("Control+Enter");
  await until(page, async () => items(dir, title).length === 3, `${name}: three Items saved`);
  assert.deepEqual(items(dir, title).map((row) => [row.barcode, row.home_branch, row.policy, row.place]), [[code(1), 2, 1, 2], [code(2), 1, 2, 1], [code(3), 2, 2, null]], `${name}: each place is one of its row's branch`);
  await until(page, () => page.evaluate(() => !document.querySelector("elz-item-grid").dirty), `${name}: the grid saved`);

  // Over saved Items a blank cell erases nothing.
  await cell(page, 0, "barcode");
  await paste(page, line("", "2026/9"));
  assert.deepEqual((await shown(page))[0].slice(0, 2), [code(1), "2026/9"], `${name}: the stored barcode stays`);

  // More than fits is refused whole, with both numbers.
  const before = await shown(page);
  await cell(page, 0, "copy_number");
  await paste(page, line("1", "2,00", "3,00", "extra"));
  assert.match(await alert.textContent(), /^Nothing was pasted: the block has 4 columns, and the grid has 3 from this cell on/, name);
  await cell(page, 0, "barcode");
  await paste(page, Array.from({ length: 501 }, (_, n) => `many${n}`).join("\n"));
  assert.match(await alert.textContent(), /^Nothing was pasted: 501 rows would wait to be saved, and one save takes at most 500/, name);
  assert.deepEqual(await shown(page), before, `${name}: a refused block changes nothing`);

  // While a scan is awaited: a list of barcodes is one Item each, not one long barcode.
  await cell(page, 2, "barcode");
  await page.keyboard.press("F2");
  await page.keyboard.press("Enter");
  await paste(page, `${code(4)}\n${code(5)}\n`);
  assert.deepEqual((await shown(page)).map((row) => row[0]), [1, 2, 3, 4, 5].map(code), `${name}: one row per line`);
  await context.close();
}

/** A template that leaves the sublocation out and requires the call number. */
function template(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`INSERT INTO form_templates (id, position, name, is_on) VALUES (1, 1, 'Fictional', 1);
    INSERT INTO form_template_uses (template_id, kind, code) VALUES (1, 1, 'Text'), (1, 2, 'txt'), (1, 3, 'mono');
    INSERT INTO form_template_sections (template_id, position, name) VALUES (1, 1, 'Titles'), (1, 2, 'The copy');
    INSERT INTO form_template_fields (template_id, section, position, entity, property, demand, label, help) VALUES
      (1, 1, 1, 2, 'title', 'optional', NULL, NULL), (1, 1, 2, 3, 'title', 'optional', NULL, NULL),
      (1, 2, 1, 4, 'identifiedBy', 'optional', NULL, NULL),
      (1, 2, 2, 4, 'shelfMark', 'required', 'Call mark', 'As on the spine.'),
      (1, 2, 3, 4, 'note', 'recommended', 'Note of the copy', NULL);`);
  db.close();
}

/** The columns on the screen, by name. */
function columns(page) {
  return page.locator("elz-item-grid thead th[data-col]").evaluateAll((all) => all.filter((th) => th.offsetParent).map((th) => th.dataset.col));
}

async function byTemplate(name, browser, base, dir) {
  const title = `Synthetic grid ${name}`;
  const { context, page } = await openGrid(browser, base, title);
  const code = (n) => `000${name === "chromium" ? 5 : 6}0${n}`;
  const focus = () => page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    return grid.columns[grid.at(document.activeElement).column]?.name;
  });
  const kept = ["barcode", "inventory_number", "call_number", "home_branch", "holding_branch", "policy", "copy_number", "price", "replacement_price"];
  assert.deepEqual(await columns(page), kept, `${name}: the template leaves two columns out`);
  const head = page.locator('elz-item-grid th[data-col="call_number"]');
  assert.match(await head.textContent(), /^Call mark required/, `${name}: the library's name and what is asked`);
  assert.match(await page.locator("#grid-help-call_number").textContent(), /As on the spine\./);

  // The keys go through what is on the screen, and stop at its ends.
  for (const next of kept.slice(1)) {
    await page.keyboard.press("ArrowRight");
    assert.equal(await focus(), next, `${name}: the arrow goes to ${next}`);
  }
  await page.keyboard.press("Tab");
  assert.equal(await focus(), "replacement_price");
  await cell(page, 0, "barcode");

  // Reading one barcode after another still makes one row each; the call number is asked for.
  for (const n of [1, 2]) await scan(page, code(n));
  await page.keyboard.press("Control+Enter");
  const alert = page.locator(".item-grid .grid-alert");
  await until(page, async () => (await page.locator(".item-grid td.invalid").count()) === 2, `${name}: two cells refused`);
  assert.match(await alert.textContent(), /Row 1, Call mark: The record template “Fictional” requires “Call mark”/, name);
  assert.equal(items(dir, title).length, 0, `${name}: nothing was saved`);
  assert.equal(await focus(), "call_number", `${name}: the focus is on the refused cell`);

  // A block from a spreadsheet goes over the columns on the screen: the circulation type
  // comes after the holding branch.
  await paste(page, [["A 1", "Branch 1", "Branch 1", "Policy 1", "c. 1"], ["A 2", "Branch 1", "Branch 1", "Policy 1", "c. 2"]].map((line) => line.join("\t")).join("\n"));
  assert.deepEqual((await shown(page)).map((row) => row.slice(0, 9)), [1, 2].map((n) => [code(n), "", `A ${n}`, "Branch 1", "Branch 1", "", "", "Policy 1", `c. ${n}`]), `${name}: the block skips what nobody sees`);
  await page.keyboard.press("Control+Enter");
  await until(page, async () => items(dir, title).length === 2, `${name}: two Items saved`);
  await until(page, () => page.evaluate(() => !document.querySelector("elz-item-grid").dirty), `${name}: the grid saved`);

  // Every column, by keyboard; a value left in one that goes away is named and kept.
  const all = page.locator('[data-grid="columns"]');
  const outside = page.locator(".item-grid .grid-outside");
  assert.equal(await outside.isVisible(), false);
  await all.press("Enter");
  assert.equal(await all.getAttribute("aria-pressed"), "true");
  assert.equal((await columns(page)).length, 11);
  await cell(page, 0, "location");
  await paste(page, "Tall shelf");
  await all.press("Enter");
  assert.match(await outside.textContent(), /^Not shown, with a value: Location\./, name);
  await cell(page, 1, "barcode");
  await page.keyboard.press("F2");
  await page.keyboard.press("Enter");
  await scan(page, code(3));
  await cell(page, 2, "call_number");
  await paste(page, "A 3");
  await page.keyboard.press("Control+Enter");
  await until(page, async () => items(dir, title).length === 3, `${name}: the third Item saved`);
  assert.deepEqual(items(dir, title).map((row) => row.place), [1, null, null], `${name}: the value out of sight is saved, and no new row takes it`);

  // The form of one copy, in the sections of the template.
  await cell(page, 0, "barcode");
  await page.locator('[data-grid="describe"]').press("Enter");
  const form = page.locator(".item-describe .record-form");
  await form.waitFor();
  const visible = await form.locator(".form-field").evaluateAll((fields) => fields.filter((field) => field.offsetParent).map((field) => field.dataset.name));
  assert.ok(visible.includes("Note of the copy"), `${name}: ${visible}`);
  assert.ok(visible.length < 4, `${name}: the other fields are out of sight: ${visible}`);
  await form.locator(".form-show-all").press("Enter");
  assert.ok((await form.locator(".form-field").evaluateAll((fields) => fields.filter((field) => field.offsetParent).length)) > 10, `${name}: every field`);
  await context.close();
}

for (const [branches, run] of [[1, oneOfEach], [2, aChoice], [2, pasting], [1, byTemplate]]) {
  const dir = library(branches);
  if (run === byTemplate) template(dir);
  const { server, base } = await serve(dir);
  try {
    for (const name of browsers) {
      const browser = await playwright[name].launch();
      try {
        const keys = await run(name, browser, base, dir);
        console.log(`${name}: ${keys ? `six scans saved with ${keys} key` : run === pasting ? "a block from a spreadsheet filled the grid" : run === byTemplate ? "the template drew the grid, and nothing was lost" : "each refused cell said why, and nothing was lost"}`);
      } finally {
        await browser.close();
      }
    }
  } finally {
    // The server writes its index as it stops; remove the folder after it exits.
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
