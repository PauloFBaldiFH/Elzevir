// SPDX-License-Identifier: GPL-3.0-or-later
// Every block type of the page builder built in a real Chromium, once by keyboard alone
// and once by touch alone (docs/specs/interface/page-builder.md; doc 03, task 9.13,
// "done when"). Expects a running server at ELZEVIR_URL with a staff account
// ELZEVIR_LOGIN / ELZEVIR_PASSWORD that may edit pages. Each pass starts from a page of
// one Text block, adds a Hero, Links, Cards, Columns and Showcase block from the "Add
// block" menu, fills what each needs, and saves; the saved page then holds the six types
// in order, and its preview draws each of them.
import { chromium } from "playwright";
import assert from "node:assert/strict";

const base = process.env.ELZEVIR_URL ?? "http://127.0.0.1:8080";
const login = process.env.ELZEVIR_LOGIN ?? "admin";
const password = process.env.ELZEVIR_PASSWORD;
assert.ok(password, "ELZEVIR_PASSWORD is required");

const ADDED = ["hero", "links", "cards", "columns", "showcase"];
const EVERY = ["text", ...ADDED];

/** Signs in and saves a draft page of one Text block; answers the editor's address. */
async function startPage(page, title) {
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", login);
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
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
      "block-1-text": "Intro",
    },
    maxRedirects: 0,
  });
  assert.equal(saved.status(), 303, await saved.text());
  await page.goto(`${base}/equipe/conteudo?tab=pages`);
  const link = page.getByRole("link", { name: title, exact: true }).first();
  const href = await link.getAttribute("href");
  await page.goto(new URL(href, base).toString());
  await page.waitForSelector(".pb-editor.is-scripted");
  return page.url();
}

/** The types of the blocks shown in the editor, in order. */
const types = (page) =>
  page.locator(".pb-editor .pb-edit-block input[type=hidden][name$='-type']").evaluateAll((fields) => fields.map((f) => f.value));

/** The block types the preview draws, in order. */
const previewed = (page) =>
  page.evaluate(() => {
    const body = document.querySelector("iframe.pb-preview-frame")?.contentDocument?.getElementById("pb-preview-body");
    return [...(body?.querySelectorAll(".pb-block") ?? [])].map((block) =>
      [...block.classList].find((name) => name.startsWith("pb-") && name !== "pb-block").slice(3),
    );
  });

/** Waits for the preview to draw the blocks of `wanted`, and no refusal beside it. */
async function previewDraws(page, wanted) {
  await page.waitForFunction((count) => {
    const body = document.querySelector("iframe.pb-preview-frame")?.contentDocument?.getElementById("pb-preview-body");
    const status = document.querySelector("#pb-preview .pb-preview-status")?.textContent ?? "";
    return (body?.querySelectorAll(".pb-block").length ?? 0) === count && status.trim() === "";
  }, wanted.length);
  assert.deepEqual(await previewed(page), wanted);
}

/** Presses Tab until `target` has the focus; the keyboard alone moves through the page. */
async function tabTo(page, target, most = 200) {
  const handle = await target.elementHandle();
  for (let presses = 0; presses < most; presses += 1) {
    if (await handle.evaluate((element) => element === document.activeElement)) {
      return;
    }
    await page.keyboard.press("Tab");
  }
  assert.fail(`Tab never reached ${await handle.evaluate((element) => element.outerHTML.slice(0, 120))}`);
}

/** Tabs to `field` and types `text` into it. */
async function typeInto(page, field, text) {
  await tabTo(page, field);
  await page.keyboard.type(text);
}

/** Builds every block type by keyboard alone. */
async function byKeyboard(browser) {
  const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  const errors = watch(page);
  const editUrl = await startPage(page, `Every block by keyboard e2e ${Date.now()}`);
  for (const [index, kind] of ADDED.entries()) {
    const number = index + 2;
    const gap = page.locator(".pb-editor > .pb-add").last();
    await tabTo(page, gap.locator("summary"));
    await page.keyboard.press("Enter");
    await tabTo(page, gap.locator(`[data-pb-add=${kind}]`));
    await page.keyboard.press("Enter");
    const block = page.locator(`.pb-edit-block[data-number="${number}"]`);
    await block.waitFor();
    await fill(page, block, number, kind, typeInto);
  }
  assert.deepEqual(await types(page), EVERY);
  await previewDraws(page, EVERY);
  const save = page.locator(".form-actions button[name=action][value=save]");
  await tabTo(page, save, 400);
  await Promise.all([page.waitForURL(/\/equipe\/conteudo\?/), page.keyboard.press("Enter")]);
  await page.goto(editUrl);
  await page.waitForSelector(".pb-editor.is-scripted");
  assert.deepEqual(await types(page), EVERY, "saved by keyboard");
  assert.deepEqual(errors, [], "no console errors by keyboard");
  await page.close();
}

/** Builds every block type by touch alone, on a tablet's screen. A phone's is left out:
 * the staff pages' top bar is wider than a phone today, which moves the taps. */
async function byTouch(browser) {
  const context = await browser.newContext({ viewport: { width: 820, height: 1180 }, hasTouch: true });
  const page = await context.newPage();
  const errors = watch(page);
  const editUrl = await startPage(page, `Every block by touch e2e ${Date.now()}`);
  const tapInto = async (_page, field, text) => {
    await field.tap();
    await page.keyboard.type(text);
  };
  for (const [index, kind] of ADDED.entries()) {
    const number = index + 2;
    const gap = page.locator(".pb-editor > .pb-add").last();
    await gap.locator("summary").tap();
    await gap.locator(`[data-pb-add=${kind}]`).tap();
    const block = page.locator(`.pb-edit-block[data-number="${number}"]`);
    await block.waitFor();
    await fill(page, block, number, kind, tapInto);
  }
  assert.deepEqual(await types(page), EVERY);
  await previewDraws(page, EVERY);
  await Promise.all([
    page.waitForURL(/\/equipe\/conteudo\?/),
    page.locator(".form-actions button[name=action][value=save]").tap(),
  ]);
  await page.goto(editUrl);
  await page.waitForSelector(".pb-editor.is-scripted");
  assert.deepEqual(await types(page), EVERY, "saved by touch");
  assert.deepEqual(errors, [], "no console errors by touch");
  await context.close();
}

/** Fills what a new block of `kind` needs before the page can be saved. */
async function fill(page, block, number, kind, enter) {
  const field = (name) => block.locator(`[name='block-${number}-${name}']`);
  switch (kind) {
    case "hero":
      await enter(page, field("title"), "Welcome");
      break;
    case "links":
      await enter(page, field("button-1-label"), "My account");
      await choose(page, field("button-1-kind"), "account", enter);
      break;
    case "cards":
      await enter(page, field("button-1-title"), "Opening hours");
      await enter(page, field("button-1-body"), "Every weekday.");
      break;
    case "columns":
      await enter(page, field("cell-1-text"), "Left");
      await enter(page, field("cell-2-text"), "Right");
      break;
    case "showcase":
      await enter(page, field("heading"), "New on the shelf");
      break;
    default:
      assert.fail(`no block ${kind}`);
  }
}

/** Chooses `value` in a `<select>`: by arrow keys after tabbing to it, or by touch. */
async function choose(page, select, value, enter) {
  if (enter === typeInto) {
    await tabTo(page, select);
    for (let presses = 0; presses < 10 && (await select.inputValue()) !== value; presses += 1) {
      await page.keyboard.press("ArrowDown");
    }
  } else {
    await select.tap();
    await select.selectOption(value);
  }
  assert.equal(await select.inputValue(), value);
}

/** Collects console errors and page errors. The preview is asked for 400 ms after a change
 * and answers 422, saying why, while a block is half filled: on a slow machine it catches
 * the moment between two fields, and the browser logs that answer. Only that one, from that
 * address, is left out; `previewDraws` then requires the finished page to be accepted. */
function watch(page) {
  const errors = [];
  const halfFilled = (m) =>
    m.text().includes("status of 422") && new URL(m.location().url || base).pathname === "/equipe/conteudo/previa";
  page.on("console", (m) => m.type() === "error" && !halfFilled(m) && errors.push(m.text()));
  page.on("pageerror", (error) => errors.push(error.message));
  return errors;
}

const browser = await chromium.launch();
try {
  await byKeyboard(browser);
  await byTouch(browser);
  console.log("e2e: every block type by keyboard and by touch passed");
} finally {
  await browser.close();
}
