// SPDX-License-Identifier: GPL-3.0-or-later
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.ELZEVIR_URL ?? "http://127.0.0.1:8080";
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const requests = [];
  page.on("request", request => requests.push(new URL(request.url()).pathname));
  // Serve fixture pages alongside the real module to control cache headers and mutations.
  await page.route("**/navigation-test/*", route => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({contentType: "text/html", body: `<!doctype html>
      <title>${path}</title><script src="/static/prefetch.js" defer></script>
      <header></header><main><a href="next">Next</a><a href="last">Last</a>
      <a data-no-prefetch href="skip">Skip</a></main>`});
  });
  await page.goto(base + "/navigation-test/start");
  await page.evaluate(() => {
    window.swaps = 0;
    document.addEventListener("elzevir:navigate", () => window.swaps++);
  });
  await page.getByText("Skip").hover();
  const next = page.getByText("Next");
  await Promise.all([page.waitForResponse("**/navigation-test/next"), next.hover()]);
  await next.click();
  await page.waitForFunction(() => window.swaps === 1);
  assert.equal(await page.title(), "/navigation-test/next");
  await page.goBack();
  await page.waitForFunction(() => window.swaps === 2);
  await page.goForward();
  await page.waitForFunction(() => window.swaps === 3);
  assert.equal(requests.filter(path => path.endsWith("/next")).length, 1);
  const last = page.getByText("Last");
  await Promise.all([page.waitForResponse("**/navigation-test/last"), last.hover()]);
  await page.evaluate(() => fetch("change", {method: "PATCH"}).then(r => r.text()));
  await last.click();
  await page.waitForFunction(() => window.swaps === 4);
  assert.equal(requests.filter(path => path.endsWith("/last")).length, 2);
  assert.ok(!requests.includes("/navigation-test/skip"));
  // What is typed in a form of the staff interface that writes is asked about before it is lost.
  await page.route("**/typed-test/*", route => route.fulfill({contentType: "text/html", body: `<!doctype html>
    <title>${new URL(route.request().url()).pathname}</title><script src="/static/prefetch.js" defer></script>
    <header class="staff-bar"></header><main><a href="next">Next</a>
    <form method="post" action="saved" id="two"><input name="a"><select name="b"><option>1<option>2</select><button>Save</button></form>
    <form method="post" action="saved" id="one"><input name="c"><button>Send</button></form>
    <form method="get" action="found" id="search"><input name="d"><input name="e"><button>Find</button></form>
    <form method="post" action="saved" id="scripted"><input name="f"><input name="g"><button>Keep</button></form>
    <script>document.querySelector("#scripted").addEventListener("submit", event => event.preventDefault());</script></main>`}));
  let asked = 0;
  let leave = false;
  page.on("dialog", dialog => { asked++; return leave ? dialog.accept() : dialog.dismiss(); });
  const open = () => page.goto(base + "/typed-test/start");
  await open();
  await page.fill("#two [name=a]", "typed");
  await page.getByText("Next").click();
  await page.waitForTimeout(300);
  assert.equal(asked, 1, "a link asks before the text is lost");
  assert.equal(await page.inputValue("#two [name=a]"), "typed", "and staying keeps it");
  leave = true;
  await page.getByText("Next").click();
  await page.waitForURL("**/typed-test/next");
  assert.equal(asked, 2);
  // Saving, a single field, a search, and what a script sent itself ask nothing.
  await open();
  await page.fill("#two [name=a]", "typed");
  await page.click("#two button");
  await page.waitForURL("**/typed-test/saved");
  for (const [form, field] of [["one", "c"], ["search", "d"], ["scripted", "f"]]) {
    await open();
    await page.fill(`#${form} [name=${field}]`, "typed");
    if (form === "scripted") await page.click("#scripted button");
    await page.getByText("Next").click();
    await page.waitForURL("**/typed-test/next");
  }
  // Text put back as it was is not lost.
  await open();
  await page.fill("#two [name=a]", "typed");
  await page.fill("#two [name=a]", "");
  await page.getByText("Next").click();
  await page.waitForURL("**/typed-test/next");
  assert.equal(asked, 2, "nothing else asked");
  // A staff page starts with the focus in the right place, loaded whole or exchanged.
  const contents = {
    asked: `<h1>Asked</h1><p role="alert">Refused</p><input id="right" autofocus>`,
    refused: `<h1>Refused</h1><p role="alert">Refused</p><form><input><input id="right" aria-invalid="true"></form>`,
    said: `<h1>Said</h1><p role="status">12 titles</p><p id="right" class="codes-alert" role="status">Saved</p><form><input></form>`,
    operation: `<h1>Operation</h1><p role="status"></p><form><input type="hidden"><select></select><input readonly><input id="right"></form>`,
    marked: `<h1 id="right" data-start>Marked</h1><a href="record">New</a><form><input></form>`,
    record: `<h1 id="right">Record</h1><form><input></form>`,
  };
  const names = Object.keys(contents);
  await page.route("**/focus-test/*", route => {
    const name = new URL(route.request().url()).pathname.split("/").pop();
    return route.fulfill({contentType: "text/html", body: `<!doctype html><title>${name}</title>
      <script src="/static/prefetch.js" defer></script>
      <header class="staff-bar" ${name === "record" ? "" : "data-operation"}></header>
      <main>${contents[name]}${names.map(to => `<a href="${to}">to ${to}</a>`).join(" ")}</main>`});
  });
  const placed = name => page.waitForFunction(title => document.title === title && document.activeElement?.id === "right", name, {timeout: 5000});
  for (const name of names) {
    await page.goto(`${base}/focus-test/${name}`);
    await placed(name);
  }
  for (const name of names) {
    await page.getByText(`to ${name}`).click();
    await placed(name);
  }
  // A list that is whole on its page says its total and is sorted by a heading.
  const lines = [["b", "R$ 1.200,50", "02/03/2026", ""], ["Á", "R$ 90,00", "10/01/2026", ""], ["10", "", "01/12/2025", ""], ["9", "R$ 100,00", "", ""]];
  for (let extra = 0; extra < 6; extra++) lines.push([`z${extra}`, `R$ ${2000 + extra},00`, `0${extra + 1}/05/2026`, ""]);
  const table = (id, rows, attributes = "") => `<table id="${id}" ${attributes}><thead><tr>${["Name", "Price", "Day", "Actions"].map(head => `<th>${head}</th>`).join("")}</tr></thead>
    <tbody>${rows.map(row => `<tr>${row.map(cell => `<td>${cell}</td>`).join("")}</tr>`).join("")}</tbody></table>`;
  const register = (id, count) => `<div id="${id}" data-listed="pelo nome">${"<form><input></form>".repeat(count)}<form class="registry-new"></form></div>`;
  const typed = lines.map(([name]) => [name, "<input type=text>", "", ""]);
  await page.route("**/list-test/*", route => route.fulfill({contentType: "text/html; charset=utf-8", body: `<!doctype html><html lang="pt-BR"><title>lists</title>
    <script src="/static/elzevir-staff.js" defer></script>
    <body><header class="staff-bar" data-list-total="Linhas" data-list-sort="Ordenar"></header><main><h1>Lists</h1>
    ${table("whole", lines)}${table("short", lines.slice(0, 3))}${table("tree", lines, 'data-fixed-order="em árvore"')}
    <form method="post">${table("filled", typed)}</form>
    ${register("register", 10)}${register("few", 9)}
    ${new URL(route.request().url()).pathname.endsWith("paged") ? '<a rel="next" href="?pagina=2">Next</a>' : ""}</main></body></html>`}));
  const column = at => page.locator(`#whole tbody tr td:nth-child(${at})`).allTextContents();
  await page.goto(`${base}/list-test/whole`);
  assert.deepEqual(await page.locator(".list-total").allTextContents(), ["Linhas: 10", "Linhas: 10 · em árvore", "Linhas: 10 · pelo nome"]);
  assert.deepEqual(await page.locator(".sort-heading").allTextContents(), ["Name", "Price", "Day"], "only the whole list is sorted, by the columns that say something");
  assert.deepEqual((await column(1)).slice(0, 4), ["b", "Á", "10", "9"], "it starts in the order of the server");
  await page.click("#whole th:nth-child(1) button");
  assert.deepEqual((await column(1)).slice(0, 4), ["9", "10", "Á", "b"]);
  await page.click("#whole th:nth-child(2) button");
  assert.deepEqual((await column(2)).filter((_, at) => at < 3 || at === 9), ["R$ 90,00", "R$ 100,00", "R$ 1.200,50", ""], "an empty one stays last");
  await page.click("#whole th:nth-child(3) button");
  assert.deepEqual((await column(3)).slice(0, 3), ["01/12/2025", "10/01/2026", "02/03/2026"]);
  await page.click("#whole th:nth-child(3) button");
  const newest = await column(3);
  assert.deepEqual([newest[0], newest[9]], ["06/05/2026", ""]);
  assert.equal(await page.getAttribute("#whole th:nth-child(3)", "aria-sort"), "descending");
  await page.reload();
  assert.deepEqual(await column(3), newest, "the address keeps the order");
  await page.goto(`${base}/list-test/paged`);
  assert.equal(await page.locator(".sort-heading, table + .list-total, .list-total:has(+ table)").count(), 0, "a list in pages is the server's");
} finally {
  await browser.close();
}
