// SPDX-License-Identifier: GPL-3.0-or-later
// The pages of rules the library marks: what the public does not see
// (docs/specs/catalog/opac-visibility.md, items 18 to 20; evolution roadmap item W3-16) and
// what the library expects of a record (docs/specs/catalog/quality-rules.md, items 12 to
// 14; item W3-15). Each is reached and used by keyboard from the
// Administration page, the focus on the answer below the fixed header, and marks not saved
// that leaving the page does not lose without asking.
//
// Usage: node opac-rules.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node opac-rules.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-rules-password";
// Each page, one of its marks, and whether its section starts closed.
const PAGES = [
  { PAGE: "/equipe/admin/visibilidade", mark: "lost", closed: false },
  { PAGE: "/equipe/admin/qualidade", mark: "obra:subject", closed: true },
];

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
    return { text: at.textContent.trim(), seen: document.elementFromPoint(left + 5, top + 5) === at };
  });
};

async function walk(browser, base, { PAGE, mark, closed }) {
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
  await page.locator(`main a[href="${PAGE}"], #content a[href="${PAGE}"]`).first().focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(base + PAGE);

  // A mark, a preview and a save, without the mouse.
  const marked = page.locator(`input[name="regra"][value="${mark}"]`);
  const open = async () => {
    if (!closed) return;
    await page.locator("details.rule-group", { has: marked }).locator("summary").focus();
    await page.keyboard.press("Enter");
  };
  await open();
  await marked.focus();
  await page.keyboard.press("Space");
  assert.ok(await marked.isChecked());
  // The page of the OPAC has other forms, with buttons of their own.
  await page.locator('form:has(input[name="regra"]) button[value="previa"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForSelector(".rules-preview");
  assert.deepEqual(asked, [], "the form that was sent keeps its marks and asks nothing");
  let answer = await focus(page);
  assert.match(answer.text, /^Preview, not saved: /);
  assert.ok(answer.seen, "no header over the answer");
  assert.ok(await marked.isChecked(), "the preview keeps the marks");

  // Not saved yet: leaving asks first, once the page was used.
  await page.locator("h1").click();
  await page.goto(base + PAGE);
  assert.deepEqual(asked, ["beforeunload"]);
  assert.ok(!(await marked.isChecked()));

  // A mark alone, not previewed, is not lost in silence either.
  await open();
  await marked.click();
  await page.goto(base + PAGE);
  assert.deepEqual(asked, ["beforeunload", "beforeunload"]);

  await open();
  await marked.focus();
  await page.keyboard.press("Space");
  await page.locator('form:has(input[name="regra"]) button[value="salvar"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${PAGE}?feito=salvo`);
  answer = await focus(page);
  assert.match(answer.text, /^Rules saved/);
  assert.ok(answer.seen, "no header over the answer");
  assert.ok(await marked.isChecked());

  // Saved, nothing to lose, nothing asked.
  await page.locator("h1").click();
  await page.goto(`${base}/equipe`);
  assert.equal(asked.length, 2);
  await page.close();
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-opac-rules-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    for (const rules of PAGES) {
      await walk(browser, base, rules);
      console.log(`${name}: ${rules.PAGE} passed`);
    }
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
