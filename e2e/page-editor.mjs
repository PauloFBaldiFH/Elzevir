// SPDX-License-Identifier: GPL-3.0-or-later
// The page editor's blocks in a real Chromium (docs/specs/interface/page-builder.md, items
// 19 to 22, 24 and 25). Expects a running server at ELZEVIR_URL with a staff account
// ELZEVIR_LOGIN / ELZEVIR_PASSWORD that may edit pages. The script saves a page of three
// Text blocks, then opens them one at a time, moves one with Alt+↓, drags another by its
// handle, removes one and takes it back with "Undo", removes another, adds one from the
// "Add block" menu, formats its text with the Markdown bar, and saves: the form
// must post the blocks in the order shown, numbered again. The live preview beside the
// blocks follows what is typed, and its theme changes without the staff page's. Last, a
// Columns block is added, filled and saved.
import { chromium } from "playwright";
import assert from "node:assert/strict";

const base = process.env.ELZEVIR_URL ?? "http://127.0.0.1:8080";
const login = process.env.ELZEVIR_LOGIN ?? "admin";
const password = process.env.ELZEVIR_PASSWORD;
assert.ok(password, "ELZEVIR_PASSWORD is required");
const title = "Opening hours e2e";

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

  // A page of three Text blocks, saved as a draft by the form the server draws.
  await page.goto(`${base}/equipe/conteudo/nova?kind=page`);
  const csrf = await page.inputValue("input[name=csrf]");
  const saved = await page.request.post(`${base}/equipe/conteudo`, {
    form: {
      csrf,
      kind: "page",
      audience: "opac",
      title,
      format: "blocks",
      action: "save",
      "block-1-type": "text",
      "block-1-text": "One",
      "block-2-type": "text",
      "block-2-text": "Two",
      "block-3-type": "text",
      "block-3-text": "Three",
    },
    maxRedirects: 0,
  });
  assert.equal(saved.status(), 303, await saved.text());

  await page.goto(`${base}/equipe/conteudo?tab=pages`);
  await page.getByRole("link", { name: title, exact: true }).first().click();
  await page.waitForSelector(".pb-editor.is-scripted");
  const editUrl = page.url();
  const block = (number) => page.locator(`.pb-edit-block[data-number="${number}"]`);
  const texts = () => page.locator(".pb-edit-block textarea").evaluateAll((fields) => fields.map((f) => `${f.name}=${f.value}`));
  const announced = () => page.locator("#pb-announce").textContent();

  // The live preview draws the blocks in a frame and follows what is typed.
  const frame = page.frameLocator("iframe.pb-preview-frame");
  const previewShows = (expected) =>
    page.waitForFunction((wanted) => {
      const body = document.querySelector("iframe.pb-preview-frame")?.contentDocument?.getElementById("pb-preview-body");
      const shown = [...(body?.querySelectorAll(".pb-text") ?? [])].map((text) => text.textContent.trim());
      return JSON.stringify(shown) === JSON.stringify(wanted);
    }, expected);
  await previewShows(["One", "Two", "Three"]);
  await block(1).locator("textarea").fill("One, typed");
  await previewShows(["One, typed", "Two", "Three"]);
  await block(1).locator("textarea").fill("One");
  await previewShows(["One", "Two", "Three"]);
  const staffTheme = await page.evaluate(() => document.documentElement.dataset.theme ?? "");
  await page.locator("[data-pb-theme=dark]").click();
  assert.equal(await frame.locator("html").getAttribute("data-theme"), "dark");
  assert.equal(await page.evaluate(() => document.documentElement.dataset.theme ?? ""), staffTheme);

  // One block open at a time; a closed block shows the start of its text.
  assert.equal(await page.locator(".pb-edit-block:not(.is-closed)").count(), 1);
  assert.equal(await block(1).locator(".pb-edit-toggle").getAttribute("aria-expanded"), "true");
  assert.equal(await block(2).locator(".pb-edit-summary").textContent(), "Two");
  await block(2).locator(".pb-edit-toggle").click();
  assert.equal(await block(1).getAttribute("class"), "pb-edit-block is-closed");
  assert.equal(await block(2).locator(".pb-edit-toggle").getAttribute("aria-expanded"), "true");

  // Alt+↓ on the first block's heading moves it below the second, and says so.
  await block(1).locator(".pb-edit-toggle").focus();
  await page.keyboard.press("Alt+ArrowDown");
  assert.deepEqual(await texts(), ["block-1-text=Two", "block-2-text=One", "block-3-text=Three"]);
  await page.waitForFunction(() => document.querySelector("#pb-announce")?.textContent !== "");
  assert.equal(await announced(), "Text moved to position 2 of 3.");
  assert.equal(await block(2).locator(".pb-edit-toggle").textContent(), "Block 2: Text");

  // The last block dragged by its handle above the first.
  const handle = block(3).locator(".pb-handle");
  const from = await handle.boundingBox();
  const to = await block(1).boundingBox();
  assert.ok(from && to);
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + 40, to.y + 4, { steps: 12 });
  await page.mouse.up();
  assert.deepEqual(await texts(), ["block-1-text=Three", "block-2-text=Two", "block-3-text=One"]);
  await previewShows(["Three", "Two", "One"]);

  // "Remove" in the "More" menu takes the block away at once; "Undo" brings it back.
  await block(2).locator("details.pb-more summary").click();
  await block(2).locator("button[name=op][value='remove-2']").click();
  assert.deepEqual(await texts(), ["block-1-text=Three", "block-2-text=One"]);
  await page.locator(".pb-undo button").click();
  assert.deepEqual(await texts(), ["block-1-text=Three", "block-2-text=Two", "block-3-text=One"]);
  await block(3).locator("details.pb-more summary").click();
  await block(3).locator("button[name=op][value='remove-3']").click();
  assert.equal(await announced().then(() => page.locator(".pb-undo span").textContent()), "Text removed.");

  // "Add block" after the first block opens a menu of the seven types (the HTML one
  // only for who may write the library's own style); a Text block comes in second,
  // open, with the focus in its text.
  const gap = page.locator(".pb-editor > .pb-add").nth(1);
  await gap.locator("summary").click();
  assert.equal(await gap.locator("[data-pb-add]").count(), 7);
  await gap.locator("[data-pb-add=text]").click();
  assert.equal(await block(2).locator(".pb-edit-toggle").textContent(), "Block 2: Text");
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("name")), "block-2-text");
  await page.keyboard.type("Added");
  assert.deepEqual(await texts(), ["block-1-text=Three", "block-2-text=Added", "block-3-text=Two"]);
  await page.waitForFunction(() => document.querySelector("#pb-announce")?.textContent === "Text added at position 2 of 3.");

  // The Markdown bar writes at the selection and the preview follows; Ctrl+Z takes a
  // button back like typing, and Ctrl+B does what the button does (item 23).
  const added = block(2).locator("textarea");
  await added.selectText();
  await block(2).locator(".md-bar [data-md=bold]").click();
  assert.equal(await added.inputValue(), "**Added**");
  await page.waitForFunction(() =>
    document.querySelector("iframe.pb-preview-frame")?.contentDocument?.querySelector("#pb-preview-body strong")?.textContent === "Added");
  await page.keyboard.press("Control+Z");
  assert.equal(await added.inputValue(), "Added");
  await added.selectText();
  await page.keyboard.press("Control+B");
  assert.equal(await added.inputValue(), "**Added**");
  await page.keyboard.press("Control+Z");
  await block(2).locator(".md-bar [data-md=heading]").click();
  assert.equal(await added.inputValue(), "## Added");
  await page.keyboard.press("Control+Z");
  assert.equal(await added.inputValue(), "Added");
  // A notice (item 31) turns the selection into its text and the preview draws the box.
  await added.selectText();
  await block(2).locator(".md-bar [data-md=notice]").click();
  assert.equal(await added.inputValue(), "> [!NOTE]\n> Added");
  await page.waitForFunction(() =>
    document.querySelector("iframe.pb-preview-frame")?.contentDocument?.querySelector("#pb-preview-body .md-notice-note .md-notice-label")?.textContent === "Note");
  await page.keyboard.press("Control+Z");
  assert.equal(await added.inputValue(), "Added");
  // The bar is one tab stop; the arrow keys move inside it.
  await block(2).locator(".md-bar [data-md=bold]").focus();
  await page.keyboard.press("ArrowRight");
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("data-md")), "italic");

  // Leaving with changes not saved asks first.
  const asks = await page.evaluate(() => {
    const event = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(event);
    return event.defaultPrevented;
  });
  assert.equal(asks, true, "a changed form asks before the page is left");

  // "Save" posts the blocks in the order shown, and asks nothing.
  await Promise.all([page.waitForURL(/\/equipe\/conteudo\?/), page.locator(".form-actions button[name=action][value=save]").click()]);
  await page.goto(editUrl);
  await page.waitForSelector(".pb-editor.is-scripted");
  assert.deepEqual(await texts(), ["block-1-text=Three", "block-2-text=Added", "block-3-text=Two"]);

  // A Columns block (item 30) added after the last block: each cell shows only its kind's
  // fields, the preview draws the cells side by side, and saving keeps them.
  const last = page.locator(".pb-editor > .pb-add").last();
  await last.locator("summary").click();
  await last.locator("[data-pb-add=columns]").click();
  const columns = block(4);
  assert.equal(await columns.locator(".pb-edit-toggle").textContent(), "Block 4: Columns");
  await columns.locator("textarea[name='block-4-cell-1-text']").fill("Left cell");
  await columns.locator("select[name='block-4-cell-2-kind']").selectOption("image");
  assert.equal(await columns.locator("textarea[name='block-4-cell-2-text']").isVisible(), false);
  assert.equal(await columns.locator("input[name='block-4-cell-2-description']").isVisible(), true);
  await columns.locator("select[name='block-4-cell-2-kind']").selectOption("text");
  await columns.locator("textarea[name='block-4-cell-2-text']").fill("Right cell");
  await page.waitForFunction(() => {
    const body = document.querySelector("iframe.pb-preview-frame")?.contentDocument?.getElementById("pb-preview-body");
    const cells = [...(body?.querySelectorAll(".pb-columns .pb-cell") ?? [])].map((cell) => cell.textContent.trim());
    return JSON.stringify(cells) === JSON.stringify(["Left cell", "Right cell"]);
  });
  await Promise.all([page.waitForURL(/\/equipe\/conteudo\?/), page.locator(".form-actions button[name=action][value=save]").click()]);
  await page.goto(editUrl);
  await page.waitForSelector(".pb-editor.is-scripted");
  assert.equal(await page.inputValue("textarea[name='block-4-cell-2-text']"), "Right cell");

  assert.deepEqual(errors, [], "no console errors (CSP, missing assets)");
  console.log("e2e: page editor blocks passed");
} finally {
  await browser.close();
}
