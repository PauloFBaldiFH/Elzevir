// SPDX-License-Identifier: GPL-3.0-or-later
// The servers records are copied from (docs/specs/catalog/copy-cataloging.md, items 6b to
// 8c; roadmap cards CC2-02 and CC2-03): the whole screen by keyboard from the Administration page, the
// focus after each change, the fields of the protocol chosen, a refusal and what was typed
// but not saved.
//
// Usage: node source-servers.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

import { searchServers } from "./source-search.mjs";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node source-servers.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-servers-password";
const PAGE = "/equipe/admin/servidores";

async function serve(dir) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies"], {
    // The servers of these checks are on this computer.
    env: { ...process.env, NO_PROXY: "127.0.0.1,localhost", no_proxy: "127.0.0.1,localhost" },
  });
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

// The focused element's words, and whether nothing covers it. The browser gives an
// `autofocus` its focus with the first frame, which on a busy machine comes after the load
// event: this waits for it, and fails when nothing takes the focus.
async function focus(page) {
  await page.waitForFunction(() => document.activeElement && document.activeElement !== document.body);
  return page.evaluate(() => {
    const at = document.activeElement;
    const { top, left } = at.getBoundingClientRect();
    const over = document.elementFromPoint(left + 5, top + 5);
    return { text: at.getAttribute("aria-label") ?? at.textContent.trim(), name: at.getAttribute("name"), seen: at === over || at.contains(over) };
  });
}

const rows = (page) => page.locator(".servers-table tbody th").allTextContents();

// Presses Enter on `control`, as somebody who came to it by Tab.
async function press(page, control) {
  await control.focus();
  await Promise.all([page.waitForNavigation(), page.keyboard.press("Enter")]);
}

async function add(page, name, change = async () => {}) {
  await press(page, page.locator("a.vendors-add"));
  await page.locator('[name="nome"]').focus();
  await page.keyboard.type(name);
  await page.locator('[name="host"]').focus();
  await page.keyboard.type("z.example.org");
  await page.locator('[name="bases"]').focus();
  await page.keyboard.type("books");
  await change();
  await Promise.all([page.waitForNavigation(), page.keyboard.press("Enter")]);
}

async function walk(browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const asked = [];
  page.on("dialog", async (dialog) => {
    asked.push(dialog.type());
    await dialog.accept();
  });
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  await page.goto(`${base}/equipe/admin`);
  await press(page, page.locator(`main a[href="${PAGE}"], #content a[href="${PAGE}"]`).first());
  assert.equal(new URL(page.url()).pathname, PAGE);

  // Only the fields of the protocol and of the kind of records chosen are shown.
  await press(page, page.locator("a.vendors-add"));
  const shown = (name) => page.locator(`[name="${name}"]`).isVisible();
  assert.deepEqual([await shown("host"), await shown("url")], [true, false]);
  // The attributes are folded, open by keyboard, and show the usual ones of each field.
  assert.equal(await shown("atributos"), false);
  await page.locator(".server-attributes summary").focus();
  await page.keyboard.press("Enter");
  assert.deepEqual([await shown("atributos"), await shown("atributos_isbn"), await shown("atributos_name")], [true, true, false]);
  assert.equal(await page.locator('[name="atributos_isbn"]').getAttribute("placeholder"), "1=7 5=1");
  await page.locator('[name="protocolo"]:checked').focus();
  await page.keyboard.press("ArrowDown");
  assert.deepEqual([await shown("host"), await shown("url")], [false, true]);
  assert.deepEqual([await shown("grupo"), await shown("login"), await shown("senha")], [false, true, true]);
  assert.deepEqual([await shown("indice_isbn"), await shown("indice_name")], [true, false]);
  await page.locator('[name="tipo"]:checked').focus();
  await page.keyboard.press("ArrowDown");
  assert.deepEqual([await shown("indice_isbn"), await shown("indice_name")], [false, true]);
  // What was chosen and not saved is not lost in silence.
  await page.goto(base + PAGE);
  assert.deepEqual(asked, ["beforeunload"]);

  // Added by keyboard; the list comes back with the focus on the server's row.
  await add(page, "Alfa");
  await add(page, "Beta");
  await add(page, "Gama");
  assert.deepEqual(await rows(page), ["Alfa", "Beta", "Gama"]);
  let at = await focus(page);
  assert.equal(at.text, "Stop asking: Gama");
  assert.ok(at.seen, "no header over the focused button");

  // Two moves up in a row, without looking for the button again.
  await press(page, page.getByRole("button", { name: "Move up: Gama" }));
  assert.equal((await focus(page)).text, "Move up: Gama");
  await press(page, page.locator(":focus"));
  assert.deepEqual(await rows(page), ["Gama", "Alfa", "Beta"]);
  assert.equal((await focus(page)).text, "Move down: Gama");

  // A row that leaves the view leaves the focus on what was done.
  await press(page, page.getByRole("button", { name: "Hide: Gama" }));
  assert.deepEqual(await rows(page), ["Alfa", "Beta"]);
  assert.match((await focus(page)).text, /^“Gama” is hidden/);
  await press(page, page.getByRole("link", { name: "Show the hidden one" }));
  assert.deepEqual(await rows(page), ["Gama"]);
  await press(page, page.locator(".servers-filters a").first());
  assert.deepEqual(await rows(page), ["Alfa", "Beta"]);

  // A refusal keeps the text and puts the focus on the field.
  await add(page, "Delta", async () => {
    await page.locator('[name="porta"]').focus();
    await page.keyboard.press("ControlOrMeta+A");
    await page.keyboard.type("99999");
  });
  await page.waitForSelector("#server-refused");
  at = await focus(page);
  assert.equal(at.name, "porta");
  assert.ok(at.seen, "no header over the field to correct");
  assert.equal(await page.inputValue('[name="nome"]'), "Delta");
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("2100");
  await Promise.all([page.waitForNavigation(), page.keyboard.press("Enter")]);
  assert.deepEqual(await rows(page), ["Alfa", "Beta", "Delta"]);

  // Deleting asks for a second step, by keyboard too.
  await press(page, page.getByRole("link", { name: "Delta" }));
  await page.locator(".vendor-remove summary").focus();
  await page.keyboard.press("Enter");
  await press(page, page.locator(".vendor-remove button.danger"));
  assert.deepEqual(await rows(page), ["Alfa", "Beta"]);
  assert.match((await focus(page)).text, /^“Delta” deleted/);
  assert.equal(asked.length, 1, "nothing saved was asked about");

  // A list goes out and comes back by keyboard: the focus goes to what the file brings,
  // and then to what entered.
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("link", { name: "Export for a spreadsheet (CSV)" }).press("Enter"),
  ]);
  const exported = readFileSync(await download.path(), "utf8");
  const [columns, ...lines] = exported.split("\r\n");
  const alfa = lines.find((line) => line.startsWith("Alfa,"));
  await press(page, page.getByRole("link", { name: "Import a list" }));
  assert.equal((await focus(page)).name, "arquivo");
  await page.setInputFiles('[name="arquivo"]', {
    name: "servers.csv",
    mimeType: "text/csv",
    buffer: Buffer.from([columns, alfa, alfa.replace("Alfa", "Zeta").replace("210", "211")].join("\r\n")),
  });
  await press(page, page.getByRole("button", { name: "Read the file" }));
  at = await focus(page);
  assert.match(at.text, /^2 servers in the file: 1 new, 1 left out as repeated/);
  assert.ok(at.seen, "no header over the summary");
  await page.getByRole("checkbox", { name: "Import “Zeta”" }).focus();
  await page.keyboard.press("Space");
  await press(page, page.getByRole("button", { name: "Import the ones ticked" }));
  assert.match((await focus(page)).text, /^Nothing entered, because no new server is ticked/);
  await press(page, page.getByRole("button", { name: "Import the ones ticked" }));
  assert.match((await focus(page)).text, /^1 server entered/);
  assert.deepEqual(await rows(page), ["Zeta"]);
  await page.goto(base + PAGE);
  await press(page, page.getByRole("button", { name: "Hide: Zeta" }));
  assert.deepEqual(await rows(page), ["Alfa", "Beta"]);

  // Enter in the word of the test runs the test and saves nothing; the focus goes to what
  // it found, and what was typed stays. Nothing listens on port 1 of this computer.
  await press(page, page.getByRole("link", { name: "Alfa" }));
  await page.locator('[name="rede"]').focus();
  await page.keyboard.press("Space");
  for (const [field, text] of [["host", "127.0.0.1"], ["porta", "1"], ["senha", "not a real one"], ["palavra", "river"]]) {
    await page.locator(`[name="${field}"]`).focus();
    await page.keyboard.press("ControlOrMeta+A");
    await page.keyboard.type(text);
  }
  await Promise.all([page.waitForNavigation(), page.keyboard.press("Enter")]);
  at = await focus(page);
  assert.match(at.text, /^The test stopped at “Connect”/);
  assert.ok(at.seen, "no header over the result of the test");
  assert.equal(await page.inputValue('[name="host"]'), "127.0.0.1");
  assert.equal(await page.inputValue('[name="palavra"]'), "river");
  assert.ok(await page.isChecked('[name="rede"]'), "the exception typed stays");
  // The password never comes back, and the page asks to type it again.
  assert.equal(await page.inputValue('[name="senha"]'), "");
  assert.ok(await page.getByText("Type it once more before saving.").isVisible());
  await page.goto(base + PAGE);
  assert.equal(asked.length, 2, "what was tested and not saved is asked about");
  assert.equal(await page.getByRole("button", { name: "Test: Alfa" }).count(), 1);
  assert.match(await page.locator(".servers-table").textContent(), /z\.example\.org:210/);

  // Whoever catalogs chooses, inside the search, which servers it asks. The box ticked after
  // a search answers that same search, the others keep their answers, and the focus stays.
  // Both servers are on port 1 of this computer, where nothing listens.
  for (const id of [1, 2]) {
    await page.goto(`${base}${PAGE}/${id}`);
    await page.fill('[name="host"]', "127.0.0.1");
    await page.check('[name="rede"]');
    await page.fill('[name="porta"]', "1");
    await press(page, page.locator('.server-form button[type="submit"]').first());
  }
  await press(page, page.getByRole("button", { name: "Stop asking: Beta" }));
  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').first().focus();
  await page.keyboard.press("Enter");
  await page.locator('[data-action="draft-open"]').focus();
  await page.keyboard.press("Enter");
  await page.keyboard.type("9780000000002");
  await page.keyboard.press("Enter");
  const answers = () => page.locator(".draft-station .draft-source").allTextContents()
    .then((texts) => texts.map((text) => text.trim().replace(/\s+/g, " ")));
  await page.waitForFunction(() => document.querySelector(".draft-station .draft-source .draft-answer")?.textContent.includes("No response"));
  assert.match((await answers()).join(), /^Alfa [^,]*no response[^,]*$/i);
  await page.evaluate(() => { document.querySelector(".draft-station .draft-source .draft-answer").dataset.before = "yes"; });
  await page.locator(".draft-choice summary").focus();
  await page.keyboard.press("Enter");
  await page.locator('.draft-choice [data-server="2"]').focus();
  await page.keyboard.press("Space");
  await page.waitForFunction(() => {
    const all = [...document.querySelectorAll(".draft-station .draft-source .draft-answer")];
    return all.length === 2 && all[1].textContent.includes("No response");
  });
  assert.equal(await page.locator(".draft-station .draft-source .draft-answer[data-before]").count(), 1, "the first answer stays");
  assert.equal(await page.evaluate(() => document.activeElement.dataset.server), "2");
  assert.equal((await page.locator(".draft-choice summary").textContent()).trim(), "Servers asked: 2 of 2");
  await page.locator('[data-action="draft-choice-reset"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelectorAll(".draft-station .draft-source").length === 1);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/station.png` });

  // On a telephone the page does not scroll sideways.
  await page.setViewportSize({ width: 390, height: 800 });
  for (const path of [PAGE, `${PAGE}/1`]) {
    await page.goto(base + path);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    assert.ok(wide <= 0, `${path} is ${wide} px wider than the screen`);
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/phone${path.length}.png`, fullPage: true });
  }
  if (process.env.SHOTS) {
    await page.setViewportSize({ width: 1280, height: 800 });
    for (const path of [PAGE, `${PAGE}/1`, `${PAGE}/novo`]) {
      await page.goto(base + path);
      await page.screenshot({ path: `${process.env.SHOTS}/desk${path.length}.png`, fullPage: true });
    }
  }
  await page.close();
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-servers-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(browser, base);
    console.log(`${name}: the screen of servers of other catalogs passed`);
    await searchServers(binary, browser, serve, password);
    console.log(`${name}: one search of the servers and its stop passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
