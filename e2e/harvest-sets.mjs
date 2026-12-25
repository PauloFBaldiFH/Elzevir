// SPDX-License-Identifier: GPL-3.0-or-later
// The sets offered for harvest (docs/specs/opac/oai-pmh.md, item 11i; evolution roadmap
// item W4-17). Reached and used by keyboard from the Administration page, the focus on the
// answer or on the field to correct below the fixed header, nothing typed lost without
// asking, and the choice of sending the Items saved and taken back.
//
// Usage: node harvest-sets.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node harvest-sets.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-sets-password";
const LIST = "/equipe/admin/coleta";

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

// The focused element, and whether nothing covers it. The browser gives the focus to the
// answer (`autofocus`) as it draws the page, which may be after the page is loaded.
const focus = async (page) => {
  await page.waitForFunction(() => document.activeElement !== document.body);
  return page.evaluate(() => {
    const at = document.activeElement;
    const { top, left } = at.getBoundingClientRect();
    return { text: at.textContent.trim(), name: at.getAttribute("name"), seen: document.elementFromPoint(left + 5, top + 5) === at };
  });
};

async function walk(browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const asked = [];
  page.on("dialog", async (dialog) => {
    asked.push(dialog.type());
    await dialog.accept();
  });
  const press = async (selector) => {
    await page.locator(selector).first().focus();
    await page.keyboard.press("Enter");
  };
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  await page.goto(`${base}/equipe/admin`);
  await press(`main a[href="${LIST}"], #content a[href="${LIST}"]`);
  await page.waitForURL(base + LIST);
  await press(`a[href="${LIST}/novo"]`);
  await page.waitForURL(`${base}${LIST}/novo`);

  // The form starts at the name, and Tab goes through it in order.
  assert.equal((await focus(page)).name, "nome");
  await page.keyboard.type("Theses");
  await page.keyboard.press("Tab");
  await page.keyboard.type("the ses");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.type("law & order");

  await press('button[value="previa"]');
  await page.waitForSelector(".codes-alert[role=status]");
  assert.deepEqual(asked, [], "the form that was sent keeps what was typed and asks nothing");
  let answer = await focus(page);
  assert.match(answer.text, /^Not saved yet\. No record would be in this set now\./);
  assert.ok(answer.seen, "no header over the answer");
  assert.equal(await page.inputValue('[name="busca"]'), "q=law+%26+order");

  // Refused: the focus is on the field to correct, and nothing was lost.
  await press('button[value="salvar"]');
  await page.waitForSelector("#harvest-refused");
  answer = await focus(page);
  assert.equal(answer.name, "codigo");
  assert.ok(answer.seen, "no header over the field");
  assert.equal(await page.inputValue('[name="nome"]'), "Theses");

  // Not saved yet: leaving asks first, once the page was used.
  await page.locator("h1").click();
  await page.goto(base + LIST);
  assert.deepEqual(asked, ["beforeunload"]);

  await page.goto(`${base}${LIST}/novo`);
  await page.fill('[name="nome"]', "Theses");
  await page.fill('[name="codigo"]', "theses");
  await page.fill('[name="busca"]', "law");
  // Enter in a field saves, as in the other forms.
  await page.press('[name="busca"]', "Enter");
  await page.waitForURL(`${base}${LIST}?feito=salvo`);
  answer = await focus(page);
  assert.match(answer.text, /^Set saved\./);
  assert.ok(answer.seen, "no header over the answer");

  await press(`a[href="${LIST}/1"]`);
  await page.waitForURL(`${base}${LIST}/1`);
  await press(".vendor-remove summary");
  await press('button[value="apagar"]');
  await page.waitForURL(`${base}${LIST}?feito=apagado`);
  assert.match((await focus(page)).text, /^Set deleted\./);
  assert.equal(asked.length, 1);

  // Whether the Items go along (item 15a): the arrows choose, and the answer says so.
  await page.locator('[name="exemplares"][value="nao"]').focus();
  await page.keyboard.press("ArrowDown");
  assert.ok(await page.isChecked('[name="exemplares"][value="sim"]'));
  await press('button[value="salvar"]');
  await page.waitForURL(`${base}${LIST}?feito=exemplares`);
  answer = await focus(page);
  assert.match(answer.text, /^Saved\. The next harvest already follows it\./);
  assert.ok(answer.seen, "no header over the answer");
  assert.ok(await page.isChecked('[name="exemplares"][value="sim"]'));
  await press('button[value="desfazer"]');
  await page.waitForFunction(() => document.querySelector('[name="exemplares"][value="nao"]')?.checked);
  assert.match((await focus(page)).text, /^Saved\./);
  await page.close();
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-harvest-sets-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(browser, base);
    console.log(`${name}: passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
