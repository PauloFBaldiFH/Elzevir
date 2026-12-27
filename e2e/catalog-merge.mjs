// SPDX-License-Identifier: GPL-3.0-or-later
// Merging two Instances from the canvas and undoing it (docs/specs/catalog/record-merge.md,
// sections 8 and 9; evolution roadmap item W3-04): "Merge…" finds the other block by its barcode, shows the two
// side by side, and merges only after every choice is made; the focus starts on Cancel, so the
// `Enter` that opened the dialog never merges; swapping keeps the two and turns the direction;
// something changed since merges nothing and keeps the answers given. The notice offers to
// undo the merge, and `M` or a drop opens the same comparison with the other block chosen.
// The list of possible duplicates (section 11) opens it too, and keeps what was told apart.
//
// Usage: node catalog-merge.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node catalog-merge.mjs <elzevir binary> [browser ...]");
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

/** Two fictional records of one book, each with an Item and another publisher. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-merge-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--circulation", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const record = (id, title, publisher, note) =>
    marcRecord([
      ["001", id],
      ["020", "  \x1fa978-85-7326-000-7"],
      ["100", "1 \x1faAndrade, Lucia Ferraz\x1feauthor"],
      ["245", `10\x1fa${title}`],
      ["260", `  \x1fb${publisher}`],
      ["500", `  \x1fa${note}`],
    ]);
  const records = [record("e2emerge1", "Caderno do rio", "Editora Azul", "Inclui mapa"), record("e2emerge2", "Caderno do rio (repetido)", "Azul", "Capa dura")];
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(records));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO staff_permissions (staff_id, permission) SELECT id, 'merge_records' FROM staff_accounts;
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances WHERE title = ?",
  );
  item.run("000401", "Caderno do rio");
  item.run("000402", "Caderno do rio (repetido)");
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

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const dialog = page.locator("dialog.move-dialog");
  const confirm = dialog.locator(".move-confirm");
  const seen = (text, what) => dialog.getByText(text).first().waitFor({ timeout: 15000 }).catch(() => assert.fail(`${name}: ${what}: "${text}"`));
  const focused = () => page.evaluate(() => document.activeElement?.value);
  const decided = (part) => dialog.locator(`[name="decide-${part}"]:checked`);

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // "Merge…" on the repeated Instance, by keyboard; the other is found by its barcode.
  await page.goto(`${base}/equipe/acervo`);
  const row = page.locator("li.family", { hasText: "Caderno do rio (repetido)" });
  if (!(await row.locator("details.family-focus").evaluate((details) => details.open))) {
    await row.locator("summary.family-row").focus();
    await page.keyboard.press("Enter");
  }
  await row.locator('.card-instance [data-action="merge-record"]').first().focus();
  await page.keyboard.press("Enter");
  await seen("None chosen yet", "nothing is chosen");
  assert.equal(await page.evaluate(() => document.activeElement?.id), "move-query", `${name}: the focus is on the search`);
  await page.keyboard.type("000401");
  await page.keyboard.press("Enter");
  await seen("Choose what stays", "the choices");
  assert.equal(await focused(), "cancel", `${name}: the focus is on Cancel`);
  assert.equal(await dialog.evaluate((element) => element.scrollTop), 0, `${name}: the choices are in view`);
  assert.ok(await confirm.isDisabled(), `${name}: nothing is chosen beforehand`);
  await seen("Capa dura", "what the one that stays gains");

  // Swapped, the other one goes; swapped again, the first direction is back.
  await dialog.locator(".merge-swap").click();
  await dialog.locator(".move-records dt + dd", { hasText: "(repetido)" }).nth(0).waitFor();
  await dialog.locator(".merge-gains", { hasText: "Inclui mapa" }).waitFor();
  await dialog.locator(".merge-swap").click();
  await dialog.locator(".merge-gains", { hasText: "Capa dura" }).waitFor();

  // Everything from the one that stays, but its publisher; the Work left empty is a question
  // of its own, and the merge waits for it.
  await dialog.locator(".merge-all-kept").click();
  assert.equal(await decided("title").inputValue(), "kept", `${name}: the title of the one that stays`);
  assert.ok(await confirm.isDisabled(), `${name}: the question about the Work is still open`);
  await dialog.locator('[name="decide-publisher"][value="absorbed"]').check();
  await dialog.locator('[name=emptied][value="Work"]').check();
  assert.ok(await confirm.isEnabled(), `${name}: every answer is given`);

  // Someone else changes one of the two meanwhile: nothing is merged, the answers stay.
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("PRAGMA busy_timeout = 5000; UPDATE instances SET row_version = row_version + 1 WHERE title = 'Caderno do rio'");
  await confirm.click();
  await seen("Someone changed one of the two", "the notice of the change");
  assert.equal(await decided("publisher").inputValue(), "absorbed", `${name}: the answer given is kept`);
  assert.equal(db.prepare("SELECT count(*) AS n FROM instances").get().n, 2, `${name}: nothing was merged`);

  await dialog.locator('[name=emptied][value="Work"]').check();
  await confirm.click();
  await dialog.getByRole("heading", { name: "Merged", exact: true }).waitFor({ timeout: 15000 });
  assert.equal(await focused(), "close", `${name}: the focus is on Close`);
  assert.equal(await dialog.getByRole("link", { name: "Open the block that stayed" }).count(), 1, `${name}: the link to it`);
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  const left = db.prepare("SELECT title, publisher, (SELECT count(*) FROM items WHERE instance_id = instances.id) AS items, (SELECT count(*) FROM works) AS works FROM instances").all();
  assert.deepEqual(left.map((found) => ({ ...found })), [{ title: "Caderno do rio", publisher: "Azul", items: 2, works: 1 }], `${name}: one record with the two Items`);
  // The search follows a change a moment later.
  const listed = async (families) => {
    const until = Date.now() + 15000;
    do await page.goto(`${base}/equipe/acervo?q=caderno`);
    while ((await page.locator("li.family").count()) !== families && Date.now() < until);
    assert.equal(await page.locator("li.family").count(), families, `${name}: families in the listing`);
  };
  await listed(1);

  // The History of the one that stayed leads to the page that undoes it; "Undo" has the focus,
  // and the two are back as they were, each with its Item and its Work.
  const instances = () =>
    db.prepare("SELECT title, publisher, (SELECT count(*) FROM items WHERE instance_id = instances.id) AS items FROM instances ORDER BY title").all().map((found) => ({ ...found }));
  const apart = [
    { title: "Caderno do rio", publisher: "Editora Azul", items: 1 },
    { title: "Caderno do rio (repetido)", publisher: "Azul", items: 1 },
  ];
  const id = db.prepare("SELECT id FROM instances").get().id;
  await page.goto(`${base}/equipe/acervo/instancia/${id}/historico`);
  await page.locator('a[href^="/equipe/acervo/desfazer/"]').first().click();
  await page.getByText("comes back to the catalog").waitFor();
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), "Undo", `${name}: the focus is on Undo`);
  await page.keyboard.press("Enter");
  await page.getByText("Merge undone.").first().waitFor();
  assert.deepEqual(instances(), apart, `${name}: the two are apart again`);

  // In the full view the two families are on screen. M goes through the other Instances, then
  // the other Works, and says each time what the choice does; Esc leaves with nothing done.
  await listed(2);
  await page.keyboard.press("Alt+z");
  const card = (title, level) => page.locator("li.family", { has: page.locator(".row-title", { hasText: title }) }).locator(`.card-${level}`).first();
  const [first, repeated] = [/^\s*Caderno do rio\s*$/, "(repetido)"];
  await card(repeated, "instance").waitFor();
  await card(first, "instance").waitFor();
  const status = page.locator("#catalog-keys-status");
  const pointed = (block) => block.evaluate((element) => element === document.activeElement);
  await card(repeated, "instance").focus();
  await page.keyboard.press("m");
  assert.match(await status.textContent(), /^Merge:/, `${name}: M on an Instance merges first`);
  assert.ok(await pointed(card(first, "instance")), `${name}: into the other Instance`);
  await page.keyboard.press("ArrowDown");
  assert.match(await status.textContent(), /^Move:/, `${name}: then it moves`);
  assert.ok(await pointed(card(first, "work")), `${name}: under the other Work`);
  await page.keyboard.press("Escape");
  assert.ok(await status.isHidden(), `${name}: Esc ends the choice`);
  assert.ok(await pointed(card(repeated, "instance")), `${name}: with the focus back`);
  await page.keyboard.press("m");
  await page.keyboard.press("Enter");
  await seen("Choose what stays", "Enter opens the comparison with the other one chosen");
  assert.equal(await focused(), "cancel", `${name}: the focus is on Cancel again`);
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });

  // A Work dropped on the other one opens the same comparison, and a line says so on the way.
  // A taller window holds both, clear of the search bar that stays at the top: a page that
  // scrolls under the pointer starts no drag.
  await page.setViewportSize({ width: 1440, height: 1700 });
  await card(first, "work").evaluate((element) => element.scrollIntoView({ block: "center", behavior: "instant" }));
  await card(repeated, "work").locator(".entity-pill").hover();
  const from = await card(repeated, "work").locator(".entity-pill").boundingBox();
  const to = await card(first, "work").boundingBox();
  await page.mouse.down();
  await page.mouse.move(from.x + from.width / 2 + 12, from.y + from.height / 2, { steps: 4 });
  await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 8 });
  // Entering a block and moving over it are two events, one for each move.
  await page.mouse.move(to.x + to.width / 2 + 3, to.y + to.height / 2 + 1, { steps: 3 });
  await status.filter({ hasText: "Drop to merge" }).waitFor({ timeout: 15000 }).catch(() => assert.fail(`${name}: the line of the drop`));
  await page.mouse.up();
  await seen("Choose what stays", "the drop opens the comparison");
  assert.ok(await status.isHidden(), `${name}: the line goes with the drop`);
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  assert.deepEqual(instances(), apart, `${name}: nothing was written on the way`);

  // Merged by the keyboard alone, and undone from the notice with Ctrl+Z.
  await card(repeated, "instance").focus();
  await page.keyboard.press("m");
  await page.keyboard.press("Enter");
  await seen("Choose what stays", "the comparison");
  await dialog.locator(".merge-all-kept").click();
  await dialog.locator('[name=emptied][value="Work"]').check();
  await confirm.click();
  await dialog.getByRole("heading", { name: "Merged", exact: true }).waitFor({ timeout: 15000 });
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  assert.equal(instances().length, 1, `${name}: merged again`);
  const said = page.locator(".undo-notice .undo-said");
  await said.filter({ hasText: "Saved." }).waitFor();
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Control+z")]);
  await said.filter({ hasText: "Merge undone." }).waitFor();
  assert.deepEqual(instances(), apart, `${name}: Ctrl+Z undoes the merge`);

  // The same two in the list of possible duplicates: merged from there and undone, told
  // apart and listed again, by the keyboard.
  await page.goto(`${base}/equipe/acervo/duplicados`);
  const merging = page.locator('[data-action="merge-record"]');
  assert.equal(await merging.count(), 1, `${name}: only the second offers to merge into the first`);
  await merging.focus();
  await page.keyboard.press("Enter");
  await seen("Choose what stays", "the comparison, with the first one chosen");
  await dialog.locator(".merge-all-kept").click();
  await dialog.locator('[name=emptied][value="Work"]').check();
  await confirm.click();
  await dialog.getByRole("heading", { name: "Merged", exact: true }).waitFor({ timeout: 15000 });
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  await page.getByText("No two records share an ISBN or an ISSN.").waitFor();
  await said.filter({ hasText: "Saved." }).waitFor();
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Control+z")]);
  await said.filter({ hasText: "Merge undone." }).waitFor();
  assert.deepEqual(instances(), apart, `${name}: undone from the list`);
  await page.getByRole("button", { name: "Not the same" }).first().focus();
  await page.keyboard.press("Enter");
  await page.getByText("Marked. It is in").waitFor();
  assert.equal(await merging.count(), 0, `${name}: told apart, the two leave the list`);
  await page.getByRole("link", { name: "Marked as not the same" }).click();
  // The page gives the focus after it draws the button.
  const again = page.locator("button:focus", { hasText: "List again" });
  await again.waitFor({ timeout: 5000 }).catch(() => assert.fail(`${name}: the first pair has the focus`));
  await page.keyboard.press("Enter");
  await page.getByText("Taken back.").waitFor();
  await page.getByRole("link", { name: "To review" }).click();
  await merging.waitFor();
  db.close();
  await context.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: two Instances are compared, merged, never by accident, and undone`);
  } finally {
    await browser.close();
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
