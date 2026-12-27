// SPDX-License-Identifier: GPL-3.0-or-later
// Finding a field in the whole record form (docs/specs/catalog/editing.md, items 64 to 68;
// evolution roadmap item W3-09): the height of the form of a new Work and Instance, its
// index of groups always in view, the keys that go from group to group, and the box that
// goes to a field by its Portuguese label, its English label or its BIBFRAME term. The
// number and the order of the fields stay as the server drew them. The languages of the Work
// are chosen by name (docs/specs/catalog/complete-bibframe.md, items 13 and 27e).
//
// Usage: node record-form-index.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node record-form-index.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
// The form was 22 screens high before (item 64); fonts differ, so the limit leaves room.
const MOST_SCREENS = 8;

async function serve(dir, language) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--lang", language, "--listen", "127.0.0.1:0", "--insecure-cookies"]);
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

/** The field with the focus: its change, its term, its group and its block. */
const focused = (page) =>
  page.evaluate(() => {
    const field = document.activeElement?.closest(".form-field");
    return {
      control: document.activeElement?.className ?? "",
      term: field?.dataset.term,
      group: document.activeElement?.closest(".form-section")?.querySelector(".form-section-heading")?.textContent,
      part: field?.closest(".form-part")?.dataset.part,
    };
  });

/** Whether the control with the focus is in the window and nothing covers it. */
const seen = (page) =>
  page.evaluate(() => {
    const box = document.activeElement.getBoundingClientRect();
    const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
    return document.activeElement.contains(top) || document.activeElement === top;
  });

async function check(name, browser, base, language) {
  const context = await browser.newContext({ viewport: { width: 1366, height: 768 } });
  const page = await context.newPage();
  const portuguese = language === "pt-BR";
  await page.goto(`${base}/equipe/login`);
  await page.fill("[name=login]", "admin");
  await page.fill("[name=password]", password);
  await page.press("[name=password]", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  // "New → New record", from another screen, opens the form in the catalog (item 21a).
  await page.goto(`${base}/equipe/mapa`);
  await page.locator(".bar-new summary").press("Enter");
  await page.locator('.bar-new a[href="/equipe/acervo/nova"]').press("Enter");
  await page.waitForURL(`${base}/equipe/acervo`);
  const form = page.locator(".new-record-panel form.new-record");
  await form.waitFor();
  const box = form.locator(".form-find-box");
  const options = form.locator(".form-find-option");
  const at = `${name} ${language}`;
  const title = `Obra de teste ${at}`;

  // Every field is there and drawn, and the form is not a wall (item 64).
  const size = await form.evaluate((element) => {
    const fields = [...element.querySelectorAll(".form-field")];
    return { fields: fields.length, drawn: fields.filter((field) => field.getClientRects().length).length, screens: element.getBoundingClientRect().height / innerHeight };
  });
  console.log(`${at}: ${size.fields} fields in ${size.screens.toFixed(1)} screens`);
  assert.equal(size.drawn, size.fields, `${at}: a field is hidden`);
  assert.ok(size.screens < MOST_SCREENS, `${at}: the form is ${size.screens} screens high`);

  // It opens on the title of the Work, in view (item 68).
  await page.waitForFunction(() => document.activeElement?.closest(".form-field"));
  assert.equal((await focused(page)).term, "title", `${at}: the first field`);
  assert.ok(await seen(page), `${at}: the title is covered`);

  // The index names the groups in the form's order and marks those with a value (item 65).
  const index = await form.evaluate((element) => ({
    names: [...element.querySelectorAll(".form-index-group > span:first-child")].map((one) => one.textContent),
    groups: [...element.querySelectorAll(".form-section-heading")].map((one) => one.textContent),
    filled: [...element.querySelectorAll(".form-index-group")].map((one) => !one.querySelector(".form-index-filled").hidden),
  }));
  assert.deepEqual(index.names, index.groups, `${at}: the index`);
  assert.equal(index.filled[0], false, `${at}: the title is empty`);
  await page.keyboard.type(title);
  assert.equal(await form.locator(".form-index-filled").first().isVisible(), true, `${at}: the title has a value`);

  // F1 opens, in another tab, the page that says what the field is; the form keeps the focus
  // and what was typed (item 70). The page is the ontology's, so an empty one answers here.
  const explains = await form.locator('.form-field[data-term="title"] .form-term a').first().getAttribute("href");
  assert.ok(explains.startsWith("https://id.loc.gov/ontologies/bibframe"), `${at}: ${explains}`);
  await context.route("https://id.loc.gov/**", (route) => route.fulfill({ contentType: "text/html", body: "<title>A field</title>" }));
  const [opened] = await Promise.all([context.waitForEvent("page"), page.keyboard.press("F1")]);
  await opened.waitForURL(explains);
  await opened.close();
  await page.bringToFront();
  assert.equal((await focused(page)).term, "title", `${at}: F1 keeps the focus`);
  assert.equal(await form.locator('[data-term="title"] input').first().inputValue(), title, `${at}: F1 keeps what was typed`);

  // From group to group, both ways, and the index stays in view (items 65 and 66).
  await page.keyboard.press("Alt+PageDown");
  assert.equal((await focused(page)).group, index.groups[1], `${at}: the next group`);
  for (let group = 2; group < index.groups.length; group += 1) await page.keyboard.press("Alt+PageDown");
  assert.deepEqual([(await focused(page)).group, (await focused(page)).part], [index.groups.at(-1), "instance"], `${at}: the last group`);
  assert.ok(await seen(page), `${at}: the last group is covered`);
  const nav = await form.locator(".form-index").boundingBox();
  assert.ok(nav.y >= 0 && nav.y < 400, `${at}: the index left the window: ${nav.y}`);
  assert.equal(await form.locator('.form-index-group[aria-current="true"]').textContent().then((text) => text.startsWith(index.groups.at(-1))), true, `${at}: the current group`);
  await page.keyboard.press("Alt+PageUp");
  assert.equal((await focused(page)).group, index.groups.at(-2), `${at}: the previous group`);
  await form.locator(".form-index-group").nth(1).click();
  assert.deepEqual([(await focused(page)).group, (await focused(page)).part], [index.groups[1], "work"], `${at}: a click on the index`);

  // To a field by its name: from a text field with Ctrl+/, from a button with / (item 67).
  const go = async (text, term, key) => {
    await page.keyboard.press(key);
    assert.equal((await focused(page)).control, "form-find-box", `${at}: ${key} goes to the box`);
    await page.keyboard.type(text);
    await options.first().waitFor();
    await page.keyboard.press("Enter");
    assert.equal((await focused(page)).term, term, `${at}: "${text}"`);
    assert.ok(await seen(page), `${at}: ${term} is covered`);
  };
  await form.locator('[data-term="title"] input').first().focus();
  await go(portuguese ? "proporcao" : "aspect", "aspectRatio", "Control+/");
  await go("aspect rat", "aspectRatio", "/");
  await go("bf:copyrightDate", "copyrightDate", "/");
  // "+" of the field opens its row, and the row is what the focus goes to.
  await page.keyboard.press("Enter");
  assert.equal(await form.locator('[data-term="copyrightDate"] .form-row').first().isVisible(), true, `${at}: a row`);
  // The same term in the Work and in the Instance: both are listed, each with its block.
  await page.keyboard.press("Control+/");
  await page.keyboard.type("bf:note");
  await options.first().waitFor();
  const places = await options.evaluateAll((all) => all.filter((one) => one.querySelector(".form-term").textContent === "bf:note").map((one) => one.querySelector(".form-find-where").textContent));
  assert.equal(new Set(places).size, 2, `${at}: ${places}`);
  await page.keyboard.press("ArrowDown");
  assert.equal(await options.nth(1).getAttribute("aria-selected"), "true", `${at}: the second option`);
  // Nothing found says so; the first Esc clears the box and keeps the form.
  await box.fill("zzzz");
  assert.notEqual(await form.locator(".form-find-count").textContent(), "", `${at}: no match is said`);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  assert.equal(await box.inputValue(), "", `${at}: Esc clears the box`);
  assert.equal(await form.locator(".form-discard").isVisible(), false, `${at}: Esc asked to discard`);
  assert.equal(await form.locator('[data-term="title"] input').first().inputValue(), title, `${at}: what was typed`);

  // The languages are chosen by name, in the interface's language, and the code is what is
  // sent (complete-bibframe.md, items 13 and 27e).
  await go("bf:language", "language", "Control+/");
  await page.keyboard.press("Enter");
  const languages = form.locator('.form-part[data-part="work"] [data-shape="values"] .form-row select');
  assert.equal(await languages.evaluate((one) => one === document.activeElement), true, `${at}: the new row has the focus`);
  const names = await languages.locator("option").allTextContents();
  assert.ok(names.includes(portuguese ? "Alemão (ger)" : "German (ger)"), `${at}: the names of the languages`);
  await languages.selectOption({ label: portuguese ? "Português (por)" : "Portuguese (por)" });

  // A narrow window: the index is a strip, and no part of the form leaves the window.
  await page.setViewportSize({ width: 700, height: 768 });
  const strip = await form.locator(".form-index").boundingBox();
  assert.ok(strip.width > 400 && strip.height < 160, `${at}: the strip is ${strip.width} by ${strip.height}`);
  const wide = await form.evaluate((element) => [...element.querySelectorAll(".form-field")].filter((one) => one.getBoundingClientRect().right > innerWidth + 1).length);
  assert.equal(wide, 0, `${at}: fields out of the window`);

  // What was typed is what is sent, and the record is made.
  await page.setViewportSize({ width: 1366, height: 768 });
  const [answer] = await Promise.all([
    page.waitForResponse((response) => response.request().method() === "POST" && response.url().includes("/equipe/acervo/nova")),
    form.locator('button[type="submit"]').first().click(),
  ]);
  const body = answer.request().postData();
  assert.ok(body.includes(title), `${at}: the title is not in what was sent: ${body}`);
  assert.equal(answer.status(), 201, `${at}: ${body}`);
  // The language goes as its code, and the block shows it by its name.
  assert.ok(body.includes('"por"'), `${at}: the code is sent: ${body}`);
  await page.getByText(portuguese ? "Português (por)" : "Portuguese (por)").first().waitFor();
  await context.close();
}

const dir = mkdtempSync(join(tmpdir(), "elzevir-form-index-"));
writeFileSync(join(dir, "elzevir.lock"), "");
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
});
try {
  for (const language of ["pt-BR", "en"]) {
    const { server, base } = await serve(dir, language);
    try {
      for (const name of browsers) {
        const browser = await playwright[name].launch();
        try {
          await check(name, browser, base, language);
        } finally {
          await browser.close();
        }
      }
    } finally {
      const gone = new Promise((resolve) => server.once("close", resolve));
      server.removeAllListeners("exit");
      server.kill();
      await gone;
    }
  }
  console.log("record-form-index: ok");
} finally {
  rmSync(dir, { recursive: true, force: true });
}
