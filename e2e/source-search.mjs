// SPDX-License-Identifier: GPL-3.0-or-later
// One search of the servers of other catalogs (docs/specs/catalog/copy-cataloging.md,
// items 13 to 15b; roadmap card CC3-01), by keyboard: a server that never answers holds no
// other, Stop closes its connection and keeps what came, and so does leaving the search.
// Then the screen of servers, where one left alone is tried again (items 21a and 21b), and
// one line for the same edition from both.
// Run by source-servers.mjs, over two servers of its own on this computer.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

const FOUND = `<?xml version="1.0"?>
<searchRetrieveResponse xmlns="http://www.loc.gov/zing/srw/"><version>1.2</version><numberOfRecords>1</numberOfRecords>
<records><record><recordSchema>marcxml</recordSchema><recordPacking>xml</recordPacking><recordData>
<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader>
<controlfield tag="008">200101s2020    bl            000 1 por d</controlfield>
<datafield tag="020" ind1=" " ind2=" "><subfield code="a">9780000000002</subfield></datafield>
<datafield tag="245" ind1="1" ind2="2"><subfield code="a">O rio das águas claras</subfield></datafield>
</record></recordData><recordPosition>1</recordPosition></record></records></searchRetrieveResponse>`;

// A server that answers each connection with `answer(socket)`, and its port.
async function listen(answer) {
  const server = createServer((socket) => {
    socket.on("error", () => {});
    answer(socket);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return { server, port: server.address().port };
}

// The same edition, with an author and a subject.
const FULLER = FOUND.replace("</record></recordData>", `<datafield tag="650" ind1=" " ind2="4"><subfield code="a">Rios</subfield></datafield>
<datafield tag="700" ind1="1" ind2=" "><subfield code="a">Prado, Lia</subfield></datafield></record></recordData>`);

function reply(socket, body) {
  const length = Buffer.byteLength(body);
  socket.end(`HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: ${length}\r\nConnection: close\r\n\r\n${body}`);
}

// Another book, by an author, and another edition of it, neither with a number in common.
const authored = (isbn, year) => FOUND.replace("9780000000002", isbn).replace("s2020", `s${year}`)
  .replace("O rio das águas claras", "A ponte de pedra")
  .replace('<datafield tag="245"', '<datafield tag="100" ind1="1" ind2=" "><subfield code="a">Prado, Lia</subfield></datafield>\n<datafield tag="245"');
const EDITIONS = {
  9780000000019: authored("9780000000019", 2001),
  9780000000026: authored("9780000000026", 2015),
  9780000000040: authored("9780000000040", 2024).replace("A ponte de pedra", "A torre de vidro"),
  // A book this server does not have.
  9780000000057: FOUND.replace("<numberOfRecords>1<", "<numberOfRecords>0<").replace(/<records>.*<\/records>/s, ""),
  // With a subject that the first two do not have.
  9780000000033: authored("9780000000033", 2019).replace("</record></recordData>", `<datafield tag="650" ind1=" " ind2="4"><subfield code="a">Pontes</subfield></datafield></record></recordData>`),
};

// Answers one request with the record of the number asked for.
const found = (socket) => socket.once("data", (asked) => {
  const edition = Object.keys(EDITIONS).find((isbn) => asked.includes(isbn));
  reply(socket, EDITIONS[edition] ?? FOUND);
});

async function walk(browser, base, password, silent, quick) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  page.on("dialog", (dialog) => dialog.accept());
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').first().focus();
  await page.keyboard.press("Enter");
  await page.locator('[data-action="draft-open"]').focus();
  await page.keyboard.press("Enter");
  await page.keyboard.type("9780000000002");

  const station = page.locator(".draft-station");
  const answer = (name) => station.locator(".draft-source", { hasText: name }).locator(".draft-answer");
  const lines = station.locator(".draft-lines");
  const status = () => station.locator(".draft-search-state [role=status]").textContent();
  const stop = station.locator('[data-action="draft-stop"]');
  const shows = (locator, text) => locator.filter({ hasText: text }).waitFor();
  // A search whose quick server answered and whose silent one holds its connection.
  const search = async () => {
    const connected = once(silent, "connection");
    await page.keyboard.press("Enter");
    const [socket] = await connected;
    socket.resume();
    await shows(lines, "O rio das águas claras");
    await shows(answer("Silent"), "Searching…");
    assert.equal(await status(), "Searching the servers…");
    assert.ok(await stop.isVisible());
    return { socket, closed: once(socket, "close") };
  };

  // The search ends by itself: the summary counts, and says what to do about the other.
  const first = await search();
  first.socket.destroy();
  await shows(answer("Silent"), "No response: the server closed the connection.");
  await stop.waitFor({ state: "hidden" });
  assert.match(await status(), /^Search finished: 1 of 2 servers answered\. Next step:/);
  assert.equal(await page.evaluate(() => document.activeElement.name), "isbn", "the focus stays in the query");

  // Stop: the connection closes, what came stays, and the focus goes to the first draft.
  // The quick server is not asked for the same thing twice: its answer was kept (item 16).
  const second = await search();
  assert.match(await answer("Quick").textContent(), /Kept answer: the server sent it on/);
  assert.equal(quick.asked, 1);
  await stop.focus();
  await page.keyboard.press("Enter");
  await second.closed;
  await shows(answer("Silent"), "Not answered: the search was stopped.");
  assert.equal(await lines.getByText("O rio das águas claras").count(), 1);
  assert.equal(await status(), "Search stopped. The answers that came stay below.");
  assert.ok(await stop.isHidden());
  const focused = () => page.evaluate(() => document.activeElement.dataset.action);
  assert.equal(await focused(), "draft-approve");

  // By keyboard, Ask again brings the answer of the server itself, and the focus to it.
  await page.keyboard.press("ArrowDown");
  assert.equal(await focused(), "draft-again");
  await page.keyboard.press("Enter");
  await answer("Quick").getByText("Kept answer").waitFor({ state: "detached" });
  await shows(lines, "O rio das águas claras");
  await page.waitForFunction(() => document.activeElement.dataset.action === "draft-approve");
  assert.equal(quick.asked, 2);

  // Going back to the form stops the search too.
  await station.locator('[name="isbn"]').focus();
  const third = await search();
  await station.locator('[data-action="draft-back"]').focus();
  await page.keyboard.press("Enter");
  await third.closed;

  // Silent for the third time in a row, it is left alone from the next search on.
  await page.locator('[data-action="draft-open"]').focus();
  await page.keyboard.press("Enter");
  await station.locator('[name="isbn"]').fill("9780000000002");
  for (const _ of ["second", "third"]) {
    const next = await search();
    next.socket.destroy();
    await shows(answer("Silent"), "No response");
    await stop.waitFor({ state: "hidden" });
  }
  await page.keyboard.press("Enter");
  await shows(answer("Silent"), "Not asked:");
  await shows(lines, "O rio das águas claras");
  await stop.waitFor({ state: "hidden" });
  await pasted(page, station);
  // The basic record is offered only when nothing was found. Nobody is asked here: the
  // services are not simulated.
  const last = station.locator('[data-action="draft-last"]');
  assert.ok(await last.isHidden());
  await station.locator('[name="isbn"]').fill("9780000000057");
  await station.locator('[name="isbn"]').press("Enter");
  await last.waitFor();
  await tryNow(page, base, silent);
  await oneLine(page, base, silent);
  silent.on("connection", found);
  await intoTheCatalog(page, base);
  await besideTheStored(page, base);
  await onlyTheWork(page, base);
  await page.close();
}

// The address of a record is read by keyboard, apart from the search, and this computer is
// not on the public network (items 34 to 34c).
async function pasted(page, station) {
  const box = station.locator(".draft-by-address");
  await box.locator("summary").focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Tab");
  await page.keyboard.type("127.0.0.1/record");
  await page.keyboard.press("Enter");
  await box.getByText("That is not the address of a page.").waitFor();
  const field = await page.evaluate(() => document.activeElement.name);
  assert.equal(field, "address", "a refusal goes back to the field");
  await page.keyboard.press("Home");
  await page.keyboard.type("http://");
  await page.keyboard.press("Enter");
  await box.getByText("only public ones are read here").waitFor();
  assert.equal(await station.locator(".draft-lines > li").count(), 1, "the lines of the search stay");
}

// The same edition from two servers is one line, the more complete record first, and an
// answer that changes the line takes no focus (items 23 to 24b; roadmap card CC4-01).
async function oneLine(page, base, silent) {
  silent.off("connection", found);
  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').first().focus();
  await page.keyboard.press("Enter");
  await page.locator('[data-action="draft-open"]').focus();
  await page.keyboard.press("Enter");
  // Another number of the same book: neither server has a kept answer for it.
  await page.keyboard.type("0000000002");
  const connected = once(silent, "connection");
  await page.keyboard.press("Enter");
  const [socket] = await connected;
  const asked = once(socket, "data");
  const lines = page.locator(".draft-lines > li");
  await lines.filter({ hasText: "Quick" }).waitFor();
  assert.equal(await lines.count(), 1);
  await page.keyboard.press("ArrowDown");
  const focused = () => page.evaluate(() => document.activeElement.dataset.draft);
  const draft = await focused();
  assert.ok(draft, "the arrow goes to the first line");
  await asked;
  reply(socket, FULLER);
  await lines.getByText("2 records from 2 sources").waitFor();
  assert.equal(await lines.count(), 1);
  assert.match(await lines.locator("> .draft").textContent(), /Silent · Completeness \d+ of 13: 1 contributor, 1 subject/);
  assert.equal(await focused(), draft, "the focus stays on the record it was on");
  assert.ok(await page.evaluate(() => document.activeElement.checkVisibility()), "which can still be seen");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  assert.notEqual(await focused(), draft);
  assert.ok(await focused(), "the arrows walk what represents the line and what is behind it");
}

// Whether the last record brought asked for its Items next: the page remembers it.
let itemsNext = false;

// Brings the record of `isbn` by `key` on its line, and stores the form it fills in. Says
// what the line told of the catalog and what the form told of the record.
async function bring(page, base, isbn, key, items = false) {
  const line = page.locator(".draft-line").first();
  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').first().focus();
  await page.keyboard.press("Enter");
  await page.locator('[data-action="draft-open"]').focus();
  await page.keyboard.press("Enter");
  await page.keyboard.type(isbn);
  await page.keyboard.press("Enter");
  await line.getByText("Prado, Lia").first().waitFor();
  await page.locator('[data-action="draft-stop"]').waitFor({ state: "hidden" });
  await page.keyboard.press("ArrowDown");
  const library = await line.locator(".draft-library").allTextContents();
  await page.keyboard.press(key);
  await page.locator(".draft-note").waitFor();
  const note = await page.locator(".draft-note").textContent();
  await page.waitForFunction(() => document.activeElement.closest(".record-form"));
  const box = page.locator('[name="draft-items"]');
  if (key === "3") assert.equal(await box.count(), 0, "a Work has no Items");
  else assert.equal(await box.isChecked(), itemsNext);
  if (key !== "3" && items !== itemsNext) {
    await box.focus();
    await page.keyboard.press("Space");
    itemsNext = items;
  }
  const stored = page.waitForResponse((answer) => answer.request().method() === "POST");
  await page.keyboard.press("Control+Enter");
  assert.equal((await stored).status(), 201);
  await page.locator(".draft-note").waitFor({ state: "detached" });
  if (items) await page.waitForFunction(() => document.activeElement.closest("elz-item-grid"));
  // The new record has the focus, and not the top of the page (record-creation.md, item 10).
  else await page.waitForFunction(() => document.activeElement.closest("li.family")?.id === location.hash.slice(1).split("/")[0]);
  return { library: library.join(" "), note };
}

// The search index follows the catalog a moment later.
async function indexed(page, base, word, selector) {
  for (let turn = 0; turn < 40; turn += 1) {
    await page.goto(`${base}/equipe/acervo?q=${word}`);
    if (await page.locator(selector).count()) return;
    await page.waitForTimeout(250);
  }
  assert.fail(`the search does not find ${word}`);
}

// 1 brings the whole record; once the catalog has the Work, 2 brings only the Instance of
// another edition into it (items 26a to 27c; roadmap card CC4-02).
async function intoTheCatalog(page, base) {
  const first = await bring(page, base, "9780000000019", "1");
  assert.equal(first.library, "", "the catalog has nothing of it");
  await indexed(page, base, "ponte", ".card-instance");
  const second = await bring(page, base, "9780000000026", "2", true);
  assert.match(second.library, /Same title, author and language:\s*A ponte de pedra/);
  assert.match(second.note, /New Instance of the Work “A ponte de pedra”, which does not change\./);
  await page.goto(`${base}/equipe/acervo?q=ponte`);
  const cards = (level) => page.locator(`.card-${level}`);
  await cards("instance").nth(1).waitFor({ state: "attached" });
  assert.equal(await cards("work").count(), 1, "one Work");
  assert.equal(await cards("instance").count(), 2, "with both editions");
}

// 3 brings only the Work, which the search finds with no Instance, and 2 brings the
// Instance into it when the book comes (item 27e; roadmap card CC4-03).
async function onlyTheWork(page, base) {
  const work = await bring(page, base, "9780000000040", "3");
  assert.match(work.note, /Only the Work is created\./);
  await page.waitForURL(/at=w\d+/);
  const lone = page.locator(".lone-works");
  await indexed(page, base, "torre", ".lone-works");
  assert.match(await lone.textContent(), /One Work with no Instance yet[\s\S]*A torre de vidro/);
  const book = await bring(page, base, "9780000000040", "2");
  assert.match(book.library, /Same title, author and language:\s*A torre de vidro/);
  await indexed(page, base, "torre", ".card-instance");
  assert.equal(await page.locator(".card-work").count(), 1, "still one Work");
}

// The two records side by side, and one part of the record found added to the stored Work
// (items 25 to 25b and 29; roadmap card CC4-03).
async function besideTheStored(page, base) {
  await page.goto(`${base}/equipe/acervo`);
  await page.locator('[data-action="new-family"]').first().focus();
  await page.keyboard.press("Enter");
  await page.locator('[data-action="draft-open"]').focus();
  await page.keyboard.press("Enter");
  await page.keyboard.type("9780000000033");
  await page.keyboard.press("Enter");
  await page.locator('[data-action="draft-compare"]').first().waitFor();
  await page.locator('[data-action="draft-stop"]').waitFor({ state: "hidden" });
  const focused = () => page.evaluate(() => document.activeElement.dataset.action ?? document.activeElement.className);
  while ((await focused()) !== "draft-compare") await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  const shown = page.locator(".draft-comparison");
  await shown.waitFor();
  assert.equal(await focused(), "draft-comparison", "the comparison takes the focus");
  const row = (label) => shown.locator("tbody tr").filter({ has: page.locator("th", { hasText: label }) });
  assert.match(await row("Subjects").textContent(), /Pontes[\s\S]*can be added[\s\S]*Only in the record found/);
  assert.match(await row("Contributions").textContent(), /Equal/);
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.value), "subjects");
  await page.keyboard.press("Space");
  // A mark not added yet is not lost in silence.
  await page.keyboard.press("Escape");
  await shown.getByText("Press Esc again to close").waitFor();
  await shown.getByRole("button", { name: "Add the marked parts to the Work" }).focus();
  await page.keyboard.press("Enter");
  await shown.getByText("Added. What was stored before is still there.").waitFor();
  assert.match(await row("Subjects").textContent(), /Pontes[\s\S]*Pontes[\s\S]*Equal/);
  assert.equal(await shown.locator('[name="part"]').count(), 0, "nothing else to add");
  await page.keyboard.press("Escape");
  await shown.waitFor({ state: "detached" });
  assert.equal(await focused(), "draft-compare", "and the focus goes back to the button");
}

// The screen of servers says who is left alone, and Try now ends it once the server answers
// (items 21a and 21b; roadmap card CC3-02).
async function tryNow(page, base, silent) {
  const follow = async (control) => {
    await control.focus();
    await Promise.all([page.waitForNavigation(), page.keyboard.press("Enter")]);
  };
  await page.goto(`${base}/equipe/admin/servidores`);
  await follow(page.getByRole("link", { name: "1 server is not asked now: see why" }));
  assert.deepEqual(await page.locator(".servers-table tbody th").allTextContents(), ["Silent"]);
  silent.on("connection", found);
  await follow(page.getByRole("button", { name: "Try now: Silent" }));
  const result = await page.evaluate(() => document.activeElement.textContent);
  assert.match(result, /It works\./, "the focus is on the result");
  assert.match(result, /The next search asks this server again\./);
  assert.equal(await page.getByRole("button", { name: "Try now" }).count(), 0);
  await page.locator(".server-health summary").focus();
  await page.keyboard.press("Enter");
  assert.match(await page.locator(".server-health tbody tr").last().textContent(), /^Total0/);
  await page.goto(`${base}/equipe/admin/servidores`);
  assert.equal(await page.getByText("not asked now: see why").count(), 0);
}

/** Walks the search in `browser`, over a library of its own that `serve` starts. */
export async function searchServers(binary, browser, serve, password) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-search-"));
  const asked = { asked: 0 };
  const quick = await listen((socket) => {
    asked.asked += 1;
    found(socket);
  });
  const silent = await listen(() => {});
  writeFileSync(join(dir, "elzevir.lock"), "");
  // Two hosts, so that neither waits for the other.
  writeFileSync(join(dir, "elzevir.toml"), `[[draft_sources]]
name = "Silent"
kind = "sru"
url = "http://127.0.0.1:${silent.port}/sru"
own_network = true
timeout_seconds = 60
[draft_sources.fields]
isbn = "bath.isbn"
[[draft_sources]]
name = "Quick"
kind = "sru"
url = "http://localhost:${quick.port}/sru"
own_network = true
[draft_sources.fields]
isbn = "bath.isbn"
`);
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const { server, base } = await serve(dir);
  try {
    await walk(browser, base, password, silent.server, asked);
  } finally {
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    quick.server.close();
    silent.server.close();
    rmSync(dir, { recursive: true, force: true });
  }
}
