// SPDX-License-Identifier: GPL-3.0-or-later
// Browser smoke test (task 0.8): a real Chromium signs in to the staff interface and out.
// Expects a running server at ELZEVIR_URL with a staff account ELZEVIR_LOGIN / ELZEVIR_PASSWORD.
import { checkGuidance } from "./ai-guidance.mjs";
import { chromium } from "playwright";
import assert from "node:assert/strict";

const base = process.env.ELZEVIR_URL ?? "http://127.0.0.1:8080";
const login = process.env.ELZEVIR_LOGIN ?? "admin";
const password = process.env.ELZEVIR_PASSWORD;
assert.ok(password, "ELZEVIR_PASSWORD is required");

const browser = await chromium.launch();
try {
  const context = await browser.newContext();
  const page = await context.newPage();
  const errors = [];
  page.on("console", (m) => {
    if (m.type() !== "error") return;
    // The unsupported condition below intentionally returns 422.
    if (m.location().url === `${base}/equipe/ia/pesquisa` && m.text().includes("status of 422")) return;
    errors.push(m.text());
  });

  await page.goto(`${base}/`);
  assert.equal(await page.locator("h1").textContent(), "Library catalog");

  await page.goto(`${base}/equipe`);
  assert.match(page.url(), /\/equipe\/login$/);

  await page.fill("#login", login);
  await page.fill("#password", "wrong-password");
  await page.click("form.login button[type=submit]");
  assert.equal(await page.locator("[role=alert]").textContent(), "Invalid username or password.");

  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}/equipe`);
  // The staff header arrives by htmx and names the operator; sign-out sits in its menu.
  assert.equal(await page.locator("#staff-bar .user-name").textContent(), login);

  // Help must not submit the search, forward its contents or lose focus on dismissal.
  const search = page.locator("#bar-query");
  const privateText = "<script>private</script>";
  await search.fill(privateText);
  const response = page.waitForResponse(r => r.url().includes("/equipe/ia/ajuda/"));
  await search.press("Alt+i");
  const reply = await response;
  assert.equal(reply.url(), `${base}/equipe/ia/ajuda/search`);
  assert.equal(reply.status(), 200);
  assert.equal(reply.request().method(), "GET");
  assert.equal(reply.request().postData(), null);
  assert.ok(!reply.request().headers().referer);
  const help = page.locator("#staff-help");
  await help.locator(":scope > a").waitFor();
  assert.equal(await help.locator(":scope > a").getAttribute("href"), "/equipe/acervo?advanced=1");
  assert.doesNotMatch(await help.innerText(), /private/);
  // Proposing a search makes no catalog request. Only the reviewed link runs it.
  const input = help.locator("#guided-input");
  await input.fill('by "Mira &in=barcode" about "<img>Rivers" between 1998 and 2000');
  const searches = [];
  page.on("request", req => {
    if (new URL(req.url()).pathname === "/search") searches.push(req.url());
  });
  await input.press("Enter");
  const preview = help.locator(".guided-search");
  const link = preview.locator("a");
  await link.waitFor();
  assert.equal(await preview.locator("li").count(), 3);
  assert.equal(await preview.locator("img").count(), 0);
  assert.deepEqual(searches, []);
  const url = new URL(await link.getAttribute("href"), base);
  assert.equal(url.pathname, "/search");
  assert.deepEqual(url.searchParams.getAll("in"), ["author"]);
  assert.equal(url.searchParams.get("q"), "Mira &in=barcode");
  assert.equal(url.searchParams.get("year_to"), "2000");
  const tooLong = 'by "Mira"' + " ".repeat(512) + ' or "Lake"';
  await input.fill(tooLong);
  assert.equal(await input.inputValue(), tooLong);
  await input.press("Enter");
  assert.ok(await link.isHidden());
  assert.equal(await preview.locator("[role=status]").textContent(), await preview.getAttribute("data-unsupported"));
  await input.fill('by "Mira" or all loans');
  assert.ok(await link.isHidden());
  await preview.locator("button").click();
  await page.waitForFunction(() => {
    const form = document.querySelector(".guided-search");
    return form.querySelector("[role=status]").textContent === form.dataset.unsupported;
  });
  assert.ok(await link.isHidden());
  // Explicit mode only. The smoke institution has no matching catalog record.
  const clues = preview.getByRole("checkbox");
  await clues.check();
  assert.equal(await input.inputValue(), 'by "Mira" or all loans');
  await input.fill("a story about lighthouses");
  const result = page.waitForResponse(r => r.url().endsWith("/equipe/ia/pistas"));
  await input.press("Enter");
  const clueReply = await result;
  assert.equal(clueReply.status(), 200);
  assert.ok(!clueReply.request().headers().referer);
  await preview.getByText(await preview.getAttribute("data-empty")).waitFor();
  assert.ok(await link.isHidden());
  await clues.uncheck();
  assert.equal(await preview.locator("[role=status]").textContent(), "");
  await page.keyboard.press("Escape");
  await help.waitFor({ state: "hidden" });
  assert.equal(await search.inputValue(), privateText);
  assert.ok(await search.evaluate(el => document.activeElement === el));

  await checkIdentifierRows(await context.newPage());

  await checkGuidance(await context.newPage(), base, async () => {
    await page.click("#staff-bar .user-chip");
    await page.click("text=Sign out");
    await page.waitForURL(`${base}/equipe/login`);
  });

  // The deliberate wrong password answers 401; anything else is a real problem.
  const unexpected = errors.filter((e) => !e.includes("status of 401"));
  assert.deepEqual(unexpected, [], "no console errors (CSP, missing assets)");
  console.log("e2e: staff sign-in and sign-out passed");
} finally {
  await browser.close();
}

// The first reply arrives after the second. Each belongs to its own row.
async function checkIdentifierRows(page) {
  await page.goto(`${base}/equipe/acervo`);
  // A family that disappeared between visits must never look like a clean review.
  await page.evaluate(() => sessionStorage.setItem("elzevir-selection", '["w987654321"]'));
  await page.reload();
  const open = page.locator(".selection-identifiers");
  const dialog = page.locator("dialog.identifier-review");
  const stale = page.waitForResponse(r => r.url() === `${base}/equipe/acervo/lote/identificadores`);
  await open.press("Enter");
  const reply = await stale;
  assert.equal(reply.status(), 409);
  assert.deepEqual(reply.request().postDataJSON(), ["w987654321"]);
  assert.ok(!reply.request().headers().referer);
  await dialog.getByRole("status").filter({ hasText: /selection changed/i }).waitFor();
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  assert.ok(await open.evaluate(el => document.activeElement === el));
  await page.click(".selection-clear");

  await page.click('[data-action="new-family"]');
  const field = page.locator('.record-form [data-change="Identifiers"]');
  const add = field.locator('[data-action="add-row"]');
  await add.click();
  await add.click();
  const rows = field.locator(".form-row");
  const first = rows.first().locator('[data-name="value"]');
  const second = rows.last().locator('[data-name="value"]');
  let release;
  const held = new Promise(resolve => { release = resolve; });
  await page.route("**/acervo/isbn?q=85-60342-01-3*", async route => {
    await held;
    await route.continue();
  }, { times: 1 });
  await first.fill("85-60342-01-3");
  await first.press("Tab");
  await second.fill("9788535910668");
  await second.press("Tab");
  await rows.last().getByRole("alert").filter({ hasText: /9788535910667/ }).waitFor();
  release();
  await rows.first().getByRole("alert").filter({ hasText: /856034201X/ }).waitFor();
  assert.equal(await first.inputValue(), "85-60342-01-3");
  assert.equal(await first.getAttribute("aria-invalid"), "true");
  await first.fill("85-60342-01-X");
  assert.equal(await rows.first().locator(".isbn-note").count(), 0);
  await first.press("Tab");
  await rows.first().getByRole("status").waitFor();
  assert.equal(await first.inputValue(), "9788560342013");
  await rows.last().locator('[data-name="kind"]').selectOption("issn");
  assert.equal(await second.getAttribute("aria-invalid"), null);
  assert.equal(await rows.last().locator(".isbn-note").count(), 0);

  const review = page.waitForResponse(r => r.url() === `${base}/equipe/acervo/issn`);
  await second.fill("2434-5610");
  await second.press("Tab");
  const response = await review;
  assert.equal(response.status(), 200);
  assert.equal(response.request().method(), "POST");
  assert.equal(response.request().postData(), "2434-5610");
  assert.ok(!response.request().headers().referer);
  await rows.last().getByRole("alert").filter({ hasText: /2434-561X/ }).waitFor();
  assert.equal(await second.inputValue(), "2434-5610");
  assert.equal(await second.getAttribute("aria-invalid"), "true");
  assert.equal(await first.inputValue(), "9788560342013");
  await second.fill("0000-0000");
  assert.equal(await second.getAttribute("aria-invalid"), null);
  await second.press("Tab");
  await rows.last().getByRole("status").filter({ hasText: /placeholder/ }).waitFor();
  await rows.last().locator('[data-name="kind"]').selectOption("doi");
  assert.equal(await rows.last().locator(".isbn-note").count(), 0);
  await page.close();
}
