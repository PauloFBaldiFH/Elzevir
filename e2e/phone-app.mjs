// SPDX-License-Identifier: GPL-3.0-or-later
// The screens of the phone app (docs/specs/interface/phone-app.md) in a browser, with the app
// behind them simulated and a film of barcodes in the place of the camera, which the app's own
// reader reads: the camera refused, reading in a row, an item shown again, stopping, a failed send that keeps the list, taking a line off, and the cover shown before
// it is sent.
//
// Usage: node phone-app.mjs <dist folder made by trunk>
import assert from "node:assert/strict";
import { closeSync, existsSync, mkdtempSync, openSync, readFileSync, rmSync, writeSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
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

// Code 39, narrow and wide elements ("1" is wide), bar first.
const code39 = {
  0: "000110100", 1: "100100001", 2: "001100001", 3: "101100000", 4: "000110001",
  5: "100110000", 6: "001110000", 7: "000100101", 8: "100100100", 9: "001100100",
  "*": "010010100",
};

// One picture of the film: a label on a gray table, or only the table.
function picture(width, height, code) {
  const light = Buffer.alloc(width * height, 128);
  if (code) {
    const bars = [];
    for (const letter of `*${code}*`) {
      [...code39[letter]].forEach((wide, at) => {
        for (let n = 0; n < (wide === "1" ? 7 : 3); n += 1) bars.push(at % 2 === 0 ? 30 : 225);
      });
      bars.push(225, 225, 225);
    }
    const label = Buffer.from([...Array(40).fill(225), ...bars, ...Array(40).fill(225)]);
    for (let y = height / 3; y < (2 * height) / 3; y += 1) {
      label.copy(light, y * width + Math.floor((width - label.length) / 2));
    }
  }
  return Buffer.concat([light, Buffer.alloc((width * height) / 2, 128)]);
}

// The film repeats: item 101, the table, item 102, the table.
const folder = mkdtempSync(join(tmpdir(), "elzevir-phone-"));
const film = join(folder, "camera.y4m");
const [across, down] = [640, 480];
const file = openSync(film, "w");
writeSync(file, `YUV4MPEG2 W${across} H${down} F10:1 Ip A1:1 C420\n`);
for (const code of ["101", null, "102", null]) {
  const frame = picture(across, down, code);
  for (let n = 0; n < 18; n += 1) {
    writeSync(file, "FRAME\n");
    writeSync(file, frame);
  }
}
closeSync(file);

// What the Rust side answers.
function simulate() {
  const state = { calls: [] };
  let queue = [];
  let next = 0;
  const answers = {
    start: () => ({ base_url: "http://library.test", api_token: null, unit_id: null }),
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

const browser = await chromium.launch({
  // The full browser: the smaller one Playwright starts by default has no camera.
  channel: "chromium",
  args: ["--use-fake-device-for-media-stream", `--use-file-for-fake-video-capture=${film}`],
});
try {
  const context = await browser.newContext({ locale: "pt-BR", viewport: { width: 400, height: 800 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(simulate);
  await page.goto(`http://127.0.0.1:${server.address().port}/`);

  const says = (text, timeout = 5000) =>
    page.getByRole("status").filter({ hasText: text }).waitFor({ timeout });
  const press = (name) => page.getByRole("button", { name }).click();
  const calls = (command) =>
    page.evaluate((wanted) => window.phone.calls.filter(([name]) => name === wanted), command);
  const lines = page.getByRole("listitem");

  await says("Pronto");
  assert.equal(await page.getAttribute("html", "lang"), "pt-BR");

  // Inventory with the camera.
  await press("Inventário");
  await page.getByLabel("Estante").fill("800");
  // Granting only something else refuses the camera.
  await context.grantPermissions(["geolocation"]);
  await press("Ler com a câmera");
  await says("não está liberada");
  await context.grantPermissions(["camera"]);
  await press("Ler com a câmera");
  await says("Aponte a câmera");
  assert.ok(await page.locator("nav").isHidden());
  assert.ok(await page.locator("video").isVisible());
  await page.waitForFunction(() => document.querySelectorAll("li").length === 2, null, { timeout: 15000 });
  await says(/10[12] já está na lista/, 15000);
  await press("Parar a câmera");
  await page.locator("nav").waitFor();
  assert.ok(await page.locator("video").isHidden());
  // The camera is closed, not only hidden.
  await page.waitForFunction(() => document.querySelector("video").srcObject === null, null, { timeout: 5000 });
  const queued = (await calls("queue_inventory_scan")).map(([, given]) => given.barcode);
  assert.deepEqual([...new Set(queued)].sort(), ["101", "102"]);
  assert.ok(queued.every((code, at) => code !== queued[at - 1]), "an item in view counts once");
  assert.equal(await lines.count(), 2);
  assert.match(await lines.first().innerText(), /10[12].*\d:\d\d.*800/s);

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

  // The cover is shown before it is sent.
  await press("Capa");
  await press("Ler com a câmera");
  await says("Encontrado: Dom Casmurro", 15000);
  assert.match(await field.inputValue(), /^10[12]$/);
  assert.ok(await page.locator("video").isHidden(), "one reading closes the camera");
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
  rmSync(folder, { recursive: true });
}
