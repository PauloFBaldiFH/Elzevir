// SPDX-License-Identifier: GPL-3.0-or-later
// Books set aside for a course (docs/specs/circulation/course-reserves.md, items 11 to 23;
// evolution roadmap item W6-01): the module switched on, a course and its period added, three
// barcodes read one after the other without waiting for the page, the rule of one changed, and
// the period switched off, by keyboard alone, with the focus where the work goes on.
//
// Usage: node courses.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node courses.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-courses-password";
const PAGE = "/equipe/circulacao/cursos";

function marcRecord(number, author, title) {
  let directory = "";
  let body = "";
  for (const [tag, data] of [
    ["001", `e2e000${number}\x1e`],
    ["100", `1 \x1fa${author}\x1e`],
    ["245", `10\x1fa${title}\x1e`],
  ]) {
    const start = Buffer.byteLength(body);
    directory += tag + String(Buffer.byteLength(data)).padStart(4, "0") + String(start).padStart(5, "0");
    body += data;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  return `${String(total).padStart(5, "0")}nam a22${String(base).padStart(5, "0")} a 4500${directory}${body}\x1d`;
}

/** One branch with a reserve shelf, two policies, and three Items of a fictional book. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-courses-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  // Imported, so that the search of the portal finds it.
  writeFileSync(join(dir, "record.mrc"), marcRecord(1, "Fictional author", "Fictional novel"));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Stacks'), (2, 1, 'Reserve shelf');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Books'), (2, 'Two hours');
    INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id, sublocation_id)
      VALUES (1, 1, '900701', 1, 1, 1, 1), (2, 1, '900702', 1, 1, 1, 1), (3, 1, '900703', 1, 1, 1, 1);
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
    server.on("exit", () => reject(new Error(`the server did not start:\n${output}`)));
  });
  return { server, base };
}

// The element in focus, once the page gave it.
const focused = async (page) => {
  await page.waitForFunction(() => document.activeElement !== document.body);
  return page.evaluate(() => {
    const { tagName, name, value, textContent } = document.activeElement;
    return { tag: tagName, name, value, text: textContent.trim() };
  });
};

/** The reading list of a period: from the Items to the list, and what readers see of it. */
async function list(name, page, base, { enter, said }) {
  const LIST = `${base}${PAGE}/ofertas/1/lista`;
  await page.goto(`${base}${PAGE}/ofertas/1/editar`);
  await page.getByRole("checkbox", { name: "Switched off" }).focus();
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Save", exact: true }).focus();
  await enter(`${base}${PAGE}/ofertas/1`);

  // The book of an Item goes to the list from its line; the next title is ready to be read.
  await page.getByRole("button", { name: "Add to the reading list: Fictional novel" }).first().focus();
  await enter((url) => url.href.startsWith(LIST));
  await said("Added to the reading list.");
  assert.equal((await focused(page)).name, "codigo", `${name}: ready for the next title`);
  // The same record by its barcode is there already, in any edition.
  await page.keyboard.type("900701");
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "is already in this reading list" }).waitFor();
  assert.equal((await focused(page)).name, "codigo", `${name}: refused, ready again`);
  await page.getByText("Add a title that is not in the catalog").focus();
  await page.keyboard.press("Enter");
  await page.getByLabel("Title, as the course writes it").focus();
  await page.keyboard.type("Fictional handbook, not bought yet");
  await page.getByRole("button", { name: "Add", exact: true }).last().focus();
  await page.keyboard.press("Enter");
  await said("Added to the reading list.");
  await page.getByRole("button", { name: /^Move up: Fictional handbook/ }).focus();
  await page.keyboard.press("Enter");
  await said("Moved.");
  assert.match(await page.locator("tbody tr").first().textContent(), /Fictional handbook/);

  // A reader with no account goes from the bar to the list, and to the book.
  const reader = await page.context().browser().newPage({ viewport: { width: 390, height: 800 } });
  await reader.goto(base);
  await reader.getByRole("link", { name: "Reading lists" }).focus();
  await reader.keyboard.press("Enter");
  await reader.waitForURL(`${base}/bibliografias`);
  await reader.getByLabel(/^Search by course/).fill("fictional teacher");
  await reader.keyboard.press("Enter");
  await reader.getByRole("link", { name: "Fictional reading" }).focus();
  await reader.keyboard.press("Enter");
  await reader.waitForURL(`${base}/bibliografias/1`);
  await reader.getByText("Not in the catalog. Ask the library about it.").waitFor();
  const wide = await reader.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  assert.equal(wide, false, `${name}: the list fits a phone`);
  await reader.getByRole("link", { name: "Fictional novel" }).focus();
  await reader.keyboard.press("Enter");
  await reader.waitForURL(/\/record\/1$/);
  await reader.getByRole("heading", { name: "In the reading list of" }).waitFor();
  await reader.close();
}

/** The end of a period: its Items carried back by their barcode, one after the other. */
async function putBack(name, page, base, { enter, said }) {
  await page.goto(base + PAGE);
  await page.getByRole("link", { name: "Items to put back" }).focus();
  await enter(`${base}${PAGE}/devolver`);
  await page.getByText("2 Items to put back").waitFor();
  assert.equal((await focused(page)).name, "codigo", `${name}: ready for the first one`);
  await page.keyboard.type("900701");
  await page.keyboard.press("Enter");
  await said(/It goes to: .*Stacks/);
  await page.getByText("1 Item to put back").waitFor();
  const at = await focused(page);
  assert.deepEqual([at.name, at.value], ["codigo", ""], `${name}: empty and ready`);
  // It is back, so there is nowhere to carry it to; this one keeps its own place.
  await page.keyboard.type("900702");
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: /900702.* has nowhere to go back to/ }).waitFor();
  assert.equal((await focused(page)).name, "codigo", `${name}: refused, ready again`);
  // The other one by the button of its line.
  await page.getByRole("button", { name: "Put back: 900703" }).focus();
  await page.keyboard.press("Enter");
  await page.getByText("Nothing to put back here.").waitFor();
}

/** The next period, from the page of this one, with the list and the Items. */
async function nextPeriod(name, page, base, { enter, said }) {
  await page.goto(`${base}${PAGE}/ofertas/1`);
  await page.getByRole("link", { name: "Copy to a new period" }).focus();
  await enter(`${base}${PAGE}/ofertas/1/copiar`);
  const at = await focused(page);
  assert.deepEqual([at.name, at.value], ["periodo", ""], `${name}: it asks for the term`);
  await page.keyboard.type("2100/1");
  await page.getByLabel("First day").fill("2100-01-01");
  assert.equal(await page.getByRole("checkbox", { name: /^The reading list/ }).isChecked(), true);
  await page.getByRole("button", { name: "Save", exact: true }).focus();
  await enter(`${base}${PAGE}/ofertas/2`);
  await said(/taken along: .*2.*Items: .*3/);
  await page.getByText("3 Items set aside").waitFor();
  await page.getByRole("link", { name: "Reading list", exact: true }).focus();
  await enter(`${base}${PAGE}/ofertas/2/lista`);
  await page.getByRole("link", { name: "Copies and students" }).focus();
  await enter(`${base}${PAGE}/ofertas/2/vagas`);
  await page.getByText("No copy and not online", { exact: true }).waitFor();
}

async function walk(name, browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  const said = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  assert.equal((await page.goto(base + PAGE)).status(), 404, `${name}: off, there is no page`);
  await page.goto(`${base}/equipe/admin/modulos?modulo=course_reserves`);
  await page.getByRole("button", { name: /^Switch on/ }).focus();
  await enter(/feito=course_reserves/);

  // From the hub: with no course yet, the page starts at the way to add one.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator(`.hub-links a[href="${PAGE}"]`).focus();
  await enter(base + PAGE);
  assert.equal((await focused(page)).text, "New course", `${name}: the first course`);
  await enter(`${base}${PAGE}/novo`);
  assert.equal((await focused(page)).name, "nome", `${name}: the course starts at the name`);
  await page.keyboard.type("Fictional reading");
  await enter(`${base}${PAGE}/1`);
  await said("Course added.");
  assert.equal((await focused(page)).text, "New period", `${name}: the period comes next`);
  await enter(`${base}${PAGE}/1/ofertas/nova`);
  assert.equal((await focused(page)).name, "periodo");
  await page.keyboard.type("2026/2");
  await page.getByLabel("First day").fill("2026-01-01");
  await page.getByLabel("Teachers").focus();
  await page.keyboard.type("Fictional teacher");
  await page.getByRole("button", { name: "Save", exact: true }).focus();
  await enter(`${base}${PAGE}/ofertas/1`);
  await said("Period added.");
  assert.equal((await focused(page)).name, "codigo", `${name}: ready for the first barcode`);

  // The rule is chosen once; the reader does not wait for the page between two barcodes. The
  // answer to the first is kept back until the others were read, so that they always come
  // before it: a browser on a busy machine may be between two pages at any other moment.
  await page.getByLabel("Circulation policy").selectOption("2");
  await page.getByLabel("Location").selectOption("2");
  await page.locator("#course-barcode").focus();
  let answer;
  const read = new Promise((resolve) => (answer = resolve));
  const period = `${base}${PAGE}/ofertas/1`;
  await page.route(period, async (route) => {
    await read;
    await route.continue();
  });
  for (const barcode of ["900701", "900702", "900703"]) {
    await page.keyboard.type(barcode);
    await page.keyboard.press("Enter");
  }
  answer();
  await said(/900703.* set aside for this period/);
  await page.getByText("3 Items set aside").waitFor();
  await page.unroute(period);
  const at = await focused(page);
  assert.deepEqual([at.name, at.value], ["codigo", ""], `${name}: empty and ready`);
  assert.equal(await page.getByLabel("Circulation policy").inputValue(), "2", `${name}: kept`);

  // A barcode of no Item says so, and the field is ready for the next one.
  await page.keyboard.type("999999");
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: /has the barcode .*999999/ }).waitFor();
  assert.equal((await focused(page)).name, "codigo");

  // The place of today shows in the catalog, and the grid says which course it is.
  await page.goto(`${base}/equipe/acervo/instancia/1/exemplares`);
  await page.getByText(/900701.*: .*Fictional reading/).waitFor();

  // One Item keeps its own place.
  await page.goto(`${base}${PAGE}/ofertas/1`);
  await page.getByRole("link", { name: "Change: 900702" }).focus();
  await enter(/exemplar=2$/);
  await page.getByLabel("Location").selectOption("");
  await page.getByRole("button", { name: "Save", exact: true }).focus();
  await page.keyboard.press("Enter");
  await said("Changed for this Item.");

  // Switched off by hand, each Item is what it was; the Items stay in the period.
  await page.getByRole("link", { name: "Change the period" }).focus();
  await enter(`${base}${PAGE}/ofertas/1/editar`);
  await page.getByRole("checkbox", { name: "Switched off" }).focus();
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Save", exact: true }).focus();
  await enter(`${base}${PAGE}/ofertas/1`);
  await said("Period saved.");
  await page.getByText("Switched off by hand").waitFor();
  await page.getByText("3 Items set aside").waitFor();
  await page.getByRole("link", { name: "History", exact: true }).focus();
  await enter(`${base}${PAGE}/ofertas/1/historico`);
  await page.getByText(/Period switched off by hand: .*2026\/2/).waitFor();
  await putBack(name, page, base, { enter, said });
  await list(name, page, base, { enter, said });
  await nextPeriod(name, page, base, { enter, said });
  await page.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(name, browser, base);
    console.log(`${name}: ${PAGE} passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
