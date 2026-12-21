// SPDX-License-Identifier: GPL-3.0-or-later
import assert from "node:assert/strict";

// Use a second tab so the original staff smoke test can sign out normally.
export async function checkGuidance(page, base, signOut) {
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.goto(base + "/equipe");
  const search = page.locator("#bar-query");
  const dialog = page.locator("#staff-help");
  const procedure = dialog.locator(":scope > a");
  const close = dialog.locator(".card-dialog-head button");
  const form = dialog.locator(".guided-search");
  const input = form.locator("textarea");
  const status = form.locator("[role=status]");
  const failed = await dialog.getAttribute("data-failed");
  const filters = base + "/equipe/ia/pesquisa";
  const clues = base + "/equipe/ia/pistas";
  const focused = control => control.evaluate(el => document.activeElement === el);
  await search.fill("Unrelated draft");

  async function submit(url, text, expected) {
    await input.fill(text);
    const response = page.waitForResponse(url);
    await input.press("Enter");
    const reply = await response;
    assert.equal(reply.status(), expected);
    assert.equal(reply.request().postData(), text);
    assert.ok(!reply.request().headers().referer);
    return reply;
  }

  async function denied() {
    await dialog.getByText(failed, { exact: true }).waitFor();
    assert.equal(await form.count(), 0, "discard the request after losing access");
    assert.equal(await dialog.locator("a[href]").count(), 0);
    assert.ok(await focused(close));
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "hidden" });
    assert.ok(await focused(search));
    assert.equal(await search.inputValue(), "Unrelated draft");
  }

  async function checkWaiting() {
    // Hold replies independently of abort to exercise out-of-order completion.
    await page.evaluate(urls => {
      const fetch = window.fetch;
      const calls = [];
      window.heldGuidance = { calls, restore: () => { window.fetch = fetch; } };
      window.fetch = (url, options) => {
        if (!urls.includes(new URL(url, location.href).href)) return fetch(url, options);
        return new Promise(resolve => calls.push({ signal: options.signal, resolve }));
      };
    }, [filters, clues]);
    const submitButton = form.locator("button[type=submit]");
    const stop = form.locator("button[type=button]");
    const mode = form.getByRole("checkbox");
    const aborted = i => page.evaluate(n => window.heldGuidance.calls[n].signal.aborted, i);
    const release = i => page.evaluate(n => {
      window.heldGuidance.calls[n].resolve(Response.json({
        filters: [["Title", "Stale"]], href: "/search?q=stale",
      }));
    }, i);
    try {
      await input.fill('titled "Wind"');
      await input.press("Enter");
      await input.press("Enter");
      await form.evaluate(el => el.requestSubmit());
      assert.equal(await page.evaluate(() => window.heldGuidance.calls.length), 1);
      assert.ok(await submitButton.isDisabled());
      assert.equal(await submitButton.getAttribute("aria-busy"), "true");
      const preparing = await status.textContent();
      assert.ok(preparing && preparing !== await dialog.getAttribute("data-loading"));
      assert.ok((await stop.innerText()).trim());
      await page.keyboard.press("Tab");
      assert.ok(await focused(stop));
      await page.keyboard.press("Enter");
      assert.ok(await aborted(0));
      assert.ok(await focused(input));
      assert.equal(await input.inputValue(), 'titled "Wind"');
      assert.ok(await submitButton.isEnabled());
      assert.ok(await stop.isHidden());
      assert.notEqual(await status.textContent(), preparing);

      await mode.check();
      await input.fill("Wind");
      await submitButton.click();
      const finding = await status.textContent();
      assert.ok(finding && finding !== preparing);
      await release(0);
      assert.equal(await status.textContent(), finding);
      assert.ok(await submitButton.isDisabled());
      await stop.click();
      assert.ok(await aborted(1));
      assert.ok(await focused(input));
      assert.equal(await input.inputValue(), "Wind");
      assert.ok(await mode.isChecked());
      // Editing while the 422 body is being read must discard its feedback too.
      await input.press("Enter");
      await page.evaluate(() => {
        const call = window.heldGuidance.calls[2];
        call.resolve({ status: 422, json: () => new Promise(resolve => { call.finish = resolve; }) });
      });
      await input.fill("Rain");
      assert.ok(await aborted(2));
      assert.equal(await status.textContent(), "");
      await input.press("Enter");
      await mode.uncheck();
      assert.ok(await aborted(3));
      assert.ok(await submitButton.isEnabled());
      assert.ok(await stop.isHidden());
      assert.equal(await submitButton.getAttribute("aria-busy"), null);
      await page.evaluate(() => window.heldGuidance.calls[2].finish({ message: "Stale" }));
      for (const i of [1, 3]) await release(i);
      assert.equal(await status.textContent(), "");
      assert.equal(await form.locator("a[href]").count(), 0);
      // A reply from a closed dialog cannot populate its replacement.
      await input.press("Enter");
      await page.keyboard.press("Escape");
      await form.waitFor({ state: "detached" });
      assert.ok(await aborted(4));
      await search.press("Alt+i");
      await procedure.waitFor();
      await release(4);
      assert.equal(await input.inputValue(), "");
      assert.equal(await status.textContent(), "");
      assert.equal(await form.locator("a[href]").count(), 0);
      assert.equal(await search.inputValue(), "Unrelated draft");
    } finally {
      await page.evaluate(() => {
        window.heldGuidance.restore();
        delete window.heldGuidance;
      });
    }
  }

  await search.press("Alt+i");
  await procedure.waitFor();
  await checkWaiting();
  async function checkChat() {
    const url = base + "/equipe/ia/conversa";
    const toggle = dialog.locator(".chat-toggle");
    const chat = dialog.locator(".catalog-chat");
    const message = chat.locator("textarea");
    const answer = chat.locator("[role=status]");
    const send = async (text, expected) => {
      await message.fill(text);
      const reply = page.waitForResponse(url);
      await message.press("Enter");
      const response = await reply;
      assert.equal(response.status(), expected);
      assert.ok(!response.request().headers().referer);
      return response.request().postDataJSON();
    };
    await input.fill("Unsent filters");
    await toggle.press("Enter");
    assert.ok(await focused(message));
    await send("the second one", 422);
    assert.equal(await message.inputValue(), "the second one");
    // Two public candidates. A follow-up sends no transcript or labels.
    const titles = ["<img src=x>", "Winter wind"];
    const previous = [["1", "11"], ["2", "22"]];
    const choices = titles.map((title, i) => ({
      title, href: "/record/" + previous[i][1], evidence: [["Title", "winter"]],
    }));
    const reply = (context, refs, candidates, details = []) => page.route(url, route => route.fulfill({
      json: { context, previous: refs, candidates, details },
    }), { times: 1 });
    await reply("winter", previous, choices);
    assert.deepEqual(await send("Do you have books about winter?", 200),
      { message: "Do you have books about winter?", context: "", previous: [] });
    await answer.locator("ol a").last().waitFor();
    assert.equal(await answer.locator("img").count(), 0);
    assert.equal(await answer.locator("a").first().textContent(), titles[0]);
    await reply("winter", [previous[1]], [choices[1]]);
    assert.deepEqual(await send("o segundo", 200), { message: "o segundo", context: "winter", previous });
    await answer.locator('a[href="/record/22"]').waitFor();
    assert.equal(await answer.locator("a").count(), 1);
    const more = answer.locator(".chat-more");
    await more.waitFor();
    const prompt = await more.textContent();
    await message.fill("Unsent question");
    assert.ok(await more.isDisabled());
    await message.fill("");
    const details = [["Summary", "<img src=x>"], ["Subjects", "Not recorded"]];
    await reply("winter", [previous[1]], [choices[1]], details);
    const request = page.waitForRequest(url);
    await more.press("Enter");
    assert.deepEqual((await request).postDataJSON(),
      { message: prompt, context: "winter", previous: [previous[1]] });
    await answer.locator("dd").last().waitFor();
    assert.deepEqual(await answer.locator("dd").allTextContents(), details.map(row => row[1]));
    assert.equal(await answer.locator("img").count(), 0);
    assert.ok(await focused(message));
    // A correction can refer to the last selection but cannot reuse its old answer.
    await send("unsupported continuation", 422);
    await answer.locator("dl").waitFor({ state: "detached" });
    assert.equal(await answer.locator("a").count(), 0);
    await page.route(url, route => route.fulfill({ status: 409 }), { times: 1 });
    assert.deepEqual(await send("Who published it?", 409),
      { message: "Who published it?", context: "winter", previous: [previous[1]] });
    await chat.locator(".chat-turns div").first().waitFor({ state: "detached" });
    assert.equal(await answer.locator("a, dl").count(), 0);
    assert.equal(await chat.locator("strong").textContent(), "");
    await chat.locator(".chat-clear").click();
    assert.ok(await focused(message));
    assert.equal(await chat.locator("a, li").count(), 0);
    assert.deepEqual(await send("winter", 200), { message: "winter", context: "", previous: [] });
    await chat.getByText(await form.getAttribute("data-empty")).waitFor();
    // Clearing the chat cancels a pending search even if the transport still replies.
    await page.evaluate(url => {
      const fetch = window.fetch;
      window.fetch = (path, options) => {
        if (new URL(path, location.href).href !== url) return fetch(path, options);
        window.fetch = fetch;
        return new Promise(resolve => {
          window.lateChat = { signal: options.signal, resolve };
        });
      };
    }, url);
    await message.press("Enter");
    await chat.locator(".chat-stop").waitFor();
    await chat.locator(".chat-clear").click();
    assert.ok(await page.evaluate(candidates => {
      window.lateChat.resolve(Response.json({ candidates }));
      return window.lateChat.signal.aborted;
    }, choices));
    assert.equal(await answer.textContent(), "");
    await toggle.click();
    assert.equal(await input.inputValue(), "Unsent filters");
    await toggle.click();
    assert.equal(await message.inputValue(), "");
    await page.route(url, route => route.continue({
      headers: { ...route.request().headers(), "x-elzevir-csrf": "stale" },
    }), { times: 1 });
    await send("winter", 403);
    await denied();
    assert.equal(await chat.count(), 0);
    await search.press("Alt+i");
    await procedure.waitFor();
  }
  await checkChat();

  // Strict years become the inclusive endpoints the OPAC will actually use.
  const preview = form.locator("a");
  for (const [period, key, year] of [
    ["antes de 2000", "year_to", "1999"],
    ["after 2000", "year_from", "2001"],
  ]) {
    await submit(filters, 'by "Mira" ' + period, 200);
    await preview.waitFor();
    assert.equal(await preview.getAttribute("href"), `/search?q=Mira&in=author&${key}=${year}&advanced=1`);
    assert.ok((await status.locator("li").last().innerText()).includes(year));
  }
  await submit(filters, 'sobre "Rios" publicadas 1992–1997', 200);
  await preview.waitFor();
  const interval = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.equal(interval.get("year_from"), "1992");
  assert.equal(interval.get("year_to"), "1997");
  await submit(filters, 'about "Rivers" 1997-1992', 422);
  assert.equal(await form.locator("a[href], li").count(), 0);
  await submit(filters, 'de "Mira" após 1990 e antes de 2000', 200);
  await preview.waitFor();
  const strictYears = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(["year_from", "year_to"].map(key => strictYears.get(key)), ["1991", "1999"]);
  assert.match(await status.innerText(), /1991.*1999/);
  await submit(filters, 'by "Mira" after 1990 and before 1991', 422);
  assert.equal(await form.locator("a[href], li").count(), 0);
  // Show both endpoints before opening the catalog. Never guess the century.
  await submit(filters, 'sobre "Rios" na década de 1990', 200);
  await preview.waitFor();
  const yearsShown = await status.locator("li").last().innerText();
  assert.ok(yearsShown.includes("1990") && yearsShown.includes("1999"));
  const [decadeTab] = await Promise.all([page.waitForEvent("popup"), preview.press("Enter")]);
  const decadeForm = decadeTab.locator("#advanced-form");
  await decadeForm.waitFor();
  assert.equal(await decadeForm.locator("[name=year_from]").inputValue(), "1990");
  assert.equal(await decadeForm.locator("[name=year_to]").inputValue(), "1999");
  await decadeTab.close();
  await submit(filters, 'sobre "Rios" nos anos 90', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  await submit(filters, 'de "Mira" da editora "North" publicadas em "Porto" na série "Tides" desde 2000', 200);
  await preview.waitFor();
  const query = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(["in", "in2", "in3", "in4"].map(key => query.get(key)),
    ["author", "publisher", "place", "series"]);
  assert.equal(query.get("year_from"), "2000");
  const values = await status.locator("li bdi").allTextContents();
  assert.equal(values.length, 5);
  assert.deepEqual(values.slice(0, 4), ["Mira", "North", "Porto", "Tides"]);
  await submit(filters, 'com número de chamada "004.2 M57" de "Mira"', 200);
  await preview.waitFor();
  const shelf = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(["in", "q", "in2", "q2"].map(key => shelf.get(key)),
    ["call-number", "004.2 M57", "author", "Mira"]);
  assert.equal(await status.locator("li bdi").first().textContent(), "004.2 M57");
  await submit(filters, 'call number "004*"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // Keep the prefix visible and never interpret an embedded star as a wildcard.
  await submit(filters, 'com classificação "869.3*" de "Mira"', 200);
  await preview.waitFor();
  const classification = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(["in", "q", "in2", "q2"].map(key => classification.get(key)),
    ["classification", "869.3*", "author", "Mira"]);
  assert.equal(await status.locator("li bdi").first().textContent(), "869.3*");
  await submit(filters, 'classification "86*9"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // A bare alternative must remain an ISSN even though both codes share one field.
  await submit(filters, 'com ISSN "2434-561x" ou "0378 5955" desde 1990', 200);
  await preview.waitFor();
  const serial = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(["in", "q", "in2", "q2", "year_from"].map(key => serial.get(key)),
    ["identifier", "2434-561x", "identifier", "0378 5955", "1990"]);
  await submit(filters, 'issn "2434-561X" or "080442957X"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // Keep the supplied ISBN in the public form. Never drop a bad alternative.
  await submit(filters, 'com ISBN "0-8044-2957-x" de "Mira"', 200);
  await preview.waitFor();
  const isbnQuery = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(["in", "q", "in2", "q2"].map(key => isbnQuery.get(key)),
    ["identifier", "0-8044-2957-x", "author", "Mira"]);
  await submit(filters, 'isbn "080442957X" or "9780804429574"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // Notes also covers summaries. A narrower request cannot reuse this link.
  await submit(filters, 'no resumo ou nas notas "Farol" de "Mira"', 200);
  await preview.waitFor();
  const noteQuery = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(["in", "q", "in2", "q2"].map(key => noteQuery.get(key)),
    ["note", "Farol", "author", "Mira"]);
  await submit(filters, 'in summary "Farol"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // A quoted host title cannot introduce the staff-only host record field.
  const hostTitle = "Faróis &in=host";
  await submit(filters, 'com título "Torre" na obra principal “' + hostTitle + '”', 200);
  await preview.waitFor();
  const hostQuery = new URL(await preview.getAttribute("href"), base).searchParams;
  assert.deepEqual(hostQuery.getAll("in"), ["title"]);
  assert.equal(hostQuery.get("in2"), "host-item");
  assert.equal(hostQuery.get("q2"), hostTitle);
  const [parts] = await Promise.all([page.waitForEvent("popup"), preview.press("Enter")]);
  const hostField = parts.locator('#advanced-form [name=in2]');
  await hostField.waitFor();
  assert.equal(await hostField.inputValue(), "host-item");
  const hostLabel = await hostField.locator("option:checked").textContent();
  assert.ok(hostLabel && (await status.locator("li").nth(1).innerText()).includes(hostLabel));
  await parts.close();
  await submit(filters, 'host record number "42"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // The label and the selected public mode must agree, even on a later row.
  for (const [prefix, mode] of [
    ["com título exato", "exact"],
    ["com título aproximado", "approximate"],
    ["whose title starts with", "start"],
    ["com título que contém a frase", "phrase"],
  ]) {
    await submit(filters, 'by "Mira" ' + prefix + ' “North Wind”', 200);
    await preview.waitFor();
    const title = status.locator("li").nth(1);
    assert.equal(await title.locator("bdi").textContent(), "North Wind");
    const [catalog] = await Promise.all([page.waitForEvent("popup"), preview.click()]);
    const panel = catalog.locator("#advanced-form");
    await panel.waitFor();
    assert.equal(await panel.locator("[name=m]").inputValue(), "all");
    assert.equal(await panel.locator("[name=m2]").inputValue(), mode);
    const label = await panel.locator("[name=m2] option:checked").textContent();
    assert.ok(label && (await title.innerText()).includes(label));
    await catalog.close();
  }
  await submit(filters, 'titled "Wind" titled exactly "North Wind"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // A possible misspelling stays editable. Only its own field uses the approximate mode.
  await submit(filters, 'autor aproximado “Machdo &m=exact” assunto exato “Botânica”', 200);
  await preview.waitFor();
  const [spellings] = await Promise.all([page.waitForEvent("popup"), preview.press("Enter")]);
  const spellingForm = spellings.locator("#advanced-form");
  await spellingForm.waitFor();
  for (const [name, value] of Object.entries({
    in: "author", q: "Machdo &m=exact", m: "approximate", in2: "subject", m2: "exact", q2: "Botânica",
  })) {
    assert.equal(await spellingForm.locator("[name=" + name + "]").inputValue(), value);
  }
  const approximate = await spellingForm.locator("[name=m] option:checked").textContent();
  assert.ok(approximate && (await status.locator("li").first().innerText()).includes(approximate));
  await spellings.close();
  await submit(filters, 'by "Mira" approximate subject "Sea ' + "é".repeat(20) + '"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // The same field and mode apply to both choices. A later author constrains both.
  await submit(filters, 'assunto exato “Rios” ou “Lagos &op2=and” de “Mira” desde 2000', 200);
  await preview.waitFor();
  const [choiceTab] = await Promise.all([page.waitForEvent("popup"), preview.press("Enter")]);
  const choiceForm = choiceTab.locator("#advanced-form");
  await choiceForm.waitFor();
  for (const [name, value] of Object.entries({
    in: "subject", q: "Rios", m: "exact", op2: "or", in2: "subject", m2: "exact",
    q2: "Lagos &op2=and", op3: "and", in3: "author", q3: "Mira", year_from: "2000",
  })) {
    assert.equal(await choiceForm.locator("[name=" + name + "]").inputValue(), value);
  }
  const alternative = await status.locator("li").nth(1).innerText();
  for (const name of ["op2", "m2"]) {
    const label = await choiceForm.locator(`[name=${name}] option:checked`).textContent();
    assert.ok(label && alternative.includes(label));
  }
  await choiceTab.close();
  await submit(filters, 'by "Mira" about "Rivers" or "Lakes"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // Exact headings stay exact after reopening the public form, including exclusions.
  await submit(filters, 'autor exato “Vale, Ana” exceto assunto exato “Rio &m2=all” editora “Lua”', 200);
  await preview.waitFor();
  const [headings] = await Promise.all([page.waitForEvent("popup"), preview.press("Enter")]);
  const formRows = headings.locator("#advanced-form");
  await formRows.waitFor();
  for (const [name, value] of Object.entries({
    in: "author", m: "exact", q: "Vale, Ana", op2: "not", in2: "subject",
    m2: "exact", q2: "Rio &m2=all", in3: "publisher", m3: "all",
  })) {
    assert.equal(await formRows.locator("[name=" + name + "]").inputValue(), value);
  }
  const exactLabel = await formRows.locator("[name=m] option:checked").textContent();
  assert.ok(exactLabel);
  for (const i of [0, 1]) assert.ok((await status.locator("li").nth(i).innerText()).includes(exactLabel));
  await headings.close();
  await submit(filters, 'exact author "Vale" by "Mira"', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  // The preview and the OPAC must agree on both the exclusion and its match mode.
  await submit(filters, 'sobre "Rio" exceto com título exato "Mar &op2=and" de "Mira" desde 2000', 200);
  await preview.waitFor();
  const [results] = await Promise.all([page.waitForEvent("popup"), preview.click()]);
  const panel = results.locator("#advanced-form");
  await panel.waitFor();
  assert.equal(await panel.locator("[name=op2]").inputValue(), "not");
  assert.equal(await panel.locator("[name=m2]").inputValue(), "exact");
  assert.equal(await panel.locator("[name=q2]").inputValue(), "Mar &op2=and");
  assert.equal(await panel.locator("[name=op3]").inputValue(), "and");
  assert.equal(await panel.locator("[name=year_from]").inputValue(), "2000");
  const excluded = await status.locator("li").nth(1).innerText();
  for (const name of ["op2", "m2"]) {
    const label = await panel.locator(`[name=${name}] option:checked`).textContent();
    assert.ok(label && excluded.includes(label));
  }
  await results.close();
  await submit(filters, 'about "Rain" except before 2000', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  const eight = 'pessoa ou família “Vale” instituição “North” de “Mira” sobre “Rivers” editora “East” série “Tides” com título “Water” evento “Forum”';
  await submit(filters, eight + " desde 1998", 200);
  await preview.waitFor();
  assert.equal(await status.locator("li").count(), 9);
  // Verify the actual public form, including the last row, after the operator opens it.
  const [opac] = await Promise.all([page.waitForEvent("popup"), preview.click()]);
  const advanced = opac.locator("#advanced-form");
  await advanced.waitFor();
  assert.deepEqual(await advanced.locator(".advanced-row select[name^=in]").evaluateAll(
    fields => fields.map(field => field.value)),
    ["person", "organization", "author", "subject", "publisher", "series", "title", "meeting"]);
  assert.equal(await advanced.locator("[name=q8]").inputValue(), "Forum");
  assert.equal(await advanced.locator("[name=year_from]").inputValue(), "1998");
  await opac.close();
  await submit(filters, eight + ' publicadas em “Porto”', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  await submit(filters, 'by "Mira" after 2999', 422);
  await status.filter({ hasText: await form.getAttribute("data-unsupported") }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);
  assert.equal(await input.inputValue(), 'by "Mira" after 2999');
  await submit(filters, 'by "Mira"', 200);
  await form.locator("a").waitFor();
  // Exercise the actual server refusal with a stale CSRF header.
  await page.route(filters, route => route.continue({
    headers: { ...route.request().headers(), "x-elzevir-csrf": "stale" },
  }), { times: 1 });
  await submit(filters, 'by "River"', 403);
  await denied();

  // An unexpected procedure reply must not expose an external destination.
  await page.route(base + "/equipe/ia/ajuda/search", route => route.fulfill({
    json: { text: "Untrusted", label: "Other site", href: "//example.invalid/equipe" },
  }), { times: 1 });
  await search.press("Alt+i");
  await denied();

  await search.press("Alt+i");
  await procedure.waitFor();
  await input.fill("Private draft");
  await page.evaluate(() => document.dispatchEvent(new CustomEvent("elzevir:navigate")));
  await dialog.waitFor({ state: "hidden" });
  assert.equal(await dialog.locator("a[href], form").count(), 0);
  assert.equal(await dialog.locator("[role=status]").textContent(), "");

  await search.press("Alt+i");
  await procedure.waitFor();
  assert.equal(await input.inputValue(), "");
  // A bad destination must never turn the response into a link or a preview.
  await page.route(filters, route => route.fulfill({
    json: { filters: [["Title", "Untrusted"]], href: "//example.invalid/search?q=wrong" },
  }), { times: 1 });
  await submit(filters, 'titled "Rain"', 200);
  await status.filter({ hasText: failed }).waitFor();
  assert.equal(await form.locator("a[href], li").count(), 0);

  await form.getByRole("checkbox").check();
  // Correct a missing list item without losing the other clues.
  const malformed = await submit(clues, "serra,,vidro", 422);
  await status.filter({ hasText: (await malformed.json()).message }).waitFor();
  assert.equal(await input.inputValue(), "serra,,vidro");
  await submit(clues, "serra,vidro", 200);
  await form.getByText(await form.getAttribute("data-empty")).waitFor();
  assert.equal(await input.inputValue(), "serra,vidro");
  // Rejected clues stay editable. The server supplies only the failed rule.
  const hints = new Set();
  for (const query of ["sea or sky", "sea and", "one two three four five six seven", "a".repeat(33)]) {
    const reply = await submit(clues, query, 422);
    const { message } = await reply.json();
    assert.ok(message && !message.includes(query));
    await status.filter({ hasText: message }).waitFor();
    assert.equal(await status.textContent(), message);
    assert.equal(await input.inputValue(), query);
    assert.ok(await focused(input));
    assert.equal(await form.locator("a[href], li").count(), 0);
    hints.add(message);
  }
  assert.equal(hints.size, 4);
  const requests = [];
  page.on("request", request => {
    if (request.url() === clues) requests.push(request.postData());
  });
  const tooLong = "🌙".repeat(257);
  await input.fill(tooLong);
  assert.equal(await status.textContent(), "");
  await form.locator("button[type=submit]").click();
  assert.ok((await status.innerText()).includes("256"));
  assert.equal(await input.inputValue(), tooLong);
  assert.deepEqual(requests, []);
  assert.ok(await focused(input));
  await input.fill("sea");
  assert.equal(await status.textContent(), "");
  // Simulate ambiguous results in the empty smoke institution. Only explicit
  // submission may send a second request, checked by the real server.
  const choices = {
    question: "Which title?",
    candidates: [
      { href: "/record/3", title: "Serra de vidro", evidence: [["Title", "serra"]],
        refinement: { word: "vidro", label: "Add “vidro”" } },
      { href: "/record/6", title: "Serra azul", evidence: [["Title", "serra"]],
        refinement: { word: "azul", label: "Add “azul”" } },
      { href: "/record/7", title: "<img> Serra", evidence: [["Title", "serra"]],
        refinement: { word: "more words", label: "<img>" } },
    ],
  };
  await page.route(clues, route => route.fulfill({ json: choices }), { times: 2 });
  const original = "Uma história sobre Serra";
  await submit(clues, original, 200);
  await status.locator("a").first().waitFor();
  assert.equal(await status.locator("img").count(), 0);
  assert.equal(await status.getByRole("button").count(), 2);
  await status.getByRole("button", { name: "Add “azul”" }).press("Enter");
  assert.equal(await input.inputValue(), original + " azul");
  assert.ok(await focused(input));
  assert.equal(await status.locator("button, a").count(), 0);
  assert.deepEqual(requests, [original]);
  await submit(clues, original, 200);
  await status.getByRole("button", { name: "Add “vidro”" }).click();
  assert.equal(await input.inputValue(), original + " vidro");
  assert.ok(await focused(input));
  const fresh = page.waitForResponse(clues);
  await input.press("Enter");
  assert.equal((await fresh).status(), 200);
  await form.getByText(await form.getAttribute("data-empty")).waitFor();
  assert.deepEqual(requests, [original, original, original + " vidro"]);

  // Identical titles keep separate public links and editable clues from the shown names.
  await page.route(clues, route => route.fulfill({ json: {
    candidates: ["Holanda", "Campos"].map((word, i) => ({
      href: "/record/" + (i + 1), title: "Vento de inverno", contributor: word,
      evidence: [["Title", "inverno"]], refinement: { word, label: "Add “" + word + "”" },
    })),
  } }), { times: 1 });
  await submit(clues, "inverno", 200);
  const second = status.locator("li").filter({ hasText: "Campos" });
  await second.waitFor();
  assert.equal(await second.locator("a").getAttribute("href"), "/record/2");
  assert.equal(await second.locator("a").textContent(), "Vento de inverno");
  assert.equal(await second.locator("bdi").last().textContent(), "Campos");
  const sent = requests.length;
  await second.getByRole("button", { name: "Add “Campos”" }).press("Enter");
  assert.equal(await input.inputValue(), "inverno Campos");
  assert.ok(await focused(input));
  assert.equal(await status.locator("button, a").count(), 0);
  assert.equal(requests.length, sent);

  await page.route(clues, route => route.fulfill({ status: 503 }), { times: 1 });
  await submit(clues, "Lighthouse", 503);
  await form.getByText(await form.getAttribute("data-unavailable")).waitFor();
  assert.equal(await input.inputValue(), "Lighthouse");
  await signOut();
  await submit(clues, "Lighthouse", 401);
  await denied();

  assert.deepEqual(errors, []);
  await page.close();
}
