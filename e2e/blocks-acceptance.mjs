// SPDX-License-Identifier: GPL-3.0-or-later
// The acceptance script of the catalog in blocks (docs/specs/catalog/cord-list.md, section
// 5; evolution roadmap item W3-07), one journey from the search to the public catalog, by
// keyboard: go through the authorities, the Work, the Instance and the Items; read the
// relations of the Work and follow one; correct a name used in 19 Works while another
// record has an edit that was not sent; see the new form in the public catalog; and put the
// old form back. Along the way: every cord drawn is a line of the lists of both its blocks
// and every line about a block of the family is a cord drawn; what the form says it will
// change is what is changed; no patron is named; and the exported BIBFRAME is the same
// before and after.
//
// What the design also asks and other items deliver, each adding its steps here: undoing
// the correction instead of typing the old form (W3-03), and cataloguing in series (W3-10).
// The keys the help lists are proved one by one in catalog-block-keys.mjs.
//
// Usage: node blocks-acceptance.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node blocks-acceptance.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const NAME = "Andrade, Lucia Ferraz";
/** What the block says of the 19 Works before the correction. */
const IMPACT = /19 as author/;
const NEW_NAME = "Andrade, Lucia Ferraz, 1951-";
/** The author of the one Work that was not hers. */
const ONE_NAME = "Andrade, Lucia, 1880-1940";
const PATRON = { card: "E2E-4471", surname: "Sigilosa" };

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

/**
 * Fictional records: a Work with an author, an illustrator and two subjects, whose two
 * Items a patron has one of; and 18 more Works of the same author.
 */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-blocks-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const author = ["100", `1 \x1fa${NAME}\x1feauthor`];
  const records = [
    marcRecord([
      ["001", "e2eblocks0"],
      author,
      ["245", "10\x1faCaminho da memoria"],
      ["650", " 4\x1faNavegacao"],
      ["651", " 4\x1faPorto Velho"],
      ["700", "1 \x1faGusmao, Iris\x1feillustrator"],
    ]),
    marcRecord([["001", "e2eblocks1"], author, ["245", "10\x1faCaminho azul"]]),
  ];
  for (let number = 2; number <= 18; number += 1) {
    records.push(marcRecord([["001", `e2eblocks${number}`], author, ["245", `10\x1faDiario ${String(number).padStart(2, "0")}`]]));
  }
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(records));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Comunidade', 12);
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
      VALUES (1, '${PATRON.card}', '${PATRON.surname}', 'Ana', 1, 1, '2020-01-31', '2099-12-31');
  `);
  const item = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances WHERE title = 'Caminho da memoria'",
  );
  for (const barcode of ["000301", "000302"]) item.run(barcode);
  db.exec(`
    INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
      SELECT id, 1, 1, '2026-11-05T10:00:00-03:00[America/Sao_Paulo]', '2099-01-19T23:59:00-03:00[America/Sao_Paulo]', 0
      FROM items WHERE barcode = '000301';
  `);
  db.close();
  return dir;
}

/** The versions of every Work, read beside the running server. */
function versions(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  try {
    return new Map(db.prepare("SELECT id, row_version FROM works").all().map(({ id, row_version: version }) => [id, version]));
  } finally {
    db.close();
  }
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

/** The name of the block with the focus, or `undefined`. */
const focusedBlock = (page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    return active?.matches?.("[data-block]") ? active.dataset.block : undefined;
  });

/** The text of the line with the focus, or `undefined`. */
const focusedLine = (page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    return active?.matches?.("dialog[open] .cord-line, dialog[open] .cord-pages a") ? active.textContent.replace(/\s+/g, " ").trim() : undefined;
  });

async function check(name, browser, base, dir) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const press = async (...keys) => {
    for (const key of keys) await page.keyboard.press(key);
  };
  const dialog = page.locator("dialog.move-dialog");
  const onBlock = (kind, what) =>
    until(page, async () => {
      const block = await focusedBlock(page);
      return block?.startsWith(kind) ? block : undefined;
    }, `${name}: ${what}`);
  const exportOf = async (instance) => {
    const answer = await context.request.get(`${base}/equipe/acervo/instancia/${instance}/bibframe`);
    assert.equal(answer.status(), 200, `${name}: the BIBFRAME of ${instance}`);
    return answer.text();
  };
  const namesNoPatron = async (what) => {
    const html = await page.content();
    for (const own of Object.values(PATRON)) assert.ok(!html.includes(own), `${name}: ${what} names a patron`);
  };
  /** How many records the public catalog finds for `text`, once it says `count`. */
  const found = (text, count, what) =>
    until(page, async () => {
      const html = await (await context.request.get(`${base}/search?q=${encodeURIComponent(text)}`)).text();
      return new Set(html.match(/\/record\/\d+/g) ?? []).size === count;
    }, `${name}: ${what}`);

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  // 1. From the search to the Items, with the arrows alone.
  await page.goto(`${base}/equipe/acervo?q=caminho`);
  const rows = page.locator("summary.family-row");
  assert.equal(await rows.count(), 2, `${name}: both records are on the page`);
  const row = rows.filter({ hasText: "Caminho da memoria" });
  await row.focus();
  await press("ArrowRight");
  const authorities = [await onBlock("autoridade-", "→ goes into the first authority")];
  for (let step = 1; step < 4; step += 1) {
    await press("ArrowDown");
    const next = await until(page, async () => {
      const block = await focusedBlock(page);
      return authorities.includes(block) ? undefined : block;
    }, `${name}: ↓ to authority ${step + 1}`);
    authorities.push(next);
  }
  assert.deepEqual(authorities.map((block) => block.split("-")[0]), ["autoridade", "autoridade", "assunto", "assunto"], `${name}: the four authorities`);
  await press("ArrowUp");
  assert.equal(await onBlock("assunto-", "↑ goes back one"), authorities[2]);
  await press("ArrowRight");
  const work = await onBlock("obra-", "→ goes to the Work");
  await press("ArrowRight");
  const instance = await onBlock("instancia-", "→ goes to the Instance");
  await press("ArrowRight");
  await onBlock("exemplar-", "→ goes to the Items");
  await namesNoPatron("the open family");

  // 2. The relations of the Work, each with its role, and the second agent's block.
  await press("g", "w");
  await onBlock("obra-", "G W");
  await press("c");
  await until(page, () => focusedLine(page), `${name}: C opens the list`);
  assert.deepEqual(
    (await dialog.locator(".cord-line").allTextContents()).map((text) => text.replace(/\s+/g, " ").trim()),
    [
      `written by ${NAME} · main entry · author`,
      "contribution Gusmao, Iris · illustrator",
      "about Navegacao · topic",
      "about Porto Velho · place",
      "edition Caminho da memoria",
    ],
    `${name}: every relation with its role`,
  );
  await namesNoPatron("the list of relations");
  await press("ArrowDown", "Enter");
  assert.equal(await onBlock("autoridade-", "Enter on the second line"), authorities[1], `${name}: the second agent's block`);

  // The drawing and the lists say the same, block by block.
  const drawn = await page.evaluate(() => {
    const cards = [...document.querySelectorAll(".family-focus[open] [data-block]")];
    const block = new Map(cards.map((card) => [card.dataset.node, card.dataset.block]));
    return cards.flatMap((card) => (card.dataset.parent ?? "").split(" ").filter(Boolean).map((parent) => [block.get(parent), card.dataset.block]));
  });
  assert.equal(drawn.length, 7, `${name}: four authorities, one Instance and two Items: ${JSON.stringify(drawn)}`);
  const blocks = new Set(drawn.flat());
  for (const block of blocks) {
    const html = await (await context.request.get(`${base}/equipe/acervo/cordas/${block}`)).text();
    const listed = [...html.matchAll(/data-to="([^"]+)"/g)].map((match) => match[1]).filter((to) => blocks.has(to));
    const linked = drawn.filter((pair) => pair.includes(block)).map(([from, to]) => (from === block ? to : from));
    assert.deepEqual(listed.sort(), linked.sort(), `${name}: the drawing and the list of ${block}`);
    for (const own of Object.values(PATRON)) assert.ok(!html.includes(own), `${name}: the list of ${block} names a patron`);
  }

  // 4 (before 3, which the form of a name shows at once). An edit not sent in another record.
  const id = instance.split("-")[1];
  const before = await exportOf(id);
  await rows.filter({ hasText: "Caminho azul" }).focus();
  await press("ArrowRight");
  await press("g", "i");
  await onBlock("instancia-", "the Instance of the other record");
  await press("e");
  const pending = page.locator(".card-instance .record-form").first();
  await until(page, () => pending.isVisible(), `${name}: E opens the Instance's form`);
  const typed = pending.locator('input[type="text"]:not([readonly])').first();
  await typed.fill("Caminho azul, revisto");

  // 3 and 5. The name is corrected: the form says how much changes, and that is what does.
  const rename = async (from, to, what, forget = false) => {
    await row.focus();
    await press("ArrowRight");
    assert.equal(await onBlock("autoridade-", `${what}: the author`), authorities[0]);
    await press("F2");
    const card = page.locator(`.family-focus[open] [data-block="${authorities[0]}"]`);
    const field = card.locator(".record-form input[type=text]").first();
    await until(page, async () => (await field.inputValue()) === from, `${name}: ${what}: the form of the name`);
    assert.match(await card.locator(".form-reach").textContent(), /19 Works and 19 records/, `${name}: ${what}: how much changes`);
    assert.match(await card.locator(".authority-impact").textContent(), IMPACT, `${name}: ${what}: in which roles`);
    assert.match(await card.locator(".record-form button[type=submit]").textContent(), /Correct in 19 Works/, `${name}: ${what}: the button says the reach`);
    const known = versions(dir);
    await field.focus();
    await field.fill(to);
    if (forget) {
      await press("Tab");
      assert.equal(await page.evaluate(() => document.activeElement?.type), "checkbox", `${name}: ${what}: Tab reaches "Forget the old form"`);
      await press("Space");
    }
    await press("Control+Enter");
    await until(page, () => card.locator(".form-saved").isVisible(), `${name}: ${what}: saved`);
    const changed = [...versions(dir)].filter(([own, version]) => known.get(own) !== version);
    assert.equal(changed.length, 19, `${name}: ${what}: the form said 19 Works`);
    await press("Escape");
  };
  await rename(NAME, NEW_NAME, "the correction");
  await found("1951", 19, "the public catalog finds the new form");
  await found(NAME, 19, "the public catalog still finds them by the old form");
  assert.notEqual(await exportOf(id), before, `${name}: the exported record has the new form`);

  // 6. The old form is put back: the same record, and the edit not sent is still there.
  await rename(NEW_NAME, NAME, "the old form back", true);
  await found("1951", 0, "the public catalog no longer has the corrected form");
  await found(NAME, 19, "the public catalog has the old form in the 19 Works");
  assert.equal(await exportOf(id), before, `${name}: the exported BIBFRAME is the one from before`);
  assert.equal(await typed.inputValue(), "Caminho azul, revisto", `${name}: the edit not sent is still there`);
  // Closing the family that is open asks about that edit where it can be seen.
  await row.focus();
  await press("Enter");
  const question = pending.locator(".form-discard");
  await until(page, () => question.isVisible(), `${name}: the question is seen, in the family that has the edit`);
  await press("Enter");
  await until(page, async () => !(await question.isVisible()), `${name}: Keep editing, which has the focus`);
  await row.focus();
  await press("ArrowRight");
  await until(page, async () => !(await typed.isVisible()), `${name}: the family with the edit is closed again`);
  // The next key may come before the browser tells that a family opened: the last one asked
  // for stays open, and alone.
  const quick = await page.evaluate(async () => {
    const [asked, other] = ["Caminho azul", "Caminho da memoria"].map((title) => [...document.querySelectorAll("summary.family-row")].find((found) => found.textContent.includes(title)));
    const enter = (found) => found.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true, cancelable: true }));
    enter(asked);
    enter(other);
    await new Promise((done) => setTimeout(done, 300));
    return [asked, other].map((found) => found.closest(".family-focus").open);
  });
  assert.deepEqual(quick, [false, true], `${name}: two families asked for at once: the last one is open, alone`);
  // The record under it changed meanwhile, which saving says instead of writing over it.
  await rows.filter({ hasText: "Caminho azul" }).focus();
  await press("Enter");
  await until(page, () => typed.isVisible(), `${name}: the other record open again`);
  await typed.focus();
  await press("Control+Enter");
  await until(page, async () => /Someone else changed this record/.test(await pending.locator(".form-alert").textContent()), `${name}: the form says that the record changed`);
  assert.equal(await typed.inputValue(), "Caminho azul, revisto", `${name}: and keeps what was typed`);
  await namesNoPatron("the page at the end");

  // 7. The name was wrong in one Work only: that one goes to another author, and no other
  // Work changes. On a page of its own, since the edit above is still not sent.
  const other = await context.newPage();
  await other.goto(page.url());
  await other.locator(`.family-focus[open] [data-block="${authorities[0]}"]`).focus();
  await other.keyboard.press("F2");
  const block = other.locator(`.family-focus[open] [data-block="${authorities[0]}"]`);
  await block.locator(".record-form input[type=text]").first().fill(ONE_NAME);
  await block.locator('[data-action="name-in-work"]').focus();
  await other.keyboard.press("Enter");
  const one = other.locator("form.in-work-form");
  const own = one.locator("[name=heading]");
  await until(other, () => own.evaluate((input) => input === document.activeElement), `${name}: one Work: the name has the focus`);
  assert.equal(await own.inputValue(), ONE_NAME, `${name}: one Work: the name typed in the block`);
  const known = versions(dir);
  // The authority's own name is refused in words, and another one can be sent right after.
  await own.fill(NAME);
  await other.keyboard.press("Enter");
  await until(other, async () => /already the authority's name/.test(await one.locator("[role=alert]").textContent()), `${name}: one Work: the same name is refused`);
  await own.fill(ONE_NAME);
  await other.keyboard.press("Enter");
  await until(other, async () => (await one.count()) === 0, `${name}: one Work: corrected`);
  // The page is read again, and still offers to undo it (undo.md, item 24).
  await until(other, () => other.locator(".undo-notice [data-action=undo-save]").isVisible(), `${name}: one Work: offers Undo`);
  const moved = [...versions(dir)].filter(([record, version]) => known.get(record) !== version);
  assert.equal(moved.length, 1, `${name}: one Work: no other changes`);
  await found("1880", 1, "the public catalog finds the one Work by its author");
  await found(NAME, 18, "and the other 18 by theirs");

  await context.close();
  return work;
}

for (const name of browsers) {
  // A library of its own, since the journey writes.
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await check(name, browser, base, dir);
    console.log(`${name}: the journey through the blocks is done by keyboard, and what it changed is as it was`);
  } finally {
    await browser.close();
    const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
    server.kill();
    await exited;
    rmSync(dir, { recursive: true, force: true });
  }
}
