// SPDX-License-Identifier: GPL-3.0-or-later
// The OPAC background and the browser icon (docs/specs/interface/appearance.md, items 15
// to 21). The script builds its own institution with the CLI, so it needs no account:
//   node opac-backdrop.mjs ../target/debug/elzevir [chromium|firefox ...]
// Each named browser chooses every drawing on the appearance page by keyboard, and checks
// that the OPAC home draws it. Then, over a drawing and over an image the library sends, it
// opens the kinds of OPAC page in both themes and on a phone, and checks that every text
// lies on an opaque ground, that the sheet widens no page and that print leaves the
// background out. The patron sign-in fields stay inside their panel in windows of every
// width (docs/specs/opac/patron-account.md, item 5). Last, it sends and deletes the browser icon.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { crc32, deflateSync } from "node:zlib";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node opac-backdrop.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const SHEETS = ["waves", "shelf", "reading", "letters", "leaves", "stars", "hills", "tiles", "contours", "aurora", "confetti"];

/** One MARC21 record (ISO 2709) with a fictional title, author and date. */
function marcRecord(number) {
  const fields = [
    ["001", `e2e-backdrop-${number}\x1e`],
    ["100", `1 \x1faAutora Fictícia ${number}\x1e`],
    ["245", `10\x1faLivro de teste ${number}\x1e`],
    ["264", ` 1\x1faCidade\x1fbEditora\x1fc20${10 + number}\x1e`],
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

/** A PNG in black and white stripes, the worst ground for a text. */
function stripes(width, height) {
  const chunk = (kind, data) => {
    const body = Buffer.concat([Buffer.from(kind), data]);
    const [length, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    length.writeUInt32BE(data.length);
    sum.writeUInt32BE(crc32(body));
    return Buffer.concat([length, body, sum]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 0, 0, 0, 0], 8);
  const row = Buffer.from([0, ...Array.from({ length: width }, (_, x) => (x % 40 < 20 ? 0 : 255))]);
  const rows = Buffer.concat(Array.from({ length: height }, () => row));
  const start = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([start, chunk("IHDR", header), chunk("IDAT", deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-backdrop-"));
writeFileSync(join(dir, "elzevir.lock"), "");
writeFileSync(join(dir, "records.mrc"), Buffer.concat([1, 2, 3, 4, 5].map(marcRecord)));
execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
const adminPassword = "synthetic-admin-password";
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: adminPassword },
});
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO contents (kind, place, title, body, audience, updated_at)
      VALUES ('block', 'opac_footer', 'Rodapé', 'Rua Fictícia, 1', 'opac', 1796000000),
             ('block', 'opac_home', 'Bloco', 'Texto da casa', 'opac', 1796000000);
`);
db.close();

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

/** The texts in view whose first opaque ground is the page itself. */
const bareTexts = (page) =>
  page.evaluate(() => {
    const bare = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const text = walker.currentNode;
      const parent = text.parentElement;
      if (!text.data.trim() || !parent || parent.closest("script, style, .visually-hidden")) continue;
      if (!parent.checkVisibility()) continue;
      let node = parent;
      while (node !== document.body && node !== document.documentElement) {
        const color = getComputedStyle(node).backgroundColor;
        const alpha = color.match(/^rgba\(.*,\s*([\d.]+)\)$/)?.[1];
        if (color !== "transparent" && (alpha === undefined || Number(alpha) === 1)) break;
        node = node.parentElement;
      }
      if (node === document.body || node === document.documentElement) bare.push(text.data.trim());
    }
    return bare;
  });

/** Signs in and opens the appearance page. */
async function appearance(context) {
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", adminPassword);
  await page.click("form.login button[type=submit]");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  await page.goto(`${base}/equipe/admin/aparencia`);
  return page;
}

/** Chooses a background by keyboard alone and waits for the page to say it was saved. */
async function choose(page, value) {
  await page.locator("#appearance-background-form input[type=radio]:checked").focus();
  for (let steps = 0; steps < 20; steps += 1) {
    if ((await page.evaluate(() => document.activeElement?.value)) === value) break;
    await page.keyboard.press("ArrowDown");
  }
  assert.equal(await page.evaluate(() => document.activeElement?.value), value);
  await Promise.all([page.waitForURL(/feito=fundo$/, { waitUntil: "load" }), page.keyboard.press("Enter")]);
  // Each address is loaded afresh, so the next save is not mistaken for this one.
  await page.goto(`${base}/equipe/admin/aparencia`);
}

/** Every drawing chosen shows on the home, with both its files read as masks (item 15). */
async function drawings(browser, name) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  const staff = await appearance(context);
  assert.equal(await staff.locator(".backdrop-sample").count(), SHEETS.length + 2, name);
  // The samples follow the color before saving (item 21).
  await staff.locator("input[name=accent][value=violet]").check();
  assert.equal(await staff.locator(".backdrop-choices").getAttribute("data-accent"), "violet", name);
  await staff.reload();
  const home = await context.newPage();
  const problems = [];
  home.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  for (const drawing of ["plain", ...SHEETS]) {
    await choose(staff, drawing);
    const files = new Set();
    const note = (answer) => {
      if (answer.url().includes("/static/backdrops/")) files.add(`${answer.status()} ${answer.url().split("/").pop()}`);
    };
    home.on("response", note);
    await home.goto(`${base}/`, { waitUntil: "networkidle" });
    home.off("response", note);
    const wanted = drawing === "plain" ? [] : [`200 ${drawing}-a.svg`, `200 ${drawing}-b.svg`];
    assert.deepEqual([...files].sort(), wanted, `${name}, ${drawing}`);
    assert.deepEqual(problems, [], `${name}, ${drawing}`);
  }
  await context.close();
}

/** The patron sign-in keeps its fields and its button inside its panel, whatever the window
 *  (docs/specs/opac/patron-account.md, item 5). */
async function signInPanel(browser, name) {
  for (const width of [320, 375, 800, 1100, 1280, 1650]) {
    const page = await browser.newPage({ viewport: { width, height: 800 } });
    for (const path of ["/", "/conta/entrar"]) {
      await page.goto(base + path);
      const out = await page.locator(".patron-login").evaluate((panel) => {
        const style = getComputedStyle(panel);
        const { left, right } = panel.getBoundingClientRect();
        const start = left + parseFloat(style.paddingLeft);
        const end = right - parseFloat(style.paddingRight);
        return [...panel.querySelectorAll("input:not([type=hidden]), button")]
          .map((node) => node.getBoundingClientRect())
          .filter((box) => box.width === 0 || box.left < start - 2 || box.right > end + 2)
          .map((box) => `${box.left} to ${box.right}, panel ${start} to ${end}`);
      });
      assert.deepEqual(out, [], `${name}, ${width}, ${path}`);
    }
    await page.close();
  }
}

/** Every kind of OPAC page reads on a sheet, in both themes and on a phone (item 18). */
async function reads(browser, label) {
  for (const [colorScheme, width] of [["light", 1280], ["dark", 1280], ["dark", 375]]) {
    const context = await browser.newContext({ colorScheme, viewport: { width, height: 800 } });
    const page = await context.newPage();
    for (const path of ["/", "/search?q=livro", "/search?advanced=1", "/record/1", "/record/999", "/conta/entrar", "/news"]) {
      const where = `${label}, ${colorScheme}, ${width}, ${path}`;
      await page.goto(base + path);
      assert.ok(await page.evaluate(() => document.documentElement.hasAttribute("data-sheet")), where);
      assert.deepEqual(await bareTexts(page), [], where);
      // No card stands out of the sheet, over the drawing (the home has a sheet for each block).
      const out = await page.evaluate(() => {
        const main = document.querySelector("main");
        if (main.querySelector(".opac-home")) return [];
        const sheet = main.getBoundingClientRect();
        return [...main.querySelectorAll(":scope > *, .opac-canvas, .opac-canvas .card")]
          .filter((node) => node.checkVisibility() && !node.matches(".visually-hidden"))
          // On a phone the advanced search covers the whole screen.
          .filter((node) => getComputedStyle(node).position !== "fixed")
          .filter((node) => {
            const box = node.getBoundingClientRect();
            return box.width > 0 && (box.left < sheet.left - 1 || box.right > sheet.right + 1);
          })
          .map((node) => node.className || node.tagName);
      });
      assert.deepEqual(out, [], where);
      // The sheet never makes a page wider than it is without one.
      const [plain, sheet] = await page.evaluate(() => {
        const root = document.documentElement;
        const sheet = root.scrollWidth;
        root.removeAttribute("data-sheet");
        return [root.scrollWidth, sheet];
      });
      assert.ok(sheet <= plain, `${where}: ${sheet} pixels wide, ${plain} without the sheet`);
    }
    await context.close();
  }
}

/** The library's own image stands behind the page and is left out in print (items 16 to 18). */
async function ownImage(browser, name) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  const staff = await appearance(context);
  await staff.locator("#appearance-background-image-form input[type=file]").setInputFiles({
    name: "listras.png", mimeType: "image/png", buffer: stripes(2400, 1200),
  });
  await Promise.all([staff.waitForURL(/feito=imagem-de-fundo/), staff.click("#appearance-background-image-form button")]);
  assert.equal(await staff.locator("input[name=background][value=own]").isChecked(), true, name);
  const home = await context.newPage();
  await home.goto(`${base}/`);
  const image = home.locator(".page-backdrop");
  assert.equal(await image.evaluate(async (node) => (await node.decode(), node.naturalWidth)), 1920, name);
  assert.deepEqual(await image.boundingBox(), { x: 0, y: 0, width: 1280, height: 900 }, name);
  // It takes no click: what is in front of it does.
  assert.equal(await home.evaluate(() => document.elementFromPoint(3, 890)?.matches(".page-backdrop") ?? false), false, name);
  await home.emulateMedia({ media: "print" });
  assert.equal(await image.isVisible(), false, name);
  await reads(browser, `${name}, own image`);
  await Promise.all([staff.waitForURL(/feito=sem-imagem-de-fundo/), staff.click("#appearance-background-image-remove button")]);
  await home.goto(`${base}/`);
  assert.equal(await home.evaluate(() => document.documentElement.dataset.backdrop), SHEETS.at(-1), name);
  await context.close();
}

/** The icon of the tab is sent and deleted apart from the logo (items 19 and 20). */
async function icon(browser, name) {
  const context = await browser.newContext();
  const staff = await appearance(context);
  const shown = () => staff.locator("link[rel=icon]").getAttribute("href");
  assert.equal(await shown(), "/static/elzevir-mark.svg", name);
  await staff.locator("#appearance-icon-form input[type=file]").setInputFiles({
    name: "icone.png", mimeType: "image/png", buffer: stripes(400, 200),
  });
  await Promise.all([staff.waitForURL(/feito=icone/), staff.click("#appearance-icon-form button")]);
  assert.match(await shown(), /^\/media\/\d+$/, name);
  const size = await staff.locator(".appearance-icon-now").evaluate(async (node) => (await node.decode(), [node.naturalWidth, node.naturalHeight]));
  assert.deepEqual(size, [256, 256], name);
  await Promise.all([staff.waitForURL(/feito=sem-icone/), staff.click("#appearance-icon-remove button")]);
  assert.equal(await shown(), "/static/elzevir-mark.svg", name);
  await context.close();
}

try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await signInPanel(browser, name);
      await drawings(browser, name);
      await reads(browser, `${name}, ${SHEETS.at(-1)}`);
      await ownImage(browser, name);
      await icon(browser, name);
      console.log(`${name}: every OPAC background shows, every text reads on its sheet, the icon is apart from the logo, and the sign-in stays in its panel`);
    } finally {
      await browser.close();
    }
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
