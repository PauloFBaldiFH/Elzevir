// SPDX-License-Identifier: GPL-3.0-or-later
// A form of the staff interface leaves once (docs/specs/interface/interaction-patterns.md, 1.10,
// item 6; docs/specs/acquisitions/orders.md, item 29). While its answer is on its way a double
// click sends nothing more, and a form that says something else by then goes. It can be sent again
// after the network failed, after a file came, on Esc and when the page comes back; what the form
// of a gift, of a budget copied and of a restriction writes stays one even then.
//
// Usage: node double-send.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node double-send.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-double-password";
const VENDOR = "/equipe/aquisicao/fornecedores/novo";
const GIFT = "/equipe/aquisicao/doacoes/nova";
const COPY = "/equipe/aquisicao/orcamentos/1/copiar";
const RESTRICT = "/equipe/leitores/1/restricoes";
const INVENTORY = "/equipe/acervo/inventario";

/** One branch, one patron and one budget, all fictional. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-double-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Reader', 12);
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
      VALUES (1, '900001', 'Reader', 'Fictional', 1, 1, '2026-01-01', '2099-12-31');
    INSERT INTO budgets (id, description, first_day, last_day, active, locked)
      VALUES (1, 'Books 2027', '2027-01-01', '2027-12-31', 1, 0);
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

async function walk(name, browser, base, dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const count = (sql) => Object.values(db.prepare(sql).get())[0];
  const page = await browser.newPage({ viewport: { width: 1100, height: 800 }, acceptDownloads: true });
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  // What the form sends waits here, as in a slow network.
  let sent = [];
  let answer = "slow";
  await page.route((url) => url.origin === base, async (route) => {
    const request = route.request();
    if (request.method() !== "POST") return route.continue();
    sent.push(request.postData() ?? "");
    if (answer === "lost") return route.abort("connectionreset");
    await new Promise((done) => setTimeout(done, 400));
    await route.continue().catch(() => {});
  });
  const open = async (address) => {
    sent = [];
    answer = "slow";
    await page.goto(base + address);
  };

  // Presses the button, and again a moment later, by the page itself: Playwright would wait for
  // the answer of the first.
  const twice = (button, typed = null) => button.evaluate((pressed, text) => {
    const field = pressed.closest("form").elements.namedItem("name");
    pressed.click();
    return new Promise((done) => setTimeout(() => {
      const busy = pressed.getAttribute("aria-busy");
      if (text) field.value = text;
      pressed.click();
      done(busy);
    }, 120));
  }, typed);

  // Where a second sending takes the place of the first, Firefox tells the first as a failed
  // navigation, which `waitForURL` would throw: only where the page ends up is asked here.
  const left = async () => {
    for (const end = Date.now() + 30_000; new URL(page.url()).pathname === VENDOR;) {
      assert.ok(Date.now() < end, `${name}: the form was not answered`);
      await new Promise((done) => setTimeout(done, 50));
    }
    await page.waitForLoadState().catch(() => {});
  };

  // A double click on Save: one vendor.
  const vendors = () => count("SELECT count(*) FROM vendors");
  let before = vendors();
  await open(VENDOR);
  await page.locator("main [name=name]").first().fill(`Fictional shop ${name}`);
  const save = page.locator("main form.vendor-form button[type=submit]").first();
  assert.equal(await twice(save), "true", `${name}: the button says it is busy`);
  await page.waitForURL((url) => url.pathname !== VENDOR);
  assert.equal(sent.length, 1, `${name}: a double click leaves once`);
  assert.equal(vendors(), before + 1, `${name}: one vendor`);

  // Something else typed while the first is on its way is another operation.
  await open(VENDOR);
  await page.locator("main [name=name]").first().fill(`First of ${name}`);
  await twice(save, `Second of ${name}`);
  await left();
  assert.equal(sent.length, 2, `${name}: another content goes`);

  // The network fails, and the person opens the form again: it can be sent.
  before = vendors();
  await open(VENDOR);
  await page.locator("main [name=name]").first().fill(`Lost of ${name}`);
  answer = "lost";
  await save.evaluate((pressed) => { setTimeout(() => pressed.click()); });
  await page.waitForFunction(() => !document.querySelector("form.vendor-form")).catch(() => {});
  assert.equal(sent.length, 1, `${name}: it was lost on the way`);
  answer = "slow";
  await page.goto(base + VENDOR);
  await page.locator("main [name=name]").first().fill(`Lost of ${name}`);
  await save.click();
  await page.waitForURL((url) => url.pathname !== VENDOR);
  assert.equal(vendors(), before + 1, `${name}: sent again after the network failed`);

  // Gone back to after it was saved, the form goes as any other.
  await page.goBack();
  await page.waitForURL((url) => url.pathname === VENDOR);
  await page.locator("main [name=name]").first().fill(`Back to ${name}`);
  await save.click();
  await page.waitForURL((url) => url.pathname !== VENDOR);
  assert.equal(vendors(), before + 2, `${name}: sent again after going back`);

  // Esc stops what is on its way, and the same form goes again.
  await open(VENDOR);
  await page.locator("main [name=name]").first().fill(`Stopped of ${name}`);
  await save.evaluate((pressed) => {
    pressed.click();
    return new Promise((done) => setTimeout(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      pressed.click();
      done();
    }, 120));
  });
  await left();
  assert.equal(sent.length, 2, `${name}: Esc lets it be sent again`);

  // The answer is a file, twice in a row with nothing changed: the page stayed, and is free.
  await open(INVENTORY);
  await page.fill("#inventory-barcodes", "900701");
  for (const time of ["first", "second"]) {
    const file = page.waitForEvent("download");
    await page.locator("main button[name=as]").click({ noWaitAfter: true });
    await (await file).path();
    assert.equal(sent.length, time === "first" ? 1 : 2, `${name}: the ${time} file`);
  }

  // The page sent, gone back to and sent again: the server knows the sending.
  const again = async (address, press, sql, said) => {
    await open(address);
    const fill = said ? () => page.fill("#restriction-reason", said) : async () => {};
    await fill();
    const stored = count(sql);
    const body = await page.evaluate((selector) => {
      const form = document.querySelector(selector).closest("form");
      return { action: form.action, body: new URLSearchParams(new FormData(form)).toString() };
    }, press);
    for (const time of [1, 2]) {
      const response = await page.request.post(body.action, {
        data: body.body,
        headers: { "Content-Type": "application/x-www-form-urlencoded", Origin: base },
        maxRedirects: 0,
      });
      assert.equal(response.status(), 303, `${name}: ${address}, sending ${time}`);
    }
    assert.equal(count(sql), stored + 1, `${name}: ${address} sent twice writes once`);
  };
  await again(GIFT, "form.gift-form button", "SELECT count(*) FROM gift_entries");
  await again(COPY, "main form[action$=copiar] button", "SELECT count(*) FROM budgets");
  await again(RESTRICT, "#restriction-reason", "SELECT count(*) FROM patron_restrictions", "A fictional reason");
  db.close();
  await page.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await walk(name, browser, base, dir);
      console.log(`ok ${name}`);
    } finally {
      await browser.close();
    }
  }
} finally {
  const gone = once(server, "exit");
  server.kill();
  await gone;
  rmSync(dir, { recursive: true, force: true });
}
