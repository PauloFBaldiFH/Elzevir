// SPDX-License-Identifier: GPL-3.0-or-later
// What a desk did without the server (docs/specs/circulation/offline.md, items 27 to 34;
// evolution roadmap item W6-02): the module switched on, a file sent and confirmed, and what
// waits corrected or closed, by keyboard alone, with the focus where the work goes on.
//
// Usage: node offline.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node offline.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-offline-password";
const PAGE = "/equipe/circulacao/offline";

// A fictional patron: no real person has this name and card number.
const CARD = "900301";

function marcRecord() {
  const fields = [
    ["001", "e2e0201\x1e"],
    ["245", "10\x1faSynthetic registration copy\x1e"],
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

/** One branch, one book with two Items, a patron, and a loan rule. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-offline-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--patrons", "--circulation"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  writeFileSync(join(dir, "record.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO circulation_rules (kind, value) VALUES ('issuelength', '14'), ('lengthunit', 'days'), ('maxissueqty', '5');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adulto', 12);
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
      VALUES (1, '${CARD}', 'Fictícia', 'Beatriz', 1, 1, '2026-01-02', '2099-12-31');
  `);
  const add = db.prepare(
    "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id) SELECT id, ?, 1, 1, 1 FROM instances LIMIT 1",
  );
  for (const barcode of ["000301", "000302"]) add.run(barcode);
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

async function walk(name, browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  // Off, its address answers what one that never existed answers.
  assert.equal((await page.goto(base + PAGE)).status(), 404, `${name}: off, there is no page`);
  await page.goto(`${base}/equipe/admin/modulos?modulo=offline`);
  await page.getByRole("button", { name: /^Switch on/ }).focus();
  await enter(/feito=offline/);

  // The page is reached from its hub, and starts at the file.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator(`.hub-links a[href="${PAGE}"]`).focus();
  await enter(base + PAGE);
  assert.equal((await focused(page)).name, "arquivo", `${name}: the page starts at the file`);
  const day = new Date(Date.now() - 2 * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
  const sheet = [
    "Date and time,Operation,Card number,Barcode or amount",
    `${day} 10:00:00,Checkout,${CARD},000301`,
    `${day} 10:05:00,Checkout,900399,000302`,
    `${day} 10:10:00,Payment,${CARD},5.00`,
    `${day} 10:15:00,Nothing,${CARD},000302`,
    "",
  ].join("\n");
  await page.setInputFiles("input[name=arquivo]", {
    name: "desk.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(sheet),
  });
  await page.getByRole("button", { name: "Check the file" }).focus();
  await enter(/\/conferir\?envio=/);

  // The preview: Enter records, and nothing was recorded before it.
  await page.getByText("Nothing was recorded yet.").waitFor();
  await page.getByText("neither a checkout, a return nor a payment").waitFor();
  assert.equal((await focused(page)).text, "Record these operations", `${name}: Enter confirms`);
  await enter(`${base}${PAGE}/arquivos/1`);
  assert.match((await focused(page)).text, /^File .*1.* of a desk without the server$/);
  await page.getByText("Waiting for a person: 2").waitFor();

  // The first that waits is in focus, and its page starts at what is wrong.
  await page.goto(base + PAGE);
  assert.equal((await focused(page)).tag, "A", `${name}: the first that waits is in focus`);
  await enter(`${base}${PAGE}/linhas/2`);
  let at = await focused(page);
  assert.deepEqual([at.name, at.value], ["cartao", "900399"], `${name}: the wrong card is in focus`);
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type(CARD);
  await enter(`${base}${PAGE}/linhas/3`);
  // Straight to the next one, which says what became of the one before.
  await page.getByRole("status").filter({ hasText: "Recorded: Checkout of" }).waitFor();
  assert.equal((await focused(page)).name, "aceito", `${name}: what may be accepted is in focus`);
  await page.getByLabel("Reason").focus();
  await page.keyboard.type("Typed twice");
  await page.keyboard.press("Tab");
  assert.equal((await focused(page)).text, "Close without recording");
  await enter(base + PAGE);
  await page.getByText("No line waits").waitFor();

  await page.goto(`${base}/equipe/leitores/1`);
  assert.ok((await page.getByText("made without the server").count()) >= 2, `${name}: both loans say it`);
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
