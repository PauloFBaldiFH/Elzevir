// SPDX-License-Identifier: GPL-3.0-or-later
// The sheet form's live preview in a real Chromium (docs/specs/catalog/labels.md, item 23).
// Expects a running server at ELZEVIR_URL with a staff account ELZEVIR_LOGIN /
// ELZEVIR_PASSWORD that has the labels and cards permission (given with cataloguing). The
// script opens a new sheet, changes the columns and sees the preview follow without saving,
// moves the left margin far enough for the last column to end past the page and sees the
// warning, then switches the unit to centimetres and sees the lengths converted.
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

  await page.goto(`${base}/equipe/etiquetas/folhas/nova`);
  await page.waitForSelector("form[data-print-sheet].is-scripted");
  assert.equal(await page.isVisible("button[value=preview]"), false, "the script previews on its own");
  const boxes = () => page.locator(".print-preview-drawing .preview-label").count();
  assert.equal(await boxes(), 65);

  const previewed = async (action) => {
    const before = Number((await page.getAttribute("form[data-print-sheet]", "data-previewed")) ?? 0);
    await action();
    await page.waitForFunction(
      (count) => Number(document.querySelector("form[data-print-sheet]").dataset.previewed ?? 0) > count,
      before,
    );
  };

  // Each change redraws the preview without saving.
  await previewed(() => page.fill("input[name=columns]", "3"));
  assert.equal(await boxes(), 39);
  assert.equal(page.url(), `${base}/equipe/etiquetas/folhas/nova`);

  // A grid that ends past the page shows the warning and the marked boxes.
  await previewed(() => page.fill("input[name=left_margin]", "93"));
  assert.match(await page.locator(".print-warning").innerText(), /last column ends 2\.3 mm past/);
  assert.ok((await page.locator(".preview-off").count()) > 0);

  // Changing the unit converts what is shown.
  await previewed(() => page.selectOption("select[name=unit]", "cm"));
  assert.equal(await page.inputValue("input[name=left_margin]"), "9.3");
  assert.equal(await page.inputValue("input[name=label_width]"), "3.81");
  assert.equal(await page.inputValue("input[name=typed_in]"), "cm");
  assert.match(await page.locator(".print-warning").innerText(), /0\.23 cm past/);

  // A sideways page fills its sizes in the unit shown.
  await previewed(() => page.selectOption("select[name=page_size]", "a4-sideways"));
  assert.equal(await page.inputValue("input[name=page_width]"), "29.7");
  assert.equal(await page.locator(".print-warning").count(), 0);

  assert.deepEqual(errors, []);
  console.log("print-sheets: ok");
} finally {
  await browser.close();
}
