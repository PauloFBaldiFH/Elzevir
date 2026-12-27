// SPDX-License-Identifier: GPL-3.0-or-later
// The screens of the phone app (docs/specs/interface/phone-app.md) in a browser, with the app
// behind them and the camera simulated: reading in a row, a repeated item, a QR code ignored,
// stopping, a failed send that keeps the list, taking a line off, and the cover shown before
// it is sent.
//
// Usage: node phone-app.mjs <dist folder made by trunk>
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import { basename, extname, join } from "node:path";
import { chromium } from "playwright";

const [dist] = process.argv.slice(2);
assert.ok(dist, "usage: node phone-app.mjs <dist folder made by trunk>");
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };
const server = createServer((request, response) => {
  const file = join(dist, request.url === "/" ? "index.html" : basename(request.url));
  if (!existsSync(file)) return response.writeHead(404).end();
  response.writeHead(200, { "content-type": types[extname(file)] ?? "text/plain" });
  return response.end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));

// What the Rust side and the barcode plugin answer.
function simulate() {
  const state = { calls: [], denied: true, waiting: null };
  let queue = [];
  let next = 0;
  const answers = {
    start: () => ({ config: { base_url: "http://library.test", api_token: null, unit_id: null }, camera: true }),
    list_inventory_queue: () => [...queue],
    queue_inventory_scan: ({ barcode, shelfLocation }) => {
      const added = !queue.some((scan) => scan.barcode === barcode);
      if (added) {
        next += 1;
        queue.push({ idempotency_key: `key-${next}`, barcode, scanned_at: "2026-12-27T19:00:00Z", shelf_location: shelfLocation });
      }
      return { added, items: [...queue] };
    },
    remove_inventory_scan: ({ idempotencyKey }) => {
      queue = queue.filter((scan) => scan.idempotency_key !== idempotencyKey);
      return [...queue];
    },
    sync_inventory: () => Promise.reject({ kind: "unconfirmed", sent: 2, confirmed: 1 }),
    lookup_barcode: ({ barcode }) => ({ record_id: "9", barcode, title: "Dom Casmurro", author: "Machado de Assis", call_number: null, status: "available" }),
    upload_book_cover: () => null,
    "plugin:barcode-scanner|check_permissions": () => ({ camera: "prompt" }),
    "plugin:barcode-scanner|request_permissions": () => ({ camera: state.denied ? "denied" : "granted" }),
    "plugin:barcode-scanner|scan": () => new Promise((resolve, reject) => { state.waiting = { resolve, reject }; }),
    "plugin:barcode-scanner|cancel": () => state.waiting?.reject("cancelled"),
    "plugin:barcode-scanner|vibrate": () => undefined,
  };
  window.phone = state;
  window.__TAURI__ = {
    core: {
      async invoke(command, given) {
        state.calls.push([command, given instanceof Map ? "a Map, which Tauri cannot read" : given]);
        return answers[command](given);
      },
    },
  };
}

const browser = await chromium.launch();
try {
  const context = await browser.newContext({ locale: "pt-BR", viewport: { width: 400, height: 800 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(simulate);
  await page.goto(`http://127.0.0.1:${server.address().port}/`);

  const says = (text) => page.getByRole("status").filter({ hasText: text }).waitFor({ timeout: 5000 });
  const press = (name) => page.getByRole("button", { name }).click();
  const calls = (command) =>
    page.evaluate((wanted) => window.phone.calls.filter(([name]) => name === wanted), command);
  const scans = async () => (await calls("plugin:barcode-scanner|scan")).length;
  const cameraOpens = (count) =>
    page.waitForFunction(
      (wanted) => window.phone.calls.filter(([name]) => name.endsWith("|scan")).length === wanted,
      count,
      { timeout: 5000 },
    );
  const show = (content, format) =>
    page.evaluate((reading) => window.phone.waiting.resolve(reading), { content, format });
  const lines = page.getByRole("listitem");

  await says("Pronto");
  assert.equal(await page.getAttribute("html", "lang"), "pt-BR");

  // Inventory with the camera.
  await press("Inventário");
  await page.getByLabel("Estante").fill("800");
  await press("Ler com a câmera");
  await says("não está liberada");
  assert.equal(await scans(), 0);
  await page.evaluate(() => { window.phone.denied = false; });
  await press("Ler com a câmera");
  await cameraOpens(1);
  assert.ok(await page.locator("nav").isHidden());
  const behind = await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor);
  assert.equal(behind, "rgba(0, 0, 0, 0)", "the camera shows behind the page");
  await show("101", "CODE_39");
  await says("101 na lista. Total: 1");
  await cameraOpens(2);
  await show("101", "CODE_39");
  await says("101 já está na lista");
  await cameraOpens(3);
  await show("https://library.test", "QR_CODE");
  await cameraOpens(4);
  await show("102", "CODABAR");
  await says("102 na lista. Total: 2");
  await cameraOpens(5);
  await press("Parar a câmera");
  await page.locator("nav").waitFor();
  assert.equal(await lines.count(), 2);
  assert.match(await lines.first().innerText(), /102.*\d:\d\d.*800/s);

  // A send that fails keeps the list, and a line can be taken off.
  await press("Enviar a lista (2)");
  await says("confirmou 1 de 2 leituras. A lista continua no celular");
  assert.equal(await lines.count(), 2);
  await press("Retirar 101 da lista");
  await says("101 saiu da lista");
  assert.equal(await lines.count(), 1);

  // A barcode reader types and presses Enter; the field is ready for the next.
  const field = page.getByLabel("Código de barras do exemplar");
  await field.fill("103");
  await field.press("Enter");
  await says("103 na lista");
  assert.equal(await field.inputValue(), "");
  assert.equal(await scans(), 5, "the camera stays closed after the stop");

  // The cover is shown before it is sent.
  await press("Capa");
  await press("Ler com a câmera");
  await cameraOpens(6);
  await show("9788535910000", "EAN_13");
  await says("Encontrado: Dom Casmurro");
  const picture = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
  await page.locator("input[type=file]").setInputFiles({ name: "cover.png", mimeType: "image/png", buffer: picture });
  await page.getByAltText("Capa a enviar").waitFor();
  assert.equal((await calls("upload_book_cover")).length, 0);
  await press("Enviar a capa");
  await says("Capa enviada");
  const [[, sent]] = await calls("upload_book_cover");
  assert.deepEqual(sent, { recordId: "9", photo: picture.toString("base64") });

  assert.deepEqual(errors, []);
  console.log("phone-app: the screens answer as specified");
} finally {
  await browser.close();
  server.close();
}
