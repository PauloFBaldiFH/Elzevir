// SPDX-License-Identifier: GPL-3.0-or-later
// The label design editor in a real Chromium (docs/specs/catalog/labels.md, item 49).
// Expects a running server at ELZEVIR_URL with a staff account ELZEVIR_LOGIN /
// ELZEVIR_PASSWORD that has the labels and cards permission (given with cataloguing). The
// script opens a new design, sees the preview follow a change without saving, moves an
// element with its button and with Alt+↓, removes one, adds one, drags one by its handle,
// and saves: the stored design has the elements in the order the page showed.
import { chromium } from "playwright";
import assert from "node:assert/strict";

const base = process.env.ELZEVIR_URL ?? "http://127.0.0.1:8080";
const login = process.env.ELZEVIR_LOGIN ?? "admin";
const password = process.env.ELZEVIR_PASSWORD;
assert.ok(password, "ELZEVIR_PASSWORD is required");

const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  const errors = [];
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("pageerror", (error) => errors.push(error.message));

  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", login);
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);

  await page.goto(`${base}/equipe/etiquetas/desenhos/novo`);
  await page.waitForSelector("form[data-label-design].is-scripted");
  assert.equal(await page.isVisible("button[value=preview]"), false, "the script previews on its own");

  const previewed = async (action) => {
    const form = "form[data-label-design]";
    const before = Number((await page.getAttribute(form, "data-previewed")) ?? 0);
    await action();
    await page.waitForFunction(
      ([selector, count]) => Number(document.querySelector(selector).dataset.previewed ?? 0) > count,
      [form, before],
    );
  };
  // The first part of each element, in order.
  const parts = () =>
    page.$$eval(".label-element", (rows) =>
      rows.map((row) => row.querySelector("select[name$='-part-0']").value),
    );
  const names = () =>
    page.$$eval(".label-element select[name$='-part-0']", (selects) => selects.map((select) => select.name));

  // Text over the barcode: seven elements do not fit, and the warning says so.
  await previewed(() => page.selectOption("select[name=arrangement]", "BIBBAR"));
  const warnings = () => page.locator(".print-preview .print-warning").allInnerTexts();
  assert.ok((await warnings()).some((text) => /does not fit/.test(text)), "the cut text is named");
  assert.equal(page.url(), `${base}/equipe/etiquetas/desenhos/novo`);
  assert.deepEqual(await parts(), ["title", "main-contributor", "isbn", "issn", "item-type", "barcode", "call-number"]);

  // "Move down" acts at once and the fields are numbered again.
  await previewed(() => page.click(".label-element:nth-child(1) button[value^=down-]"));
  assert.deepEqual((await parts()).slice(0, 2), ["main-contributor", "title"]);
  assert.deepEqual((await names()).slice(0, 2), ["element-0-part-0", "element-1-part-0"]);
  assert.equal(await page.isVisible(".label-element:nth-child(1) button[value^=up-]"), false);

  // Alt+↓ on a handle moves its element.
  await page.focus(".label-element:nth-child(1) .label-handle");
  await previewed(() => page.keyboard.press("Alt+ArrowDown"));
  assert.deepEqual((await parts()).slice(0, 2), ["title", "main-contributor"]);
  assert.match(await page.locator("#label-announce").innerText(), /position 2 of 7/);

  // Remove the ISSN and the item type, then add an element and choose the subtitle.
  await previewed(() => page.click(".label-element:nth-child(4) button[value^=remove-]"));
  await previewed(() => page.click(".label-element:nth-child(4) button[value^=remove-]"));
  await previewed(() => page.click("button[value=add]"));
  await previewed(() => page.selectOption(".label-element:nth-child(6) select[name$='-part-0']", "subtitle"));
  assert.deepEqual(await parts(), ["title", "main-contributor", "isbn", "barcode", "call-number", "subtitle"]);

  // Drag the subtitle above the main contributor.
  const handle = await page.locator(".label-element:nth-child(6) .label-handle").boundingBox();
  const second = await page.locator(".label-element:nth-child(2)").boundingBox();
  await previewed(async () => {
    await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
    await page.mouse.down();
    await page.mouse.move(handle.x + 4, second.y + 4, { steps: 12 });
    await page.mouse.up();
  });
  assert.deepEqual(await parts(), ["title", "subtitle", "main-contributor", "isbn", "barcode", "call-number"]);

  // Without the barcode and at 6 points the text fits: the preview no longer warns of it.
  // Saving keeps the order shown.
  await page.fill("input[name=name]", `Teste de arrastar ${Date.now()}`);
  await page.selectOption("select[name=arrangement]", "BIB");
  await page.fill("input[name=size]", "6");
  await page.waitForFunction(() =>
    [...document.querySelectorAll(".print-preview .print-warning")].every((warning) => !/does not fit|não cabe/.test(warning.textContent)),
  );
  await Promise.all([page.waitForURL(/desenhos\/\d+\?salvo=1$/), page.click(".currency-buttons button[value=save]")]);
  assert.deepEqual(await parts(), ["title", "subtitle", "main-contributor", "isbn", "barcode", "call-number"]);

  assert.deepEqual(errors, []);
  console.log("label-designs: ok");
} finally {
  await browser.close();
}
