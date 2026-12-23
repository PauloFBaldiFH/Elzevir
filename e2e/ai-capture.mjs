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

  // Supply evidence locally. Only the access checks below reach the real suggestion route.
  const isbn = "9780306406157";
  const picks = station.locator("[data-picks]");
  const ask = picks.getByRole("button", { name: await picks.getAttribute("data-ask"), exact: true });
  const prepare = picks.getByRole("button", { name: await picks.getAttribute("data-prepare"), exact: true });
  const title = picks.locator('[data-property="title"]');
  const suggest = url + "/review/sugerir";
  await page.route(url, route => route.request().method() === "GET"
    ? route.fulfill({ json: { id: "photo", title: "Photo title", authors: [], isbns: [isbn], lookup: true } })
    : route.fallback());
  await page.route(url + "/photo/isbn/0", route => route.fulfill({ json: {
    isbn, page: "editions", local: [{ title: "Local title", id: 1 }], sources: [],
  } }));
  await page.route(url + "/editions/comparar", route => route.fulfill({ json: {
    comparison: "review", origin: "Local edition", suggest: isbn, fields: [
      { property: "title", name: "Title", photo: ["Photo title"], edition: ["Local title"], status: "Different" },
      { property: "contributions", name: "Contributors", photo: [], edition: [], status: "Missing" },
      { property: "isbns", name: "ISBN", photo: [isbn], edition: [isbn], status: "Same" },
    ],
  } }));

  async function openComparison() {
    await open.press("Enter");
    await station.locator("[data-choices] button").press("Enter");
    await station.locator("[data-candidates] button").press("Enter");
    await title.waitFor();
  }

  async function compare() {
    await openComparison();
    await title.locator("select").selectOption("replace");
    await title.locator("input").fill("Manual replacement");
  }

  async function requestSuggestion(status) {
    const reply = page.waitForResponse(suggest);
    await ask.press("Enter");
    assert.equal((await reply).status(), status);
    if (status !== 429) await ask.waitFor({ state: "detached" });
  }

  async function leaveComparison() {
    page.once("dialog", dialog => dialog.accept());
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    assert.ok(await focused(open));
  }

  const discard = station.locator('[data-action="photo-discard"]');
  const discardUrl = url + "/photo/descartar";
  let discards = 0;
  await page.route(discardUrl, route => {
    discards++;
    return route.fulfill({ status: 503 });
  });

  async function decideDiscard(accept) {
    let message;
    page.once("dialog", dialog => {
      message = dialog.message();
      return accept ? dialog.accept() : dialog.dismiss();
    });
    await discard.press("Enter");
    assert.equal(message, await picks.getAttribute("data-discard"), "Confirm before losing edits");
  }

  await compare();
  await decideDiscard(false);
  assert.ok(await focused(discard));
  assert.equal(await title.locator("input").inputValue(), "Manual replacement");
  // Switching back to the empty option hides the replacement but retains its text.
  await title.locator("select").selectOption("");
  await decideDiscard(false);
  await title.locator("select").selectOption("replace");
  assert.equal(await title.locator("input").inputValue(), "Manual replacement");
  assert.equal(discards, 0);

  const failed = page.waitForResponse(discardUrl);
  await decideDiscard(true);
  assert.equal((await failed).status(), 503);
  await page.waitForFunction(() => !document.querySelector('[data-action="photo-discard"]').disabled);
  assert.equal(discards, 1);
  assert.equal(await title.locator("input").inputValue(), "Manual replacement");
  await title.locator("input").fill("Corrected after failure");

  let finishDiscard;
  const delayedDiscard = new Promise(resolve => { finishDiscard = resolve; });
  await page.route(discardUrl, async route => {
    await delayedDiscard;
    await route.fulfill({ status: 204 });
  }, { times: 1 });
  const sent = page.waitForRequest(discardUrl);
  await decideDiscard(true);
  assert.equal((await sent).method(), "POST");
  assert.ok(await focused(station.locator('[data-action="photo-back"]')));
  assert.ok(await discard.isDisabled());
  await title.locator("input").focus();
  assert.ok(await focused(station.locator('[data-action="photo-back"]')));
  await page.keyboard.press("Escape");
  assert.ok(await focused(open));
  finishDiscard();
  await page.waitForFunction(() => !document.querySelector('[data-action="photo-discard"]').disabled);
  assert.ok(await focused(open));
  assert.equal(await draft.inputValue(), "Manual draft");

  // An untouched comparison can be discarded immediately.
  await openComparison();
  await page.route(discardUrl, route => route.fulfill({ status: 204 }), { times: 1 });
  await discard.press("Enter");
  await file.waitFor();
  assert.ok(await focused(file));
  assert.equal(await station.locator("[data-reading]").getAttribute("data-reading"), "");
  await page.keyboard.press("Escape");
  assert.ok(await focused(open));

  // The wider reading: what neither side has starts left out, and one button takes the
  // rest, except what differs and a language that no edition confirms.
  const wide = (property, photo, edition, more = {}) =>
    ({ property, name: property, photo, edition, status: "-", differs: false, optional: true, suggested: false, ...more });
  const wider = { comparison: "wide", origin: "North source", kinds: [["person", "Person"]],
    languages: [["por", "Portuguese (por)"], ["spa", "Spanish (spa)"]], fields: [
      wide("title", ["Photo title"], ["Source title"], { optional: undefined, differs: true }),
      wide("contributions", [], ["Person · Aster Vale"], { optional: undefined }),
      wide("isbns", [isbn], [isbn], { optional: undefined }),
      wide("edition", ["3ª edição"], []),
      wide("place", [], ["Olinda"]),
      wide("publisher", ["A publisher with a long name, printed whole on the title page"], ["Buriti"], { differs: true }),
      wide("date", ["2008"], ["2008"]),
      wide("extent", ["256 p."], []),
      wide("series", [], []),
      wide("languages", ["Portuguese (por)"], [], { suggested: true }),
    ] };
  async function openWider() {
    await page.route(url + "/editions/comparar", route => route.fulfill({ json: wider }), { times: 1 });
    await openComparison();
  }
  const pick = property => picks.locator(`[data-property="${property}"] > select`);
  await openWider();
  assert.equal(await pick("series").inputValue(), "omit");
  // Nothing was chosen yet, so leaving asks nothing. An unexpected dialog would be dismissed
  // and the comparison would stay.
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  assert.ok(await focused(open));

  await openWider();
  const suggested = await picks.getAttribute("data-suggestion");
  const languageRow = station.locator("[data-comparison] tbody tr").last();
  assert.ok((await languageRow.innerText()).includes(suggested), "A judged language is called a suggestion");
  const agreeing = picks.getByRole("button", { name: await picks.getAttribute("data-agreeing"), exact: true });
  await agreeing.press("Enter");
  const taken = {};
  for (const { property } of wider.fields) taken[property] = await pick(property).inputValue();
  assert.deepEqual(taken, { title: "", contributions: "edition", isbns: "photograph", edition: "photograph",
    place: "edition", publisher: "", date: "photograph", extent: "photograph", series: "omit", languages: "" });
  assert.ok(await focused(pick("title")), "The focus goes to the first property still open");
  assert.ok((await picks.innerText()).includes(await picks.getAttribute("data-remaining")));

  await pick("title").selectOption("photograph");
  await pick("publisher").selectOption("replace");
  await picks.locator('[data-property="publisher"] input').fill("Editora Buriti");
  await pick("languages").selectOption("replace");
  const spoken = picks.locator('[data-property="languages"] div select');
  assert.ok(await focused(spoken), "A language is chosen from the list");
  await spoken.selectOption("spa");
  for (const width of [320, 390, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    // The table scrolls inside its own area.
    const over = await station.evaluate(el => [...el.querySelectorAll("*")]
      .filter(one => !one.closest("[data-values] table") && one.checkVisibility() && one.getBoundingClientRect().right > document.documentElement.clientWidth + 1)
      .map(one => `${one.tagName}.${one.className}`));
    assert.deepEqual(over, [], `Wider than ${width}px`);
  }
  await agreeing.press("Enter");
  assert.ok(await focused(prepare), "Nothing is left open");
  await page.route(url + "/wide/previa", route => route.fulfill({ status: 422 }), { times: 1 });
  const asked = page.waitForRequest(url + "/wide/previa");
  await prepare.press("Enter");
  assert.deepEqual((await asked).postDataJSON(), { choose: { ...taken, title: "photograph",
    publisher: { replace: "Editora Buriti" }, languages: { replace: ["spa"] } } });
  await page.waitForFunction(() => !document.querySelector("[data-picks] select").disabled);
  assert.ok((await picks.innerText()).includes(await picks.getAttribute("data-invalid")));
  await leaveComparison();

  // A late denial from an abandoned comparison must not close the next review.
  await compare();
  let release;
  const delayed = new Promise(resolve => { release = resolve; });
  await page.route(suggest, route => release(route), { times: 1 });
  await ask.press("Enter");
  const abandoned = await delayed;
  await leaveComparison();
  await compare();
  await abandoned.fulfill({ status: 403 });

  for (const status of [429, 503, 409]) {
    // A busy station allows a retry. The other replies consume this opportunity.
    if (status === 409) await compare();
    await page.route(suggest, route => route.fulfill({ status }), { times: 1 });
    await requestSuggestion(status);
    if (status === 429) {
      await page.waitForFunction(() => !document.querySelector("[data-picks] > button").disabled);
      assert.ok(await ask.isEnabled());
    }
    assert.equal(await title.locator("input").inputValue(), "Manual replacement");
    assert.ok(await prepare.isEnabled());
    if (status !== 429) await leaveComparison();
  }

  for (const status of [403, 401]) {
    await compare();
    if (status === 403) {
      await page.route(suggest, route => route.continue({
        headers: { ...route.request().headers(), "x-elzevir-csrf": "stale" },
      }), { times: 1 });
    } else {
      await page.context().clearCookies();
    }
    await requestSuggestion(status);
    const reading = station.locator("[data-reading]");
    assert.ok(await reading.isHidden(), `Reading still visible after ${status}`);
    assert.equal(await reading.getAttribute("data-reading"), "");
    assert.doesNotMatch(await reading.textContent(), /Photo title|Local title|9780306406157/);
    assert.equal(await reading.locator("[data-picks] > *, [data-candidates] > *, tbody > *").count(), 0);
    assert.equal(await station.getByRole("status").innerText(), await station.getAttribute("data-stale"));
    assert.ok(await focused(station.locator('[data-action="photo-back"]')));
    await page.keyboard.press("Escape");
    assert.ok(await focused(open));
    assert.equal(await draft.inputValue(), "Manual draft");
  }
  assert.deepEqual(errors, []);
  console.log("e2e: photo capture keyboard recovery passed");
} finally {
  await browser.close();
}
