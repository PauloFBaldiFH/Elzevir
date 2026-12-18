// SPDX-License-Identifier: GPL-3.0-or-later
// Requires a disposable institution with vision enabled and a fresh staff session.
// Intercept uploads before they reach the server. Never send real photographs.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.ELZEVIR_URL ?? "http://127.0.0.1:8080";
const password = process.env.ELZEVIR_PASSWORD;
assert.ok(password, "ELZEVIR_PASSWORD is required");
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.goto(base + "/equipe/login");
  await page.fill("#login", process.env.ELZEVIR_LOGIN ?? "admin");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL(base + "/equipe");
  await page.goto(base + "/equipe/acervo");
  await page.locator('[data-action="new-family"]').press("Enter");
  const form = page.locator("form.new-record");
  const draft = form.locator('.form-part input[type="text"]:visible').first();
  await draft.fill("Manual draft");
  const station = form.locator(".photo-station");
  const open = form.locator('[data-action="photo-open"]');
  const read = station.locator('[data-action="photo-read"]');
  const file = station.locator('input[type="file"]');
  const focused = locator => locator.evaluate(el => el === document.activeElement);
  const url = base + "/equipe/acervo/captura/fotos";
  let uploads = 0;
  let hold;
  const pending = new Promise(resolve => { hold = resolve; });
  await page.route(url, async route => {
    if (route.request().method() === "GET") return route.continue();
    uploads++;
    // Hold the first failure until the operator has returned to manual entry.
    if (uploads === 1) return hold(route);
    await route.fulfill({ status: 503 });
  });

  async function submit() {
    const ready = page.waitForResponse(url);
    await open.press("Enter");
    assert.equal((await ready).status(), 204);
    await page.waitForFunction(() => document.activeElement.matches('.photo-station input[type="file"]'));
    await file.setInputFiles({
      name: "fixture.jpg", mimeType: "image/jpeg", buffer: Buffer.from([255, 216, 255, 0]),
    });
    const sent = page.waitForRequest(r => r.url() === url && r.method() === "POST");
    await read.press("Enter");
    await sent;
  }

  await submit();
  assert.ok(await focused(station.locator('[data-action="photo-back"]')), "Back must keep Escape reachable during upload");
  await page.keyboard.press("Escape");
  await station.waitFor({ state: "hidden" });
  await (await pending).fulfill({ status: 503 });
  await page.waitForFunction(() => !document.querySelector('[data-action="photo-read"]').disabled);
  assert.ok(await focused(open));
  assert.equal(await draft.inputValue(), "Manual draft");

  await submit();
  await page.waitForFunction(() => document.activeElement.matches('.photo-station input[type="file"]'));
  assert.equal(await station.getByRole("status").innerText(), await station.getAttribute("data-failed"));
  assert.equal(await file.inputValue(), "");
  await page.keyboard.press("Escape");
  assert.ok(await focused(open));
  assert.equal(await draft.inputValue(), "Manual draft");
  assert.equal(uploads, 2);
  assert.deepEqual(errors, []);
  console.log("e2e: photo capture keyboard recovery passed");
} finally {
  await browser.close();
}
