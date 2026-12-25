// SPDX-License-Identifier: GPL-3.0-or-later
// A reader takes away the reference of a record (docs/specs/catalog/citation-and-interchange.md,
// items 13 to 17; evolution roadmap item W4-11): from the record to "Cite" and "Copy" by
// keyboard, with the title in bold on the clipboard, and, without JavaScript, the same
// text without the button.
//
// Usage: node opac-cite.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node opac-cite.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const REFERENCE = "FICTÍCIA, Autora. Livro de teste. Cidade: Editora, 2020.";

/** One MARC21 record (ISO 2709) with a fictional title and author. */
function marcRecord() {
  const fields = [
    ["001", "e2e-cite-1\x1e"],
    ["100", "1 \x1faFictícia, Autora.\x1e"],
    ["245", "10\x1faLivro de teste\x1e"],
    ["264", " 1\x1faCidade\x1fbEditora\x1fc2020\x1e"],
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

async function byKeyboard(browser, base) {
  const context = await browser.newContext({ viewport: { width: 390, height: 780 } });
  // What the page hands to the clipboard, kept where the test reads it: the clipboard
  // itself asks for a permission each browser gives in its own way.
  await context.addInitScript(() => {
    window.copied = [];
    navigator.clipboard.write = async (items) => {
      for (const item of items) {
        const one = {};
        for (const type of item.types) one[type] = await (await item.getType(type)).text();
        window.copied.push(one);
      }
    };
  });
  const page = await context.newPage();
  await page.goto(`${base}/record/1`);
  await page.locator(".tool-cite").focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/record/1/cite`);
  assert.equal((await page.locator(".card-reference").textContent()).trim(), REFERENCE);
  assert.equal(await page.locator(".opac-cite-references").getAttribute("lang"), "pt");
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  assert.ok(wide <= 0, `the page is ${wide} pixels wider than the phone`);

  const button = page.locator("button[data-copy]");
  await button.waitFor({ state: "visible" });
  await button.focus();
  await page.keyboard.press("Enter");
  await page.locator('.opac-cite-copy [role="status"]', { hasText: "Copied." }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.copied), [
    {
      "text/html": "<p>FICTÍCIA, Autora. <strong>Livro de teste</strong>. Cidade: Editora, 2020.</p>",
      "text/plain": REFERENCE,
    },
  ]);

  // A browser that refuses is told what to do.
  await page.evaluate(() => {
    navigator.clipboard.write = () => Promise.reject(new Error("refused"));
  });
  await page.keyboard.press("Enter");
  await page.locator('.opac-cite-copy [role="status"]', { hasText: "copy it by hand" }).waitFor();
  await page.locator(".contents-back a").focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/record/1`);
  await context.close();
}

async function withoutScripts(browser, base) {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto(`${base}/record/1/cite`);
  assert.equal((await page.locator(".card-reference").textContent()).trim(), REFERENCE);
  assert.ok(!(await page.locator("button[data-copy]").isVisible()), "a button that would do nothing");
  await context.close();
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-opac-cite-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  writeFileSync(join(dir, "record.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await byKeyboard(browser, base);
    await withoutScripts(browser, base);
    console.log(`${name}: the reference of a record is copied`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
