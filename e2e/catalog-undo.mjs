// SPDX-License-Identifier: GPL-3.0-or-later
// Undoing the last change in the catalog (docs/specs/catalog/undo.md, items 24 to 28;
// evolution roadmap item W3-03): a renamed authority goes back while the form of an Instance
// of another family is open with something typed, and what was typed is still there and can be
// saved; Ctrl+Z undoes and redoes, and stays the browser's own inside a field; the item grid's
// save goes back; a change somebody else made since is refused with who and when; and the
// History of a block leads to the page that undoes, by keyboard. A merge of authorities is
// undone from the list where it was made and from the History (authority-merge.md, item 61).
// A Work goes out of its Hub by its button and into another one by M and the arrows, both by
// keyboard, and Ctrl+Z brings back the Hub that went with it (moving.md, items 38 to 42).
//
// Usage: node catalog-undo.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node catalog-undo.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const author = "Andrade, Lucia Ferraz";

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

/** Two fictional records by the same author, each with an Item. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-undo-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const record = (id, title) =>
    marcRecord([
      ["001", id],
      ["100", "1 \x1fa" + author + "\x1feauthor"],
      ["245", `10\x1fa${title}`],
    ]);
  writeFileSync(join(dir, "records.mrc"), Buffer.concat([record("e2eundo1", "Caderno do rio"), record("e2eundo2", "Caderno do mar")]));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
    SELECT id, '00030' || id, 1, 1, 1 FROM instances;
  `);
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
    const value = await found();
    if (value) return value;
    assert.ok(Date.now() < deadline, `timed out waiting for ${what} at ${page.url()}`);
    await page.waitForTimeout(25);
  }
}

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("PRAGMA busy_timeout = 5000");
  const heading = () => db.prepare("SELECT heading FROM agents").get().heading;
  const titles = () => db.prepare("SELECT title FROM instances ORDER BY title").all().map((row) => row.title);
  const notice = page.locator(".undo-notice");
  const said = notice.locator(".undo-said");
  const says = (text) => until(page, async () => (await said.textContent()).includes(text), `${name}: the notice "${text}"`);
  // By the title of its row: a block may name the Works of other families.
  const family = (title) => page.locator("li.family", { has: page.locator(".row-title", { hasText: title }) });
  const list = () => page.goto(`${base}/equipe/acervo?q=Caderno`);
  /** Opens a family from its row, by keyboard; the page closes the other, with its form. */
  const open = async (title) => {
    const details = family(title).locator("details.family-focus");
    if (await details.evaluate((element) => element.open)) return;
    await details.locator("summary.family-row").focus();
    await page.keyboard.press("Enter");
    await until(page, () => details.evaluate((element) => element.open), `${name}: the family ${title} open`);
  };
  /** Opens the form of a block by keyboard and types over its first field. */
  const type = async (title, card, field, text) => {
    await open(title);
    const block = family(title).locator(card).first();
    await block.focus();
    await page.keyboard.press("e");
    const input = block.locator(`.record-form .form-field[data-error="${field}"] :is(input, textarea)`).first();
    await input.waitFor();
    await input.fill(text);
    return input;
  };

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // The author is renamed by mistake, and it is noticed while the Instance of another family is
  // being edited: the notice is still there.
  await list();
  const wrong = await type("Caderno do rio", ".card-auth", "heading", "Andrada, Lucia");
  await wrong.press("Control+Enter");
  await says("Saved.");
  assert.equal(heading(), "Andrada, Lucia", `${name}: renamed`);
  const typed = await type("Caderno do mar", ".card-instance", "title", "Caderno do mar aberto");
  const version = () => typed.evaluate((element) => element.closest(".record-form").dataset.version);
  const before = await version();
  await notice.getByRole("button", { name: "Undo" }).click();
  await says("The authority is as it was before that change");
  // The notice speaks only once the block being edited took the version its save needs.
  assert.notEqual(await version(), before, `${name}: once it is said, the block being edited can be saved`);
  assert.equal(heading(), author, `${name}: the heading went back`);
  assert.equal(await family("Caderno do rio").locator(".card-auth .field-value").first().textContent(), author, `${name}: shown in the block`);
  // What was typed is still there, and is saved as if nothing had happened.
  assert.equal(await typed.inputValue(), "Caderno do mar aberto", `${name}: what was typed is kept`);
  await typed.press("Control+Enter");
  await says("Saved.");
  assert.ok(titles().includes("Caderno do mar aberto"), `${name}: and saved: ${titles()}`);

  // Ctrl+Z inside a field is the browser's; on a block it undoes, and again it redoes.
  await typed.focus();
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(300);
  assert.ok(titles().includes("Caderno do mar aberto"), `${name}: Ctrl+Z in a field undoes no save`);
  await list();
  // The notice of the save before this one came back with the page and says "Saved." too, so
  // the new one is told by its address: Ctrl+Z before the answer would undo the older save.
  const earlier = await notice.getAttribute("data-address");
  const input = await type("Caderno do mar", ".card-instance", "title", "Caderno do lago");
  await input.press("Control+Enter");
  await until(page, async () => ![null, "", earlier].includes(await notice.getAttribute("data-address")), `${name}: the notice of the new save`);
  await says("Saved.");
  for (const [title, answer] of [["Caderno do mar aberto", "Undone. 1 block"], ["Caderno do lago", "Undone. 1 block"]]) {
    // The Instance changes its title; the family keeps the Work's.
    await open("Caderno do mar");
    await family("Caderno do mar").locator("details[open] .card-instance").first().focus();
    // What the notice says in the page that is about to be read again.
    await page.evaluate(() => {
      const said = document.querySelector(".undo-said");
      const heard = [];
      new MutationObserver(() => heard.push(said.textContent)).observe(said, { childList: true, characterData: true, subtree: true });
      window.addEventListener("pagehide", () => sessionStorage.setItem("e2e.heard", JSON.stringify([...heard, said.textContent])));
    });
    await Promise.all([page.waitForEvent("load"), page.keyboard.press("Control+z")]);
    await says(answer);
    const heard = await page.evaluate(() => sessionStorage.getItem("e2e.heard"));
    assert.ok(heard && !heard.includes("Undone"), `${name}: said only in the page read again: ${heard}`);
    assert.ok(titles().includes(title), `${name}: Ctrl+Z gives ${title}: ${titles()}`);
  }

  // The item grid: the barcode of an Item, saved and undone.
  await list();
  await open("Caderno do rio");
  await page.locator('.family-focus[open] button[data-action="edit-items"]:visible').first().click();
  await until(page, () => page.evaluate(() => Boolean(document.activeElement?.matches("elz-item-grid td[role=gridcell]"))), `${name}: the grid's first cell`);
  const codes = () => db.prepare("SELECT group_concat(barcode, ' ') AS codes FROM (SELECT barcode FROM items ORDER BY id)").get().codes;
  const all = codes();
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    const column = grid.columns.findIndex((each) => each.name === "barcode");
    grid.place(grid.cells(grid.querySelector("tbody").rows[0])[column]);
  });
  await page.keyboard.press("F2");
  await page.keyboard.press("Control+a");
  await page.keyboard.type("000999");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+Enter");
  await until(page, async () => codes().includes("000999"), `${name}: the grid saved`);
  await says("Saved.");
  // Undoing with nothing typed reads the page again: the next address waits for that.
  await Promise.all([page.waitForEvent("load"), notice.getByRole("button", { name: "Undo" }).click()]);
  await until(page, async () => codes() === all, `${name}: the barcodes back: ${codes()}`);
  await says("Undone. 1 block");

  // Somebody else renames the author after: the reason, with who and when, and no change.
  await list();
  const again = await type("Caderno do rio", ".card-auth", "heading", "Andrada, Lucia");
  await again.press("Control+Enter");
  await says("Saved.");
  const other = await context.newPage();
  await other.goto(page.url());
  const answer = await other.evaluate(async () => {
    const card = document.querySelector('.card-auth[data-block^="autoridade-"]');
    const box = document.createElement("div");
    box.innerHTML = await (await fetch(card.dataset.fields, { headers: { Accept: "text/html" } })).text();
    const form = box.querySelector(".record-form");
    const sent = await fetch(form.dataset.endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": document.querySelector(".catalog").dataset.csrf },
      body: JSON.stringify({ version: Number(form.dataset.version), changes: [{ Heading: "Andrade, L. F." }] }),
    });
    return sent.status;
  });
  assert.equal(answer, 200, `${name}: the other window saved`);
  await other.close();
  await notice.getByRole("button", { name: "Undo" }).click();
  await says("Nothing was undone.");
  await says("stays as it is: admin changed it on");
  assert.equal(heading(), "Andrade, L. F.", `${name}: what the other one wrote stays`);

  // The History of the Instance leads to the page, where Enter undoes.
  await list();
  const last = await type("Caderno do mar", ".card-instance", "title", "Caderno do porto");
  await last.press("Control+Enter");
  await says("Saved.");
  const card = page.locator('details[open] .card-instance[data-fields-state="loaded"]').first();
  await card.locator(".history-toggle").first().focus();
  await page.keyboard.press("Enter");
  const link = card.locator(".history-undo");
  await link.waitFor();
  assert.equal(await link.count(), 1, `${name}: one change can be undone`);
  await link.focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/equipe\/acervo\/desfazer\/\d+$/);
  await page.getByText("Caderno do porto").first().waitFor();
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), "Undo", `${name}: the focus is on Undo`);
  await page.keyboard.press("Enter");
  await page.getByText("Undone. 1 block").waitFor();
  assert.ok(titles().includes("Caderno do lago"), `${name}: undone from the History: ${titles()}`);

  // The author written another way: merged from the list of likely duplicates, undone there,
  // merged again and undone from the History of the one that stayed (authority-merge.md, item 61).
  const by = () => db.prepare("SELECT agent_id AS id FROM contributions ORDER BY work_id").all().map((row) => row.id);
  db.exec(`
    INSERT INTO agents (id, kind, heading) SELECT 700, kind, upper(heading) FROM agents LIMIT 1;
    UPDATE contributions SET agent_id = 700 WHERE work_id = (SELECT max(id) FROM works);
    INSERT INTO works (id, title) VALUES (900, 'Caderno de campo');
    INSERT INTO contributions (work_id, position, agent_id, is_primary) SELECT 900, 0, min(id), 1 FROM agents;
  `);
  const apart = by();
  const kept = apart[0];
  const mergeThere = async () => {
    await page.goto(`${base}/equipe/acervo/autoridades/duplicadas`);
    await page.locator('.duplicate-member [data-action="merge-authority"]').focus();
    await page.keyboard.press("Enter");
    await page.locator("dialog[open] .move-confirm:not([disabled])").waitFor();
    await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
    assert.deepEqual(by(), [kept, kept, kept], `${name}: merged`);
    await says("Saved.");
  };
  await mergeThere();
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Control+z")]);
  await says("Merge undone.");
  assert.deepEqual(by(), apart, `${name}: each Work names who it did`);
  await mergeThere();
  await page.goto(`${base}/equipe/acervo/autoridade/${kept}/historico`);
  const unmerge = page.getByRole("link", { name: "Undo the merge of" });
  assert.equal(await unmerge.count(), 1, `${name}: the merge that stands, and not the one undone`);
  await unmerge.focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/\/desfazer\/\d+\/autoridade-700$/);
  await page.getByText("is an authority again, apart from").waitFor();
  await page.keyboard.press("Enter");
  await page.getByText("Merge undone.").waitFor();
  assert.deepEqual(by(), apart, `${name}: undone from the History`);
  await moves(name, page, base, db);
  db.close();
  await context.close();
}

/** The Work "Caderno do rio" leaves its Hub, which goes with it, comes back, and goes to another. */
async function moves(name, page, base, db) {
  db.exec(`
    INSERT INTO hubs (id, title, sort_key, title_key) VALUES (71, 'Cadernos', 'cadernos', 'cadernos'), (72, 'Marinhas', 'marinhas', 'marinhas');
    UPDATE works SET hub_id = 71 WHERE id = (SELECT min(id) FROM works);
    UPDATE works SET hub_id = 72 WHERE id = 900;
    INSERT INTO instances (work_id, title) VALUES (900, 'Caderno de campo');
  `);
  const work = db.prepare("SELECT min(id) AS id FROM works").get().id;
  const hub = () => db.prepare("SELECT hub_id AS id FROM works WHERE id = ?").get(work).id;
  const hubs = () => db.prepare("SELECT count(*) AS n FROM hubs").get().n;
  const dialog = page.locator("dialog.move-dialog[open]");
  const card = page.locator(`.card-work[data-node="w${work}"]:visible`);
  const focused = () => page.evaluate(() => document.activeElement?.textContent.trim());
  const open = async (head) => {
    await page.goto(`${base}/equipe/acervo`);
    const details = page.locator("details.family-focus", { has: page.locator(`.card-work[data-node="w${head}"]`) });
    if (!(await details.evaluate((element) => element.open))) {
      await details.locator("summary.family-row").focus();
      await page.keyboard.press("Enter");
    }
    await page.locator(`.card-work[data-node="w${head}"]:visible`).waitFor();
  };

  await open(work);
  await card.locator('[data-action="move-work"]').focus();
  await page.keyboard.press("Enter");
  await dialog.locator("[name=para]").waitFor();
  assert.equal(await page.evaluate(() => document.activeElement?.id), "move-query", `${name}: the dialog opens on its field`);
  await dialog.locator('[data-choose="bf:Hub/none"]').focus();
  await page.keyboard.press("Enter");
  // It is the last Work of the Hub: "Move" waits for what becomes of it.
  const goes = dialog.locator('[name=emptied][value="Remove"]');
  await goes.waitFor();
  assert.ok(await dialog.locator(".move-confirm").isDisabled(), `${name}: the question comes first`);
  await goes.focus();
  await page.keyboard.press("Space");
  await dialog.locator(".move-confirm:not([disabled])").focus();
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  assert.deepEqual([hub(), hubs()], [null, 1], `${name}: out of the Hub, which went to the bin`);
  await card.waitFor();
  await card.focus();
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Control+z")]);
  await page.locator(".undo-said", { hasText: "Undone. 1 block" }).waitFor();
  assert.deepEqual([hub(), hubs()], [71, 2], `${name}: Ctrl+Z brings the Hub back with the Work`);

  // The words of another Work find its Hub; it is chosen from the list, by keyboard.
  await open(work);
  await card.locator('[data-action="move-work"]').click();
  await dialog.locator("[name=para]").fill("rio");
  await page.keyboard.press("Enter");
  await dialog.locator(".move-problem", { hasText: "are in no other Hub" }).waitFor();
  await dialog.locator("[name=para]").fill("bf:Hub/72");
  await page.keyboard.press("Enter");
  await dialog.locator('form[data-to="72"]').or(dialog.locator('[name=emptied][value="Keep"]')).first().waitFor();
  await dialog.locator('[name=emptied][value="Keep"]').focus();
  await page.keyboard.press("Space");
  await dialog.locator(".move-confirm:not([disabled])").focus();
  assert.equal(await focused(), "Move", `${name}: Move can be pressed`);
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  assert.deepEqual([hub(), hubs()], [72, 2], `${name}: in the other Hub, and the empty one stays`);

  // M and the arrows, with every family open: the Hub of another one receives the Work.
  db.exec("UPDATE works SET hub_id = 71 WHERE id = 900");
  await page.goto(`${base}/equipe/acervo`);
  await page.keyboard.press("Alt+z");
  const other = page.locator('.card-hub[data-node="h71"]:visible');
  await other.waitFor();
  await card.focus();
  await page.keyboard.press("m");
  await until(page, async () => {
    if (await other.evaluate((element) => element.classList.contains("drop-over"))) return true;
    await page.keyboard.press("ArrowDown");
    return false;
  }, `${name}: the arrows reach the Hub`);
  assert.match(await page.locator("#catalog-keys-status").textContent(), /^Move: /, `${name}: and it is a move`);
  await page.keyboard.press("Enter");
  await dialog.locator('form[data-to="71"]').waitFor();
  await page.keyboard.press("Escape");
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: a change is undone from the notice, by keyboard and from the History, and nothing typed is lost`);
  } finally {
    await browser.close();
    // The server writes its index as it stops; the folder goes after it exits.
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
