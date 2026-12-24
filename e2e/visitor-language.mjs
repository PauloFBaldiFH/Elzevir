// SPDX-License-Identifier: GPL-3.0-or-later
// Each visitor of the OPAC reads it in their own language (docs/specs/opac/language.md,
// items 1, 2, 7 and 12 to 15; evolution roadmap item W4-10). The library offers two
// languages on the Appearance page by keyboard; then two visitors whose browsers prefer
// different languages open the same record in turns, each in their own, and one of them
// changes the language by keyboard and stays on the page they were on. The library then
// writes a news item in both languages, and each visitor reads theirs (items 16 to 18).
//
// Usage: node visitor-language.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node visitor-language.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-language-password";
const PAGE = "/equipe/admin/aparencia";

/** One MARC21 record (ISO 2709) with a fictional title and author. */
function marcRecord() {
  const fields = [
    ["001", "e2e-language-1\x1e"],
    ["100", "1 \x1faAutora Fictícia\x1e"],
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

const language = (page) => page.evaluate(() => document.documentElement.lang);

async function signIn(browser, base) {
  const page = await browser.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  return page;
}

/** The library offers both languages, without the mouse. */
async function offer(browser, base) {
  const page = await signIn(browser, base);
  await page.goto(base + PAGE);
  const other = page.locator('input[name="offered"][value="pt-BR"]');
  assert.ok(!(await other.isChecked()), "a library starts with its own language alone");
  await other.focus();
  await page.keyboard.press("Space");
  await page.locator("#appearance-languages-form button[type=submit]").focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${PAGE}?feito=idiomas`);
  assert.ok(await other.isChecked());
  assert.equal(await language(page), "en", "the staff interface keeps the library's language");
  await page.close();
}

async function read(browser, base) {
  const visitors = [];
  for (const locale of ["en-GB", "pt-PT"]) {
    const context = await browser.newContext({ locale, viewport: { width: 390, height: 780 } });
    visitors.push({ context, page: await context.newPage(), lang: locale === "en-GB" ? "en" : "pt-BR" });
  }
  const [english, portuguese] = visitors;
  // In turns and twice, so the second reading comes from the server's memory.
  for (const visitor of [english, portuguese, portuguese, english]) {
    await visitor.page.goto(`${base}/record/1`);
    assert.equal(await language(visitor.page), visitor.lang);
    const [own, other] = visitor === english ? ["Online catalog", "Catálogo Online"] : ["Catálogo Online", "Online catalog"];
    const text = await visitor.page.locator("body").textContent();
    assert.ok(text.includes(own) && !text.includes(other), `${visitor.lang} only`);
  }

  // On a phone the bar still fits, with the choice in it.
  const wide = await portuguese.page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  assert.ok(wide <= 0, `the page is ${wide} pixels wider than the phone`);

  // By keyboard, on a search: the same page comes back in the language chosen.
  await portuguese.page.goto(`${base}/search?q=livro`);
  await portuguese.page.locator('.opac-bar button[name="idioma"][value="en"]').focus();
  await portuguese.page.keyboard.press("Enter");
  await portuguese.page.waitForFunction(() => document.documentElement.lang === "en");
  assert.equal(portuguese.page.url(), `${base}/search?q=livro`);
  assert.ok((await portuguese.page.locator("main").textContent()).includes("Livro de teste"));
  // Remembered on the next page, and changed back at the foot.
  await portuguese.page.goto(`${base}/`);
  assert.equal(await language(portuguese.page), "en");
  const foot = portuguese.page.locator(".site-footer .language-choice button");
  assert.deepEqual(await foot.allTextContents(), ["English", "Português"]);
  assert.equal(await foot.first().getAttribute("aria-current"), "true");
  await foot.last().focus();
  await portuguese.page.keyboard.press("Enter");
  await portuguese.page.waitForFunction(() => document.documentElement.lang === "pt-BR");
  for (const { context } of visitors) await context.close();
}

/** A news item in English, then its text in Portuguese, reached and written by keyboard. */
async function write(browser, base) {
  const visitor = async (locale) => {
    const context = await browser.newContext({ locale });
    const page = await context.newPage();
    await page.goto(`${base}/news`);
    const text = await page.locator("main").textContent();
    const marked = await page.locator('main [lang="en"]').count();
    await context.close();
    return { text, marked };
  };
  const staff = await signIn(browser, base);
  await staff.goto(`${base}/equipe/conteudo/nova?kind=news`);
  await staff.fill("#content-title", "Open on Saturday");
  await staff.fill("#content-text", "We open at nine.");
  await staff.press("#content-title", "Enter");
  await staff.waitForURL((url) => !url.pathname.endsWith("/nova"));
  const before = await visitor("pt-BR");
  assert.ok(before.text.includes("Open on Saturday"), "the main text while there is no other");
  assert.ok(before.marked > 0, "marked as English for a screen reader");

  await staff.goto(`${base}/equipe/conteudo/1`);
  await staff.locator('.content-languages a:not([aria-current])').focus();
  await staff.keyboard.press("Enter");
  await staff.waitForURL(`${base}/equipe/conteudo/1/idioma/pt-BR`);
  assert.equal(await staff.locator("#content-title").getAttribute("lang"), "pt-BR");
  await staff.fill("#content-title", "Aberto no sábado");
  await staff.fill("#content-text", "Abrimos às nove.");
  await staff.press("#content-title", "Enter");
  await staff.waitForURL((url) => url.search !== "");
  await staff.close();

  const portuguese = await visitor("pt-BR");
  assert.ok(portuguese.text.includes("Aberto no sábado") && portuguese.text.includes("Abrimos às nove."));
  assert.ok(!portuguese.text.includes("Open on Saturday"));
  assert.equal(portuguese.marked, 0);
  const english = await visitor("en-GB");
  assert.ok(english.text.includes("Open on Saturday") && !english.text.includes("Aberto no sábado"));
}

for (const name of browsers) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-visitor-language-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  writeFileSync(join(dir, "record.mrc"), marcRecord());
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await offer(browser, base);
    await read(browser, base);
    await write(browser, base);
    console.log(`${name}: each visitor reads their own language`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
