// SPDX-License-Identifier: GPL-3.0-or-later
// The preview of a notice's text (docs/specs/circulation/notices.md, items 51 to 55;
// evolution roadmap item W2-25): by keyboard, the focus on its title below the fixed
// header, and a text not saved that leaving the page does not lose without asking.
//
// Usage: node notice-preview.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node notice-preview.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-notice-password";
const PAGE = "/equipe/admin/avisos";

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

async function walk(browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 900 } });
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
  await page.goto(base + PAGE);

  // The button after "Save", by keyboard, with a text only typed.
  const form = page.locator(`form[action="${PAGE}/textos"]:has(input[value="HOLD"])`);
  await form.locator("textarea").fill("Come to {library}, {name}:\n{items}");
  await form.locator("textarea").press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await page.waitForSelector("#notice-preview");
  assert.deepEqual(asked, [], "the form that was sent keeps its text and asks nothing");

  const focus = await page.evaluate(() => {
    const title = document.activeElement;
    const { top, left } = title.getBoundingClientRect();
    return { id: title.id, seen: document.elementFromPoint(left + 5, top + 5) === title };
  });
  assert.deepEqual(focus, { id: "notice-preview", seen: true }, "the title has the focus and no header over it");
  const text = await page.locator(".notice-preview-text").first().innerText();
  assert.match(text, /^Come to .+, Beatriz Fictícia Andrade:\n- /);
  assert.equal(await form.locator("textarea").inputValue(), "Come to {library}, {name}:\n{items}");

  // The text is not saved: leaving asks first, once the page was used.
  await form.locator("textarea").click();
  await page.goto(base + PAGE);
  assert.deepEqual(asked, ["beforeunload"]);
  assert.match(await form.locator("textarea").inputValue(), /^Dear /);

  // Nothing typed, nothing asked.
  await form.locator("textarea").click();
  await page.goto(`${base}/equipe`);
  assert.deepEqual(asked, ["beforeunload"]);
  await page.close();
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-notice-preview-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(browser, base);
    console.log(`${name}: the preview of a notice text passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
