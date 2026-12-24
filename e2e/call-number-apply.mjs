// SPDX-License-Identifier: GPL-3.0-or-later
// Applying a call number preview in the Items grid (docs/specs/catalog/call-number.md,
// section 17; roadmap CN-04b). A preview generated from one profile and author table
// section enters the draft only while both are unchanged; after an edit to the profile
// in another tab, Apply says so and leaves the cell as it was.
//
// Usage: node call-number-apply.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node call-number-apply.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

function marcRecord(id, title) {
  const fields = [
    ["001", `${id}\x1e`],
    ["082", "04\x1fa500\x1e"],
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

/** One record per browser, entered under its title, and an invented two-section table. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-call-apply-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  writeFileSync(join(dir, "records.mrc"), Buffer.concat([marcRecord("e2ecall1", "Synthetic call chromium"), marcRecord("e2ecall2", "Synthetic call firefox"), marcRecord("e2ecall3", "Synthetic shelf before"), marcRecord("e2ecall4", "Synthetic shelf after")]));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  writeFileSync(join(dir, "authors.txt"), "Sa 100\n@table kids\nSa 200\n");
  writeFileSync(join(dir, "elzevir.toml"), "[call_number]\nauthor_table = 'authors.txt'\n");
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.prepare("INSERT INTO branches (id, name) VALUES (1, 'Branch 1')").run();
  db.prepare("INSERT INTO circulation_policies (id, name) VALUES (1, 'Policy 1')").run();
  const profile = { scheme: "primary", table_name: "kids", shelf: "off", method: "table", mark: "none", edition: "later", copy: "later", layout: "{notation}", separator: " " };
  db.prepare("INSERT INTO call_number_profiles (name, profile, row_version) VALUES ('Kids', ?, 1)").run(JSON.stringify(profile));
  // A shelf for the neighbors: two saved books around the record that is catalogued.
  profile.shelf = "library";
  profile.layout = "{class};{notation}";
  profile.scheme = "ddc";
  db.prepare("INSERT INTO call_number_profiles (name, profile, row_version) VALUES ('Shelf', ?, 1)").run(JSON.stringify(profile));
  // A set of volumes: one for each row.
  profile.shelf = "off";
  profile.layout = "{class};v. {volume}";
  db.prepare("INSERT INTO call_number_profiles (name, profile, row_version) VALUES ('Set', ?, 1)").run(JSON.stringify(profile));
  for (const [title, number] of [["Synthetic shelf before", "100 AAA"], ["Synthetic shelf after", "900 ZZZ"]]) {
    db.prepare("INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, call_number) SELECT id, 1, 1, 1, ? FROM instances WHERE title = ?").run(number, title);
  }
  db.prepare("UPDATE items SET barcode = 'T1' WHERE call_number = '100 AAA'").run();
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

async function openGrid(context, base, title) {
  const page = await context.newPage();
  await page.goto(`${base}/equipe/acervo?q=${encodeURIComponent(`"${title}"`)}`);
  await page.evaluate(() => {
    const family = document.querySelector(".family-focus");
    if (family) family.open = true;
  });
  await page.locator('.family-focus[open] button[data-action="edit-items"]:visible').first().click();
  await until(page, () => page.evaluate(() => document.activeElement?.matches("elz-item-grid td[role=gridcell]")), "the grid's first cell");
  return page;
}

/** The saved separator of the Kids profile. */
function separator(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const row = db.prepare("SELECT profile FROM call_number_profiles WHERE name = 'Kids'").get();
  db.close();
  return JSON.parse(row.profile).separator;
}

/** The call number cell of draft row `index`. */
function callNumber(page, index) {
  return page.evaluate((index) => {
    const grid = document.querySelector("elz-item-grid");
    const call = grid.columns.findIndex((column) => column.name === "call_number");
    return grid.value(grid.cells(grid.querySelector("tbody").rows[index])[call]);
  }, index);
}

/** Put the focus back on the first row's call number, as a click on it would. */
async function focusCall(page) {
  await page.bringToFront();
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    const call = grid.columns.findIndex((column) => column.name === "call_number");
    grid.place(grid.cells(grid.querySelector("tbody").rows[0])[call]);
  });
}

/** Generate on the active row and wait for the preview's Apply button. */
async function generate(page) {
  await page.keyboard.press("Alt+g");
  const apply = page.locator('.call-result:not([hidden]) button[data-grid="apply-number"]');
  await until(page, () => apply.isVisible(), "the preview");
  return apply;
}

/** The parts of a layout as rows (section 36): opening changes nothing, the keyboard moves a
 * part, and the written layout follows. Nothing is saved. */
async function buildLayout(context, base, name) {
  const page = await context.newPage();
  await page.goto(`${base}/equipe/admin/catalogo`);
  await page.locator("#call-profiles summary", { hasText: "Set" }).click();
  const form = page.locator("form.call-profile").filter({ has: page.locator('input[name="name"][value="Set"]') });
  const layout = form.locator('input[name="layout"]');
  const order = () => form.locator(".call-builder li").evaluateAll((rows) => rows.filter((row) => row.querySelector("[type=checkbox]").checked).map((row) => row.dataset.part));
  assert.equal(await layout.inputValue(), "{class};v. {volume}", `${name}: opening keeps the layout`);
  assert.deepEqual(await order(), ["class", "volume"], `${name}: the parts in order`);

  await form.getByRole("button", { name: "Move up: Volume" }).focus();
  await page.keyboard.press("Enter");
  assert.equal(await layout.inputValue(), "v. {volume};{class}", `${name}: the volume moved up`);
  // The first row cannot go up, so the focus goes to the button that still works.
  assert.equal(await page.evaluate(() => document.activeElement.getAttribute("aria-label")), "Move down: Volume");
  await until(page, async () => (await form.locator(":scope > output").textContent()).includes("v. 3 005.1"), `${name}: the examples of the new order`);

  await form.getByRole("checkbox", { name: "Copy number" }).check();
  assert.equal(await page.evaluate(() => document.activeElement.closest("li")?.dataset.part), "copy", `${name}: the focus stays on the part marked`);
  await form.getByRole("textbox", { name: "Text before: Copy number" }).fill("ex. ");
  assert.equal(await layout.inputValue(), "v. {volume};{class};ex. {copy}", `${name}: a part added`);
  await form.getByRole("textbox", { name: "Text after: Copy number" }).fill(";");
  assert.equal(await layout.inputValue(), "v. {volume};{class};ex. {copy}", `${name}: a semicolon is refused`);
  assert.equal(await form.evaluate((form) => form.checkValidity()), false, `${name}: and the form does not go`);
  await form.getByRole("textbox", { name: "Text after: Copy number" }).fill("");

  // A part marked later goes where shelves usually have it, before the copy.
  await form.getByRole("checkbox", { name: "Year of publication" }).check();
  assert.equal(await layout.inputValue(), "v. {volume};{class};{year};ex. {copy}", `${name}: the usual place`);
  await form.getByRole("checkbox", { name: "Year of publication" }).uncheck();
  assert.equal(await layout.inputValue(), "v. {volume};{class};ex. {copy}", `${name}: a part left out`);

  // The written layout is read back, and a mistake in it is said.
  await layout.fill("{class};{nothing}");
  await until(page, () => form.locator(".call-builder [role=alert]").isVisible(), `${name}: the unread layout`);
  await layout.fill("R {inventory};{class}");
  assert.equal(await form.locator(".call-builder [role=alert]").isVisible(), false);
  assert.deepEqual(await order(), ["inventory", "class"], `${name}: the written parts`);

  // A ready profile fills the form of a new one (section 37).
  await page.goto(`${base}/equipe/admin/catalogo`);
  await page.locator("#call-new > summary").click();
  await page.locator("#call-new").getByRole("link", { name: /^School/ }).click();
  await page.waitForURL(/modelo=school/);
  const fresh = page.locator("#call-new");
  for (const [width, height] of [[390, 900], [1280, 900]]) {
    await page.setViewportSize({ width, height });
    const clear = await fresh.evaluate((form) => {
      form.scrollIntoView();
      return form.getBoundingClientRect().top >= document.querySelector(".staff-bar").getBoundingClientRect().bottom;
    });
    assert.ok(clear, `${name}: the bar does not cover the chosen form at ${width}`);
  }
  assert.equal(await fresh.locator('input[name="layout"]').inputValue(), "{class};{notation};v. {volume};ex. {copy}", `${name}: the ready layout`);
  assert.equal(await fresh.locator('select[name="method"]').inputValue(), "letters");
  assert.ok(await fresh.getByRole("checkbox", { name: "Volume" }).isChecked(), `${name}: its parts are marked`);

  // The profile in the form is tried with a book, by its barcode and Enter (section 38).
  const trial = fresh.locator(".call-trial");
  const barcode = trial.getByRole("textbox", { name: "Barcode of a book" });
  const told = trial.locator("output");
  await barcode.fill("T1");
  await barcode.press("Enter");
  await told.filter({ hasText: "On the book today: 100 AAA" }).waitFor();
  const proposed = async () => /With this profile: (.*)/.exec(await told.textContent())[1];
  const letters = await proposed();
  assert.match(letters, / [A-Z]{3}$/, `${name}: the number of the book`);
  assert.match(await told.textContent(), /does not have it: volume, copy number/);
  assert.match(page.url(), /modelo=school/, `${name}: a reader's Enter does not save`);
  assert.equal(await barcode.inputValue(), "", `${name}: the field is ready for the next book`);
  assert.ok(await barcode.evaluate((field) => field === document.activeElement), `${name}: and keeps the focus`);
  // The library's label is drawn with that number, and its lines are said (section 39).
  const label = trial.getByRole("img", { name: `Lines of the label: ${letters.replaceAll(" ", " | ")}` });
  await label.waitFor();
  const drawn = await label.locator("svg").boundingBox();
  assert.ok(drawn.width > 100 && drawn.height > 40, `${name}: the label is drawn`);
  // A change of the profile shows the new number of the same book.
  await fresh.getByRole("checkbox", { name: "Author notation" }).uncheck();
  await page.waitForFunction((old) => !document.querySelector("#call-new .call-trial output").textContent.includes(old), `${letters}\n`);
  assert.equal(await proposed(), letters.replace(/ [A-Z]{3}$/, ""), `${name}: the number without the notation`);
  assert.equal(await trial.locator(".number-label [role=img]").getAttribute("aria-label"), `Lines of the label: ${(await proposed()).replaceAll(" ", " | ")}`);
  await barcode.fill("T9");
  await barcode.press("Enter");
  await told.filter({ hasText: "No book has the barcode “T9”" }).waitFor();
  assert.ok(await trial.locator(".number-label").isHidden(), `${name}: no label without a book`);
  await page.close();
}

async function run(name, browser, base, dir) {
  const title = `Synthetic call ${name}`;
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 1440, height: 900 } });
  const login = await context.newPage();
  await login.goto(`${base}/equipe/login`);
  await login.fill("#login", "admin");
  await login.fill("#password", password);
  await login.click("form.login button[type=submit]");
  await login.waitForURL(`${base}/equipe`);
  const page = await openGrid(context, base, title);
  await page.keyboard.type(name === "chromium" ? "000701" : "000801", { delay: 2 });
  await page.keyboard.press("Enter");
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    grid.place(grid.cells(grid.querySelector("tbody").rows[0])[0]);
  });

  // Nothing changed since the preview: Apply fills the draft cell.
  // An entry without a usable letter is refused with the text at issue and a way out.
  const tools = page.locator(".call-tools");
  await tools.locator(".call-adjust summary").click();
  await tools.locator(".call-source").selectOption("local");
  await tools.locator(".call-local").fill("1984");
  await tools.locator('button[data-grid="generate"]').click();
  const refusal = page.locator(".item-grid .grid-alert");
  await until(page, async () => /“1984” does not start with a letter/.test(await refusal.textContent()), `${name}: the refused entry`);
  assert.match(await refusal.textContent(), /Enter a local heading/, `${name}: the refusal says what to do`);
  assert.equal(await callNumber(page, 0), "", `${name}: a refusal leaves the cell as it was`);
  await tools.locator(".call-source").selectOption("");
  await focusCall(page);

  await generate(page);
  const said = await page.locator(".call-result output").textContent();
  assert.match(said, /Entry: the title, because the Work has no main entry\./, `${name}: the preview says why`);
  assert.doesNotMatch(said, /The title used/, `${name}: the Instance's title is the plain case`);

  // Asked for once, the preferred title is used and the preview names it.
  await tools.locator(".call-title").selectOption("preferred");
  await focusCall(page);
  await generate(page);
  const preferred = await page.locator(".call-result output").textContent();
  assert.ok(preferred.includes(`The title used is the Work's title, “${title}”, because the Work has no uniform title.`), `${name}: ${preferred}`);

  // A title typed as it is read takes the place of the recorded one, for this preview only.
  await tools.locator(".call-title").selectOption("typed");
  await tools.locator(".call-title-text").fill("Sala um");
  await focusCall(page);
  await generate(page);
  const typed = await page.locator(".call-result output").textContent();
  assert.ok(typed.includes("The title used is the one typed for this preview, “Sala um”."), `${name}: ${typed}`);
  await tools.locator(".call-title").selectOption("");
  assert.equal(await tools.locator(".call-title-text").isVisible(), false, `${name}: the field closes with the choice`);
  await focusCall(page);

  // The help explains the tools the focus is in, and closing it keeps the draft and the focus.
  await tools.locator(".call-title").focus();
  await page.keyboard.press("Alt+i");
  await page.locator("#staff-help").getByText("press Alt+G for the active row").waitFor();
  await page.keyboard.press("Escape");
  await page.locator("#staff-help").waitFor({ state: "hidden" });
  assert.ok(await tools.locator(".call-title").evaluate((field) => field === document.activeElement), `${name}: the focus is back on the tools`);

  // The letters of a translation can be typed for this preview; an empty field is refused.
  await tools.locator(".call-language").selectOption("typed");
  await focusCall(page);
  await page.keyboard.press("Alt+g");
  await page.locator(".grid-alert", { hasText: "Type one to four letters" }).waitFor();
  await tools.locator(".call-language-text").fill("En");
  await focusCall(page);
  await generate(page);
  const translated = await page.locator(".call-result output").textContent();
  assert.ok(translated.includes("S200.En") && translated.includes("The language letters En were typed"), `${name}: ${translated}`);
  await tools.locator(".call-language").selectOption("");
  assert.equal(await tools.locator(".call-language-text").isVisible(), false, `${name}: the letters close with the choice`);
  await focusCall(page);

  // A profile that compares the shelf shows the saved Items on each side of the number.
  assert.equal(await page.locator(".call-place").isVisible(), false, `${name}: no shelf when the comparison is off`);
  await tools.locator(".call-profile-name").selectOption("Shelf");
  await focusCall(page);
  await generate(page);
  assert.deepEqual(
    await page.locator(".call-place li").allTextContents(),
    ["100 AAA · Synthetic shelf before", "500 S200 · This number", "900 ZZZ · Synthetic shelf after"],
    `${name}: the neighbors in shelf order`,
  );
  assert.equal(await page.locator('.call-place li[aria-current="true"]').textContent(), "500 S200 · This number");

  // Another book gets the same number: a free one is offered, and only the choice applies.
  {
    const db = new DatabaseSync(join(dir, "elzevir.db"));
    db.prepare("UPDATE items SET call_number = '500 S200' WHERE call_number = '100 AAA'").run();
    db.close();
  }
  await focusCall(page);
  const use = await generate(page);
  const ways = page.locator(".call-alternatives label");
  assert.deepEqual(
    await ways.allTextContents(),
    [" 500 S200 · Keep the shared number", " 500 S2005 · One more digit in the author number"],
    `${name}: the ways out of a shared number`,
  );
  await ways.nth(1).click();
  // Someone else saves the chosen number first: nothing is applied, and the reason is said.
  const give = (from, to) => {
    const db = new DatabaseSync(join(dir, "elzevir.db"));
    db.prepare("UPDATE items SET call_number = ? WHERE call_number = ?").run(to, from);
    db.close();
  };
  give("900 ZZZ", "500 S2005");
  await use.click();
  const taken = page.locator(".item-grid .grid-alert");
  await until(page, async () => /Another book got the number 500 S2005/.test(await taken.textContent()), `${name}: the number taken meanwhile`);
  assert.equal(await callNumber(page, 0), "", `${name}: the draft cell stays empty`);
  give("500 S2005", "900 ZZZ");
  await focusCall(page);
  await generate(page);
  // The label shows the number chosen, and a new row has one too (section 40).
  const label = page.locator(".call-result .number-label [role=img]");
  assert.equal(await label.getAttribute("aria-label"), "Lines of the label: 500 | S200", `${name}: the label of the shared number`);
  assert.ok((await label.locator("svg").boundingBox()).width > 100, `${name}: the label is drawn`);
  await ways.nth(1).click();
  assert.equal(await label.getAttribute("aria-label"), "Lines of the label: 500 | S2005", `${name}: the label of the chosen number`);
  assert.equal(await page.locator('.call-place li[aria-current="true"]').textContent(), "500 S2005 · This number");
  await use.click();
  await until(page, async () => (await callNumber(page, 0)) === "500 S2005", `${name}: the chosen number`);
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    const call = grid.columns.findIndex((column) => column.name === "call_number");
    grid.setValue(grid.cells(grid.querySelector("tbody").rows[0])[call], "");
  });
  {
    const db = new DatabaseSync(join(dir, "elzevir.db"));
    db.prepare("UPDATE items SET call_number = '100 AAA' WHERE call_number = '500 S200'").run();
    db.close();
  }
  await tools.locator(".call-profile-name").selectOption("Kids");
  await focusCall(page);

  await (await generate(page)).click();
  await until(page, async () => (await callNumber(page, 0)) === "S200", `${name}: the applied number`);

  // The profile changes in another tab while a second preview is open.
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    const call = grid.columns.findIndex((column) => column.name === "call_number");
    grid.setValue(grid.cells(grid.querySelector("tbody").rows[0])[call], "");
  });
  await focusCall(page);
  const apply = await generate(page);
  const settings = await context.newPage();
  await settings.goto(`${base}/equipe/admin/catalogo`);
  await settings.locator("#call-profiles summary", { hasText: "Kids" }).click();
  const form = settings.locator("form.call-profile").filter({ has: settings.locator('input[name="name"][value="Kids"]') });
  // Each browser saves a separator the profile does not have yet, so the edit is real.
  const edited = name === "chromium" ? "/" : "-";
  await form.locator('input[name="separator"]').fill(edited);
  await form.locator('button[name="action"][value="save"]').click();
  // The save is a form post and redirect; wait until the writer has committed it.
  await until(settings, async () => separator(dir) === edited, `${name}: the edited profile saved`);
  await page.bringToFront();
  await apply.click();
  const alert = page.locator(".item-grid .grid-alert");
  await until(page, () => alert.isVisible(), `${name}: the refusal`);
  assert.match(await alert.textContent(), /changed after this preview\. Nothing was applied/, `${name}: the refusal says why`);
  assert.equal(await callNumber(page, 0), "", `${name}: the draft cell kept its value`);

  // A fresh preview of the edited profile applies again.
  await focusCall(page);
  await (await generate(page)).click();
  await until(page, async () => (await callNumber(page, 0)) === "S200", `${name}: the fresh preview applied`);

  // The rows of a set take one volume each, counted from the first; a range is refused.
  // The grid's own blank row at the end is not one of them.
  const rows = page.locator("elz-item-grid tbody tr");
  const before = await rows.count();
  await page.locator(".grid-add-count").fill("2");
  await page.locator('button[data-grid="add"]').click();
  await until(page, async () => (await rows.count()) === before + 2, `${name}: the rows of the set`);
  await page.evaluate(() => {
    const grid = document.querySelector("elz-item-grid");
    const call = grid.columns.findIndex((column) => column.name === "call_number");
    for (const row of [...grid.querySelector("tbody").rows].slice(1)) grid.setValue(grid.cells(row)[call], "");
  });
  await tools.locator(".call-profile-name").selectOption("Set");
  await tools.locator(".call-volume-each").check();
  await tools.locator(".call-volume").fill("1-3");
  await tools.locator('button[data-grid="generate-empty"]').click();
  await until(page, async () => /type the first one as a number/.test(await alert.textContent()), `${name}: the refused range`);
  await tools.locator(".call-volume").fill("I");
  await tools.locator('button[data-grid="generate-empty"]').click();
  await until(page, () => apply.isVisible(), `${name}: the volumes of the set`);
  await apply.click();
  await until(page, async () => (await callNumber(page, before + 1)) === "500 v. II", `${name}: the volumes applied`);
  assert.equal(await callNumber(page, before), "500 v. I", `${name}: the first volume`);
  assert.equal(await callNumber(page, 0), "S200", `${name}: a row with a number keeps it`);
  await buildLayout(context, base, name);
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await run(name, browser, base, dir);
      console.log(`${name}: a current preview applied with its shelf and the ways out of a shared number, a stale one was refused with its reason`);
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
