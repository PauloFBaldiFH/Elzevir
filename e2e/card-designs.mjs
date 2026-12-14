// SPDX-License-Identifier: GPL-3.0-or-later
// The card design editor in a real Chromium (docs/specs/circulation/patron-cards.md,
// item 26). Expects a running server at ELZEVIR_URL with a staff account ELZEVIR_LOGIN /
// ELZEVIR_PASSWORD that has the labels and cards permission (given with cataloguing). The
// script opens a new card design, sees the preview follow a change without saving, moves
// an element with its button and with Alt+↓, adds a text, changes the unit and sees the
// lengths converted, removes the barcode and adds it back, drags an element by its handle,
// places elements on the preview by dragging and with the arrow keys, stopping at the
// card's edges (item 52), and saves: the stored design has the elements in the order the
// page showed and the positions placed.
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

  await page.goto(`${base}/equipe/etiquetas/carteirinhas/nova`);
  await page.waitForSelector("form[data-card-design].is-scripted");
  assert.equal(await page.isVisible("button[value=preview]"), false, "the script previews on its own");

  const form = "form[data-card-design]";
  const previewed = async (action) => {
    const before = Number((await page.getAttribute(form, "data-previewed")) ?? 0);
    await action();
    await page.waitForFunction(
      ([selector, count]) => Number(document.querySelector(selector).dataset.previewed ?? 0) > count,
      [form, before],
    );
  };
  // Each element's kind, and a text's first part, in order.
  const kinds = () =>
    page.$$eval(".card-element", (rows) =>
      rows.map((row) => {
        const kind = row.querySelector("input[name$='-kind']").value;
        const part = row.querySelector("select[name$='-part-0']");
        return part ? `${kind}:${part.value}` : kind;
      }),
    );
  const names = () => page.$$eval(".card-element input[name$='-kind']", (inputs) => inputs.map((input) => input.name));

  // A text far to the right is cut off the card: the preview says so.
  await previewed(() => page.fill("input[name=element-0-across]", "200"));
  const warnings = () => page.locator(".print-preview .print-warning").allInnerTexts();
  assert.ok((await warnings()).some((text) => /outside the card/.test(text)), "the element off the card is named");
  await previewed(() => page.fill("input[name=element-0-across]", "3"));
  assert.equal(page.url(), `${base}/equipe/etiquetas/carteirinhas/nova`);
  assert.deepEqual(await kinds(), ["text:full-name", "text:card-number", "barcode"]);

  // "Move down" acts at once and the fields are numbered again.
  await previewed(() => page.click(".card-element:nth-child(1) button[value^=down-]"));
  assert.deepEqual(await kinds(), ["text:card-number", "text:full-name", "barcode"]);
  assert.deepEqual(await names(), ["element-0-kind", "element-1-kind", "element-2-kind"]);
  assert.equal(await page.isVisible(".card-element:nth-child(1) button[value^=up-]"), false);

  // Alt+↓ on a handle moves its element.
  await page.focus(".card-element:nth-child(1) .label-handle");
  await previewed(() => page.keyboard.press("Alt+ArrowDown"));
  assert.deepEqual(await kinds(), ["text:full-name", "text:card-number", "barcode"]);
  assert.match(await page.locator("#card-announce").innerText(), /position 2 of 3/);

  // Adding a text comes back from the server with no part chosen; choose the category.
  await previewed(() => page.click("button[value=add-text]"));
  assert.equal((await kinds()).length, 4);
  await previewed(() => page.selectOption(".card-element:nth-child(4) select[name$='-part-0']", "category"));
  assert.deepEqual(await kinds(), ["text:full-name", "text:card-number", "barcode", "text:category"]);

  // A change of unit writes the lengths again in centimetres.
  await previewed(() => page.selectOption("select[name=unit]", "cm"));
  assert.equal(await page.inputValue("input[name=element-2-down]"), "1.4");
  assert.equal(await page.inputValue("input[name=typed_in]"), "cm");

  // The barcode removed brings its add button back; adding it puts it last.
  assert.equal(await page.isVisible("button[value=add-barcode]"), false);
  await previewed(() => page.click(".card-element:nth-child(3) button[value^=remove-]"));
  assert.deepEqual(await kinds(), ["text:full-name", "text:card-number", "text:category"]);
  await previewed(() => page.click("button[value=add-barcode]"));
  assert.deepEqual(await kinds(), ["text:full-name", "text:card-number", "text:category", "barcode"]);

  // Drag the category above the card number.
  const handle = await page.locator(".card-element:nth-child(3) .label-handle").boundingBox();
  const second = await page.locator(".card-element:nth-child(2)").boundingBox();
  await previewed(async () => {
    await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
    await page.mouse.down();
    await page.mouse.move(handle.x + 4, second.y + 4, { steps: 12 });
    await page.mouse.up();
  });
  assert.deepEqual(await kinds(), ["text:full-name", "text:category", "text:card-number", "barcode"]);

  // On the preview (item 52): the arrow keys move an element by one step of 0.01 cm, with
  // Shift by ten, and selecting it selects its row.
  const handleOf = (index) => `.card-drag-handle[data-index="${index}"]`;
  await page.waitForSelector(handleOf(3));
  assert.match(await page.getAttribute(handleOf(1), "aria-label"), /Element 2: text, Category/);
  assert.equal(await page.isVisible("#card-drag-hint"), true);
  const position = (index) =>
    Promise.all([page.inputValue(`input[name=element-${index}-across]`), page.inputValue(`input[name=element-${index}-down]`)]);
  assert.deepEqual(await position(1), ["0.3", "0.6"]);
  await page.focus(handleOf(1));
  assert.equal(await page.getAttribute(".card-element:nth-child(2)", "class"), "label-element card-element is-selected");
  await previewed(() => page.keyboard.press("ArrowRight"));
  assert.deepEqual(await position(1), ["0.31", "0.6"]);
  await previewed(() => page.keyboard.press("Shift+ArrowDown"));
  assert.deepEqual(await position(1), ["0.31", "0.7"]);
  assert.equal(await page.evaluate(() => document.activeElement?.dataset.index), "1", "the focus stays on the handle");
  // Far to the left and up it stops at the card's corner.
  for (let step = 0; step < 4; step += 1) await page.keyboard.press("Shift+ArrowLeft");
  await previewed(() => page.keyboard.press("Shift+ArrowUp"));
  await previewed(async () => {
    for (let step = 0; step < 14; step += 1) await page.keyboard.press("Shift+ArrowUp");
  });
  assert.deepEqual(await position(1), ["0", "0"]);

  // Dragging the barcode by 10 mm across and 5 mm down, in steps of 0.01 cm.
  const card = await page.locator(".card-drag-layer").boundingBox();
  const perCentimetre = card.width / 8.56;
  const barcode = await page.locator(handleOf(3)).boundingBox();
  const before = (await position(3)).map(Number);
  await previewed(async () => {
    await page.mouse.move(barcode.x + 5, barcode.y + 5);
    await page.mouse.down();
    await page.mouse.move(barcode.x + 5 + perCentimetre, barcode.y + 5 + perCentimetre / 2, { steps: 8 });
    assert.equal(await page.isVisible(`${handleOf(3)} .card-drag-at`), true, "the position shows while dragging");
    await page.mouse.up();
  });
  const after = (await position(3)).map(Number);
  assert.ok(Math.abs(after[0] - before[0] - 1) <= 0.011 && Math.abs(after[1] - before[1] - 0.5) <= 0.011, `${before} -> ${after}`);
  // Dragged far past the card's right and bottom edges it stops on them.
  const moved = await page.locator(handleOf(3)).boundingBox();
  await previewed(async () => {
    await page.mouse.move(moved.x + 5, moved.y + 5);
    await page.mouse.down();
    await page.mouse.move(moved.x + 5 + card.width * 2, moved.y + 5 + card.height * 2, { steps: 8 });
    await page.mouse.up();
  });
  // The last whole step of 0.01 cm on the card, whose size the preview gives in µm.
  const [cardWidth, cardHeight] = (await page.getAttribute(".card-drag-layer", "data-card")).split(" ").map(Number);
  const last = (micrometres) => String(Math.floor(micrometres / 100) / 100);
  assert.deepEqual(await position(3), [last(cardWidth), last(cardHeight)]);
  assert.equal(last(cardWidth), "8.56");
  await previewed(() => page.fill("input[name=element-3-across]", "0.3"));
  await previewed(() => page.fill("input[name=element-3-down]", "1.4"));

  // Saving keeps the order shown and the unit chosen.
  await page.fill("input[name=name]", `Teste de carteirinha ${Date.now()}`);
  await Promise.all([page.waitForURL(/carteirinhas\/\d+\?salvo=1$/), page.click(".currency-buttons button[value=save]")]);
  assert.deepEqual(await kinds(), ["text:full-name", "text:category", "text:card-number", "barcode"]);
  assert.equal(await page.inputValue("input[name=element-2-down]"), "1.1");
  assert.deepEqual(await position(1), ["0", "0"]);

  assert.deepEqual(errors, []);
  console.log("card-designs: ok");
} finally {
  await browser.close();
}
