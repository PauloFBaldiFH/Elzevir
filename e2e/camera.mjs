// SPDX-License-Identifier: GPL-3.0-or-later
// The camera of the phone on the staff pages (docs/specs/interface/camera.md), with a film of
// barcodes in the place of the camera: a live inventory, the inventory by list, a search, a
// check-in of two books, a browser that refuses, an `http` address, and the photograph of a
// cover.
//
// Usage: node camera.mjs <elzevir binary>
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { closeSync, mkdtempSync, openSync, rmSync, writeFileSync, writeSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright";

const [binary] = process.argv.slice(2);
assert.ok(binary, "usage: node camera.mjs <elzevir binary>");
const password = "synthetic-staff-password";
const CODES = ["B0001", "B0002"];

/** Code 39, with a wide bar three times a narrow one. */
const BARS = { "*": "010010100", B: "001001001", 0: "000110100", 1: "100100001", 2: "001100001" };

/** One picture of 640 by 480 in YUV 4:2:0: a label with `code` on a gray table. */
function picture(code) {
  const [width, height, narrow] = [640, 480, 3];
  const light = Buffer.alloc(width * height, 128);
  if (code) {
    const bars = [...`*${code}*`].flatMap((letter) => [
      ...[...BARS[letter]].flatMap((wide, at) => Array(narrow * (wide === "1" ? 3 : 1)).fill(at % 2 ? 225 : 30)),
      ...Array(narrow).fill(225),
    ]);
    const label = Buffer.from([...Array(40).fill(225), ...bars, ...Array(40).fill(225)]);
    for (let y = 160; y < 320; y += 1) label.copy(light, y * width + Math.floor((width - label.length) / 2));
  }
  return Buffer.concat([light, Buffer.alloc((width * height) / 2, 128)]);
}

function filmed(dir) {
  const film = join(dir, "camera.y4m");
  const file = openSync(film, "w");
  writeSync(file, "YUV4MPEG2 W640 H480 F10:1 Ip A1:1 C420\n");
  for (const code of [CODES[0], null, CODES[1], null]) {
    const frame = picture(code);
    for (let n = 0; n < 25; n += 1) {
      writeSync(file, "FRAME\n");
      writeSync(file, frame);
    }
  }
  closeSync(file);
  return film;
}

function marcRecord(n) {
  let [directory, body] = ["", ""];
  for (const [tag, data] of [["001", `camera${n}\x1e`], ["245", `10\x1faSynthetic camera book ${n}\x1e`]]) {
    directory += tag + String(data.length).padStart(4, "0") + String(body.length).padStart(5, "0");
    body += data;
  }
  const base = 25 + directory.length;
  return `${String(base + body.length + 1).padStart(5, "0")}nam a22${String(base).padStart(5, "0")} a 4500${directory}\x1e${body}\x1d`;
}

function library(dir) {
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "ana", "--admin", "--cataloguing", "--circulation"], { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } });
  writeFileSync(join(dir, "records.mrc"), CODES.map((_, at) => marcRecord(at + 1)).join(""));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT INTO branches (id, name) VALUES (1, 'Branch 1'); INSERT INTO circulation_policies (id, name) VALUES (1, 'Policy 1')");
  CODES.forEach((code, at) => db.prepare("INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id, call_number) SELECT id, ?1, 1, 1, 1, ?2 FROM instances WHERE title = ?3").run(code, `869.${at + 1}`, `Synthetic camera book ${at + 1}`));
  db.close();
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

const errors = [];
async function phone(browser, base, permissions) {
  const context = await browser.newContext({ locale: "en-US", viewport: { width: 400, height: 800 }, hasTouch: true, isMobile: true });
  await context.grantPermissions(permissions, { origin: base });
  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (line) => { if (/Content Security/.test(line.text())) errors.push(line.text()); });
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "ana");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  return { context, page, panel: page.locator(".camera-panel") };
}

const filming = (page) => page.evaluate(() => document.querySelector(".camera-panel video")?.srcObject?.active === true);

const dir = mkdtempSync(join(tmpdir(), "elzevir-camera-"));
library(dir);
const film = filmed(dir);
const { server, base } = await serve(dir);
const browser = await chromium.launch({
  // The full browser: the smaller one Playwright starts by default has no camera.
  channel: "chromium",
  args: ["--use-fake-device-for-media-stream", `--use-file-for-fake-video-capture=${film}`, "--host-resolver-rules=MAP library.test 127.0.0.1"],
});
try {
  const { context, page, panel } = await phone(browser, base, ["camera"]);

  // A live inventory: each book once, and the camera stays open.
  await page.goto(`${base}/equipe/acervo/inventario/estante`);
  await page.locator(".shelf-sessions .inventory-form button[type=submit]").click();
  await page.waitForURL(/estante\/\d+$/);
  await page.click("[data-camera='#shelf-barcode']");
  await page.getByText("Books read: 2").waitFor({ timeout: 30000 });
  assert.ok(await filming(page), "the camera stays open");
  assert.equal(await page.getAttribute("#shelf-barcode", "inputmode"), "none", "the keyboard stays closed");
  // The barcode reader goes on working beside the camera.
  await page.locator("#shelf-barcode").focus();
  await page.keyboard.type("NOT-HERE");
  await page.keyboard.press("Enter");
  await page.locator(".shelf-lines li", { hasText: "NOT-HERE" }).waitFor();
  await panel.getByRole("button").click();
  assert.equal(await panel.count(), 0);
  assert.notEqual(await page.getAttribute("#shelf-barcode", "inputmode"), "none");
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  const read = db.prepare("SELECT DISTINCT barcode FROM inventory_readings WHERE barcode LIKE 'B%' ORDER BY barcode").all();
  db.close();
  assert.deepEqual(read.map((row) => row.barcode), CODES);

  // The inventory by list: a line for each book, after what is there.
  await page.goto(`${base}/equipe/acervo/inventario`);
  await page.fill("#inventory-barcodes", "TYPED");
  await page.click("[data-camera='#inventory-barcodes']");
  await page.waitForFunction(() => new Set(document.querySelector("#inventory-barcodes").value.trim().split("\n")).size === 3, null, { timeout: 30000 });
  assert.match(await page.inputValue("#inventory-barcodes"), /^TYPED\n(B000[12]\n)+$/);

  // The search: the first code leaves for its results.
  await page.click("[data-camera='#bar-query']");
  assert.equal(await panel.count(), 1, "one camera at a time");
  await page.waitForURL(/acervo\?.*B000[12]/, { timeout: 30000 });
  assert.equal(await panel.count(), 0);

  // Check-in: one book after the other, each a line of the strip.
  await page.locator(".scope-btn:has(input[value=devolucao])").click();
  await page.click("[data-camera='#bar-query']");
  for (const code of CODES) await page.locator("#bar-strip li", { hasText: code }).first().waitFor({ timeout: 30000 });
  assert.ok(await filming(page));
  // In sight on a page wider than the phone, as the catalog is.
  const box = await panel.boundingBox();
  assert.ok(box.x >= 0 && box.x + box.width <= 400 && box.y >= 0, JSON.stringify(box));
  await context.close();

  // A browser that refuses says so, and lets nothing open.
  const refused = await phone(browser, base, ["geolocation"]);
  await refused.page.click("[data-camera='#bar-query']");
  await refused.panel.getByText("did not let this page use the camera").waitFor();
  assert.equal(await filming(refused.page), false);

  // The photograph of a cover, with the camera of the phone.
  await refused.page.goto(`${base}/equipe/acervo/instancia/1/capas`);
  const chooser = refused.page.waitForEvent("filechooser");
  await refused.page.click("[data-camera-photo]");
  const taker = await chooser;
  assert.equal(await taker.element().getAttribute("capture"), "environment");
  const photo = await refused.page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [3000, 4000];
    const context = canvas.getContext("2d");
    context.fillStyle = "#a33";
    context.fillRect(0, 0, 3000, 4000);
    return canvas.toDataURL("image/jpeg").split(",")[1];
  });
  await taker.setFiles({ name: "photo.jpg", mimeType: "image/jpeg", buffer: Buffer.from(photo, "base64") });
  await refused.page.locator("canvas.camera-sight").waitFor();
  const sent = await refused.page.evaluate(async () => {
    const picture = await createImageBitmap(document.querySelector("#cover-image").files[0]);
    return picture.width * picture.height;
  });
  assert.ok(sent <= 4_000_000, `made small: ${sent}`);
  await refused.page.getByRole("button", { name: "Add cover" }).click();
  await refused.page.getByText("Cover added.").waitFor();
  await refused.context.close();

  // An `http` address: the button is there and says why it cannot.
  const plain = base.replace("127.0.0.1", "library.test");
  const insecure = await phone(browser, plain, []);
  await insecure.page.click("[data-camera='#bar-query']");
  await insecure.panel.getByText("starts with https").waitFor();
  await insecure.context.close();

  // A computer with a mouse at that address has no button.
  const desk = await browser.newContext({ locale: "en-US" });
  const desktop = await desk.newPage();
  await desktop.goto(`${plain}/equipe/login`);
  await desktop.fill("#login", "ana");
  await desktop.fill("#password", password);
  await desktop.click("form.login button[type=submit]");
  await desktop.waitForURL(`${plain}/equipe`);
  await desktop.waitForLoadState("networkidle");
  assert.equal(await desktop.locator("[data-camera='#bar-query']").isVisible(), false);
  await desk.close();

  assert.deepEqual(errors, []);
  console.log("camera: inventory, list, search, check-in, refusal, http address and cover passed");
} finally {
  await browser.close();
  server.kill();
  await once(server, "exit");
  rmSync(dir, { recursive: true, force: true });
}
