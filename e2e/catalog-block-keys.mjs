// SPDX-License-Identifier: GPL-3.0-or-later
// The keyboard of the catalog's blocks (docs/UI_BIBFRAME_INTERACTION_SPEC.md, §§3, 7.1 and
// 13; evolution roadmap item W1-21). The keyboard steps of the Pass 3 acceptance script for
// the blocks, with its findings turned into assertions: from the family row, `→` goes into
// the blocks without a stop on the toolbar (C1); the arrows reach the authorities, the Work,
// the Instance and the Items, and come back (C2); `E`, `G`, `M` and `?` do what the help
// says (C3), and the help lists the screen's keys, every one of which this script presses
// (C10). `Esc` never drops an edit in silence. Nothing here uses Tab or the pointer once
// the page is open.
//
// Usage: node catalog-block-keys.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node catalog-block-keys.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

/** A MARC21 record from `[tag, data]` fields, data fields with indicators and subfields. */
function marcRecord(fields) {
  let directory = "";
  let body = "";
  for (const [tag, data] of fields) {
    const field = `${data}\x1e`;
    directory += tag + String(Buffer.byteLength(field)).padStart(4, "0") + String(Buffer.byteLength(body)).padStart(5, "0");
    body += field;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  const leader = String(total).padStart(5, "0") + "nam a22" + String(base).padStart(5, "0") + " a 4500";
  return Buffer.from(leader + directory + body + "\x1d");
}

/** A library with one fictional record: two agents, two subjects, one Instance, three Items. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-block-keys-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const record = marcRecord([
    ["001", "e2eblocks1"],
    ["100", "1 \x1faAndrade, Lucia Ferraz\x1feauthor"],
    ["245", "10\x1faCaminho da memoria"],
    ["650", " 4\x1faGeografia"],
    ["650", " 4\x1faNavegacao"],
    ["700", "1 \x1faGusmao, Iris\x1feillustrator"],
  ]);
  writeFileSync(join(dir, "record.mrc"), record);
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances LIMIT 1",
  );
  for (const barcode of ["000201", "000202", "000203"]) item.run(barcode);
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

/** Waits until `found` answers something, and returns it. */
async function until(page, found, what) {
  const deadline = Date.now() + 15000;
  for (;;) {
    const value = await found().catch(() => undefined);
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

/** The block with the focus: its column and its node, or the element when it is no block. */
const at = (page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    const block = active?.closest?.('.card[data-level], li.item-pill[data-level="items"]');
    if (block === active) return { level: block.dataset.level, node: block.dataset.node ?? `item ${block.dataset.item}`, parent: block.dataset.parent ?? "" };
    return { level: "", node: `${active?.tagName ?? ""}.${active?.className ?? ""}`, parent: "" };
  });

async function check(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  let keys = 0;
  const press = async (key) => {
    keys += 1;
    await page.keyboard.press(key);
  };
  const expect = async (level, where) => {
    const found = await until(page, async () => {
      const now = await at(page);
      return now.level === level ? now : undefined;
    }, `${name}: ${where} in the column ${level}`);
    return found;
  };

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  await page.goto(`${base}/equipe/acervo?q=caminho`);
  // The listing's row is where the script starts (Pass 3, document 33, §4, step 1).
  await page.locator("summary.family-row").first().focus();

  // C1: → goes into the blocks; no Tab passes the toolbar.
  await press("ArrowRight");
  const first = await expect("auth", "→ from the family row");
  assert.equal(keys, 1, `${name}: one key from the row to the first block`);

  // ↑ and ↓ go through the four authorities and stop at the ends.
  const authorities = [first.node];
  for (let step = 0; step < 3; step += 1) {
    await press("ArrowDown");
    authorities.push((await expect("auth", "↓ among the authorities")).node);
  }
  assert.equal(new Set(authorities).size, 4, `${name}: four authorities, each once: ${authorities}`);
  await press("ArrowDown");
  assert.equal((await at(page)).node, authorities[3], `${name}: ↓ stops at the last authority`);
  await press("ArrowUp");
  assert.equal((await at(page)).node, authorities[2], `${name}: ↑ goes back`);

  // C2: → reaches the Work, the Instance and the Items; ← comes back along the cords.
  await press("ArrowRight");
  const work = await expect("work", "→ from an authority");
  await press("ArrowRight");
  const instance = await expect("instance", "→ from the Work");
  assert.equal(instance.parent, work.node, `${name}: the Work's own Instance`);
  await press("ArrowRight");
  const item = await expect("items", "→ from the Instance");
  assert.equal(item.parent, instance.node, `${name}: the Instance's own Item`);
  await press("ArrowDown");
  const second = await expect("items", "↓ among the Items");
  assert.notEqual(second.node, item.node, `${name}: ↓ goes to the next Item`);
  await press("ArrowLeft");
  assert.equal((await expect("instance", "← from an Item")).node, instance.node, `${name}: ← goes to the Item's Instance`);
  await press("ArrowLeft");
  assert.equal((await expect("work", "← from the Instance")).node, work.node, `${name}: ← goes to the Work`);

  // G, then a letter: each column of the family in two keys. No Hub: G H does nothing.
  for (const [letter, level] of [["x", "items"], ["w", "work"], ["i", "instance"], ["a", "auth"]]) {
    await press("g");
    await press(letter);
    await expect(level, `G ${letter.toUpperCase()}`);
  }
  const before = await at(page);
  await press("g");
  await press("h");
  assert.deepEqual(await at(page), before, `${name}: G H without a Hub leaves the focus where it was`);

  // ?: one help dialog, the header's keys and this screen's.
  await press("?");
  const help = page.locator("#staff-keys");
  await until(page, () => help.evaluate((dialog) => dialog.open), `${name}: ? opens the keyboard help`);
  assert.equal(await page.locator("dialog[open]").count(), 1, `${name}: one dialog`);
  const listed = await help.locator(".keys-list-screen dt").allTextContents();
  const exercised = ["↑ ↓", "→", "← →", "Enter", "G, then A H W I X", "F2 / E", "M", "N", "Esc"];
  // The keys this script does not press are proved by their own tests: C by
  // catalog-cords.mjs, Ctrl+Enter and Ctrl+D by the grid's, Alt+↑ and Alt+↓ by the form's,
  // Alt+PgUp, Alt+PgDn, Ctrl+/ and F1 by record-form-index.mjs, Alt+Z by the zoom's, P by
  // pile-cataloging.mjs, Ctrl+Z by catalog-undo.mjs.
  const elsewhere = ["C", "Ctrl+Enter", "Ctrl+D", "Alt+↑ Alt+↓", "Alt+PgUp Alt+PgDn", "Ctrl+/", "F1", "Alt+Z", "P", "Ctrl+Z"];
  assert.deepEqual([...listed].sort(), [...exercised, ...elsewhere].sort(), `${name}: the screen's keys in the help`);
  await press("Escape");
  await until(page, async () => !(await help.evaluate((dialog) => dialog.open)), `${name}: Esc closes the help`);
  await expect("auth", "the focus back after the help");

  // M on an agent: the other agent is the one to merge into; Esc leaves with nothing done.
  const agent = page.locator('.card[data-level="auth"]:has([data-action="merge-authority"][data-merge*="/autoridade/"])').first();
  await agent.focus();
  const status = page.locator("#catalog-keys-status");
  await press("m");
  await until(page, async () => (await status.isVisible()) && (await status.textContent()).startsWith("Merge"), `${name}: M says what it chooses`);
  const chosen = await expect("auth", "M points at another agent");
  assert.notEqual(chosen.node, await agent.getAttribute("data-node"), `${name}: the choice is another block`);
  await press("Escape");
  await until(page, async () => !(await status.isVisible()), `${name}: Esc ends the choice`);
  assert.equal((await at(page)).node, await agent.getAttribute("data-node"), `${name}: the focus back on the agent`);
  await press("m");
  await expect("auth", "M again");
  await press("Enter");
  const decision = page.locator("dialog.move-dialog");
  await until(page, () => decision.evaluate((dialog) => dialog.open), `${name}: Enter opens the merge decision`);
  assert.match(await decision.textContent(), /Gusmao|Andrade/, `${name}: the decision names the agents`);
  await page.keyboard.press("Escape");
  await until(page, async () => !(await decision.evaluate((dialog) => dialog.open)), `${name}: Esc closes the decision`);

  // E edits the Instance; Esc with nothing typed returns to the list.
  await page.locator(".card-instance").first().focus();
  await press("e");
  const form = page.locator(".card-instance .record-form").first();
  await until(page, () => form.isVisible(), `${name}: E opens the Instance's form`);
  await page.locator(".card-instance").first().focus();
  await press("Escape");
  await until(page, async () => (await at(page)).node.startsWith("SUMMARY"), `${name}: Esc goes back to the family row`);

  // F2, a change, then Esc: the edit stays and the page asks what to do with it.
  await press("ArrowRight");
  await press("g");
  await press("i");
  await expect("instance", "G I after reopening");
  await press("F2");
  await until(page, () => form.isVisible(), `${name}: F2 opens the form`);
  // From the block, the next group of the form is its first one (editing.md, item 66).
  await press("Alt+PageDown");
  assert.ok(await form.locator(".form-section").first().evaluate((group) => group.contains(document.activeElement)), `${name}: Alt+PgDn enters the form`);
  const field = form.locator('input[type="text"]:not([readonly])').first();
  await field.fill(`${await field.inputValue()} (e2e)`);
  await page.locator(".card-instance").first().focus();
  await press("Escape");
  await until(page, () => form.locator(".form-discard").isVisible(), `${name}: Esc asks before dropping an edit`);
  assert.match(await field.inputValue(), /\(e2e\)$/, `${name}: the typed value is still there`);
  assert.ok(await page.locator(".family-focus[open]").count(), `${name}: the family stayed open`);
  await page.locator(".form-discard [data-action=discard]").first().click();

  // Enter on an Item opens the grid on that Item's row.
  await page.goto(`${base}/equipe/acervo?q=caminho`);
  await page.locator("summary.family-row").first().focus();
  const keysAtRow = keys;
  await press("g");
  await press("x");
  const counted = keys;
  const pill = await expect("items", "G X from the family row");
  // Any column of a family in at most four keys from the listing (Pass 3, S-BLK-01).
  assert.ok(counted - keysAtRow <= 4, `${name}: ${counted - keysAtRow} keys from the row to an Item`);
  await press("Enter");
  const cell = await until(page, async () => {
    const found = await page.evaluate(() => {
      const active = document.activeElement;
      return active?.matches?.("elz-item-grid td[role=gridcell]") ? active.closest("tr")?.dataset.id : undefined;
    });
    return found;
  }, `${name}: Enter on an Item opens the grid`);
  assert.equal(`item ${cell}`, pill.node, `${name}: the grid opens on that Item's row`);

  // N: a new family, and Esc closes it while nothing is typed.
  await page.goto(`${base}/equipe/acervo?q=caminho`);
  await page.locator("summary.family-row").first().focus();
  await press("n");
  await until(page, () => page.locator(".record-form").first().isVisible(), `${name}: N opens a new family`);
  await page.locator("summary.family-row").first().focus();
  await press("Escape");
  await until(page, async () => (await page.locator(".record-form:visible").count()) === 0, `${name}: Esc closes the new family`);

  await context.close();
  return keys;
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      const keys = await check(name, browser, base);
      console.log(`${name}: every block reached by keyboard and every listed key works (${keys} keys)`);
    } finally {
      await browser.close();
    }
  }
} finally {
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
