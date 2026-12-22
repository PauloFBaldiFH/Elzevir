// SPDX-License-Identifier: GPL-3.0-or-later
// The slip of a hold printed at once (docs/specs/circulation/holds.md, item 50a; evolution
// roadmap item W2-28). A library that chose it reads three Items of three holds in the
// header, one after another as a barcode reader does: the three slips are printed in that
// order, one at a time, the focus stays in the empty field, and each frame goes away. Then
// the check-in desk: the slip of its reading is printed once, and not again when the page is
// loaded again. The browser's own printing runs, with no printer behind it.
//
// Usage: node hold-slip-print.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node hold-slip-print.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium"];
const password = "synthetic-admin-password";
const CODES = ["000101", "000102", "000103", "000104"];

/** A library with four Items, each asked for by its own fictional patron. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-slip-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO circulation_rules (kind, value) VALUES ('reservesallowed', '5');
    UPDATE circulation_settings SET fill_holds_at_checkin = 1, print_slip_when_set_aside = 1;
    INSERT INTO works (id, title) VALUES (1, 'Obra de teste');
    INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Obra de teste');
  `);
  CODES.forEach((code, at) => {
    db.exec(`
      INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
        VALUES (${at + 1}, 1, '${code}', 1, 1, 1);
      INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
        VALUES (${at + 1}, '90000${at + 1}', 'Fictício', 'Leitor ${at + 1}', 1, 1, '2026-01-31', '2099-01-31');
      INSERT INTO holds (id, patron_id, instance_id, item_id, item_level, pickup_id, priority, placed_on, created_at)
        VALUES (${at + 1}, ${at + 1}, 1, ${at + 1}, 1, 1, ${at + 1}, '2026-12-01', '2026-12-01T10:00:00-03:00');
    `);
  });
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

/** Notes, in the page, the card number of each slip as the browser prints it. */
function watchPrinting() {
  const printed = JSON.parse(sessionStorage.getItem("printed") ?? "[]");
  document.addEventListener("load", (event) => {
    const frame = event.target;
    if (!(frame instanceof HTMLIFrameElement)) return;
    const card = frame.contentDocument.querySelector(".hold-slip-patron")?.textContent.match(/90000\d/)?.[0];
    frame.contentWindow.addEventListener("afterprint", () => {
      printed.push(card ?? "no slip");
      sessionStorage.setItem("printed", JSON.stringify(printed));
    });
  }, true);
}

const printed = (page) => page.evaluate(() => JSON.parse(sessionStorage.getItem("printed") ?? "[]"));

async function until(page, wanted) {
  const deadline = Date.now() + 15000;
  while (JSON.stringify(await printed(page)) !== JSON.stringify(wanted)) {
    assert.ok(Date.now() < deadline, `printed ${JSON.stringify(await printed(page))}, not ${JSON.stringify(wanted)}`);
    await page.waitForTimeout(25);
  }
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    const page = await browser.newPage();
    await page.addInitScript(watchPrinting);
    await page.goto(`${base}/equipe/login`);
    await page.fill("[name=login]", "admin");
    await page.fill("[name=password]", password);
    await page.click("form.login button[type=submit]");
    await page.waitForSelector("#bar-query");
    await page.locator('.scope-btn:has(input[value="devolucao"])').click();
    await page.focus("#bar-query");
    for (const code of CODES.slice(0, 3)) {
      await page.keyboard.type(code, { delay: 2 });
      await page.keyboard.press("Enter");
    }
    await until(page, ["900001", "900002", "900003"]);
    assert.deepEqual(
      await page.evaluate(() => [document.activeElement?.id, document.activeElement?.value]),
      ["bar-query", ""],
      "the focus leaves the field",
    );

    await page.goto(`${base}/equipe/circulacao/devolucao`);
    await page.fill('main input[name="barcode"]', CODES[3]);
    await page.press('main input[name="barcode"]', "Enter");
    await until(page, ["900001", "900002", "900003", "900004"]);
    await page.reload();
    await page.waitForSelector("a[data-print-slip], main input[name=barcode]");
    await page.waitForTimeout(1000);
    assert.equal((await printed(page)).length, 4, "the page loaded again printed again");
    assert.equal(await page.locator("iframe").count(), 0, "a frame stays on the page");
    console.log(`${name}: three slips from the header in order, one from the desk, none on reload`);
  } finally {
    await browser.close();
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
