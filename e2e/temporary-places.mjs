// SPDX-License-Identifier: GPL-3.0-or-later
// Items taken to another place for some days (docs/specs/catalog/temporary-places.md, items 8
// to 12): from the grid of a record to the form, the three Items taken to an exhibition, one of
// them given another last day, all of them ended, and each put back by its barcode or its
// button, by keyboard alone, with the focus where the work goes on.
//
// Usage: node temporary-places.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node temporary-places.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-places-password";
const TAKE = "/equipe/acervo/exemplares/levar";
const BACK = "/equipe/acervo/exemplares/guardar";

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

/** One branch with two locations, and three Items of a fictional book. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-places-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  // Imported, so that it is in the index.
  writeFileSync(join(dir, "record.mrc"), marcRecord(1, "Fictional author", "Fictional novel"));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Stacks'), (2, 1, 'Exhibition room');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Books');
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

/** The places begin on an earlier day, as if the exhibition had opened then. */
function opened(dir, days) {
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.prepare("UPDATE item_temporary_places SET first_day = date(first_day, ?)").run(`-${days} days`);
  db.close();
}

async function walk(name, browser, { base, dir }) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  const said = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
  const refused = (text) => page.getByRole("alert").filter({ hasText: text }).waitFor();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  // The hub of the catalog leads to both pages.
  await page.goto(`${base}/equipe/modulo/catalogo`);
  await page.locator(`.hub-links a[href="${BACK}"]`).waitFor();
  await page.locator(`.hub-links a[href="${TAKE}"]`).focus();
  await enter(base + TAKE);
  assert.equal((await focused(page)).name, "codigos", `${name}: the form starts at the barcodes`);

  // From the record, the barcodes of its Items are there already.
  await page.goto(`${base}/equipe/acervo/instancia/1/exemplares`);
  await page.locator(`a[href="${TAKE}?instancia=1"]`).focus();
  await enter(`${base}${TAKE}?instancia=1`);
  const barcodes = page.getByLabel("Barcodes, one per line");
  assert.equal(await barcodes.inputValue(), "900701\n900702\n900703");
  await page.keyboard.press("Control+End");
  await page.keyboard.type("\n999999");
  await page.getByLabel("Where to").selectOption({ label: "Exhibition room" });
  await page.getByLabel("Reason").focus();
  await page.keyboard.type("October exhibition");
  await page.keyboard.press("Enter");
  // The one that no Item has stays in the form, to be corrected; the others were taken.
  await said("3 items taken.");
  await page.getByText("No item has this barcode. Check it and read it again.").waitFor();
  assert.equal(await barcodes.inputValue(), "999999");
  await page.getByText("3 items", { exact: true }).waitFor();
  assert.equal(await page.locator("tbody tr").count(), 3);
  const wide = () => page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  await page.setViewportSize({ width: 390, height: 800 });
  assert.ok((await wide()) <= 0, `${name}: the list fits a phone`);
  await page.setViewportSize({ width: 1100, height: 700 });

  // The grid and the portal say the place of today, and only the grid says why.
  await page.goto(`${base}/equipe/acervo/instancia/1/exemplares`);
  await page.getByText(/900701.*Exhibition room.*October exhibition/).waitFor();
  await page.goto(`${base}/record/1`);
  await page.getByText("Exhibition room").first().waitFor();
  assert.equal(await page.getByText("October exhibition").count(), 0);

  // Nothing chosen says what to do; one chosen asks before it changes.
  await page.goto(base + TAKE);
  const until = page.getByRole("button", { name: "Change the last day" });
  await until.focus();
  await page.keyboard.press("Enter");
  await refused("No item was chosen.");
  await page.getByRole("checkbox", { name: "Choose: 900702" }).focus();
  await page.keyboard.press("Space");
  await page.getByLabel("New last day").fill("2099-12-31");
  await until.focus();
  await page.keyboard.press("Enter");
  await page.getByText(/Change the last day of .*1 item.* to .*2099-12-31/).waitFor();
  assert.equal((await focused(page)).text, "Change the last day", `${name}: ready to confirm`);
  await page.keyboard.press("Enter");
  await said("The last day of 1 item changed.");
  await page.locator("tbody tr").filter({ hasText: "900702" }).getByText(/2099-12-31/).waitFor();

  // The end: each one is carried back.
  opened(dir, 2);
  await page.goto(base + TAKE);
  for (const box of await page.locator('tbody input[type="checkbox"]').all()) {
    await box.focus();
    await page.keyboard.press("Space");
  }
  await page.getByRole("button", { name: "End: back to their own place" }).focus();
  await page.keyboard.press("Enter");
  await page.getByText(/End the temporary place of .*3 items/).waitFor();
  await page.keyboard.press("Enter");
  await said("The temporary place of 3 items ended.");
  await page.getByRole("link", { name: "Items back from elsewhere" }).first().focus();
  await enter(base + BACK);
  await page.getByText("3 items to put back").waitFor();
  assert.equal((await focused(page)).name, "codigo", `${name}: ready for the first one`);
  await page.keyboard.type("900701");
  await page.keyboard.press("Enter");
  await said(/900701.* is back in its own place/);
  await page.getByText("2 items to put back").waitFor();
  const at = await focused(page);
  assert.deepEqual([at.name, at.value], ["codigo", ""], `${name}: empty and ready`);
  await page.keyboard.type("900701");
  await page.keyboard.press("Enter");
  await refused(/900701.* has nothing to put back/);
  assert.equal((await focused(page)).name, "codigo", `${name}: refused, ready again`);
  for (const [barcode, left] of [["900702", "1 item to put back"], ["900703", "No item to put back here."]]) {
    await page.getByRole("button", { name: `Put back: ${barcode}` }).focus();
    await page.keyboard.press("Enter");
    await page.getByText(left).waitFor();
  }
  await page.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(name, browser, { base, dir });
    console.log(`${name}: ${TAKE} passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
