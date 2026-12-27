// SPDX-License-Identifier: GPL-3.0-or-later
// Interlibrary loan (docs/specs/circulation/interlibrary-loan.md; evolution roadmap item
// W6-03): the module switched on and a partner library added, corrected after a refusal,
// found and deleted, then a copy it asks for taken from the first step to the last,
// and what a patron asks for on the OPAC, by keyboard alone, with the focus where the work
// goes on.
//
// Usage: node interlibrary.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node interlibrary.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-interlibrary-password";
const PARTNERS = "/equipe/circulacao/parceiras";
const REQUESTS = "/equipe/circulacao/emprestimo-entre-bibliotecas";
const OWN = "/conta/pedidos-a-outras-bibliotecas";

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-interlibrary-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--circulation"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT INTO branches (id, name) VALUES (1, 'Central')");
  db.exec("INSERT INTO circulation_policies (id, name) VALUES (1, 'Two weeks')");
  db.exec("INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adult', 12)");
  db.exec(`INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires, email)
    VALUES ('000123', 'Fictional', 1, 1, '2026-01-31', '2999-12-31', 'fictional@example.org')`);
  // The patron's password is the one of the account, by its hash.
  db.exec("UPDATE patrons SET password_hash = (SELECT password_hash FROM staff_accounts WHERE login = 'adm')");
  db.exec("INSERT INTO due_notice_preferences (patron_id, kind, digest) SELECT id, 'REQUEST', 0 FROM patrons");
  db.exec("INSERT INTO works (id, title) VALUES (900, 'Our Own Book')");
  db.exec("INSERT INTO instances (id, work_id, title) VALUES (900, 900, 'Our Own Book')");
  db.exec(`INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
    VALUES (900, 900, 'OURS-1', 1, 1, 1)`);
  db.close();
  return dir;
}

async function serve(dir) {
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies"]);
  const base = await new Promise((resolve, reject) => {
    let output = "";
    const read = (chunk) => {
      output += chunk;
      const found = output.match(/listening on (http:\/\/\S+)/);
      if (found) resolve(found[1]);
    };
    server.stdout.on("data", read);
    server.stderr.on("data", read);
    server.on("exit", () => reject(new Error(`the server did not start:\n${output}`)));
  });
  return { server, base };
}

// The element in focus, once the page gave it.
const focused = async (page) => {
  await page.waitForFunction(() => document.activeElement !== document.body);
  return page.evaluate(() => {
    const { name, textContent } = document.activeElement;
    return { name, text: textContent.trim() };
  });
};

async function partners(name, page, base, { enter, said }) {
  assert.equal((await page.goto(base + PARTNERS)).status(), 404, `${name}: off, there is no page`);
  await page.goto(`${base}/equipe/admin/modulos?modulo=interlibrary_loan`);
  await page.getByRole("button", { name: /^Switch on/ }).focus();
  await enter(/feito=interlibrary_loan/);

  // From the hub: with no partner yet, the page starts at the way to add one.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator(`.hub-links a[href="${PARTNERS}"]`).focus();
  await enter(base + PARTNERS);
  assert.equal((await focused(page)).text, "New partner library", `${name}: the first one`);
  await enter(`${base}${PARTNERS}/nova`);
  assert.equal((await focused(page)).name, "nome", `${name}: the form starts at the name`);
  await page.keyboard.type("Fictional Library");
  await page.getByLabel("Days it usually lends for").focus();
  await page.keyboard.type("30");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${PARTNERS}/1`);
  await said("Partner library added.");
  assert.equal((await focused(page)).text, "Fictional Library", `${name}: its page starts at its name`);

  // A second one of the same name is refused, and what was typed stays.
  await page.goto(`${base}${PARTNERS}/nova`);
  assert.equal((await focused(page)).name, "nome", `${name}: ready for the name again`);
  await page.keyboard.type("fictional library");
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "already has this name" }).waitFor();
  assert.equal((await focused(page)).name, "nome", `${name}: refused, at the name`);
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("Another Library");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${PARTNERS}/2`);

  await page.goto(base + PARTNERS);
  assert.equal((await focused(page)).name, "q", `${name}: the list starts at the search`);
  await page.keyboard.type("another");
  await enter((url) => url.searchParams.get("q") === "another");
  await page.getByText("1 partner library", { exact: true }).waitFor();
  await page.getByRole("link", { name: "Another Library" }).focus();
  await enter(`${base}${PARTNERS}/2`);
  await page.getByRole("button", { name: "Delete the partner library" }).focus();
  await enter(base + PARTNERS);
  await said("Partner library deleted.");
  await page.getByRole("link", { name: "Fictional Library" }).focus();
  await enter(`${base}${PARTNERS}/1`);
  await page.getByRole("link", { name: "History", exact: true }).focus();
  await enter(`${base}${PARTNERS}/1/historico`);
  await page.getByText("Added as Fictional Library").waitFor();

}

async function requests(name, page, base, { enter, said }) {
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator(`.hub-links a[href="${REQUESTS}"]`).focus();
  await enter(base + REQUESTS);
  assert.equal((await focused(page)).name, "q", `${name}: the queue starts at the search`);
  await page.getByRole("link", { name: "New request from a partner library" }).focus();
  await enter(`${base}${REQUESTS}/nova?de=parceira`);
  assert.equal((await focused(page)).name, "parceira", `${name}: the form starts at who asks`);
  await page.keyboard.type("Fictional");
  await page.getByLabel("Loan of a book").focus();
  await page.keyboard.press("ArrowDown");
  await page.getByLabel("Title of the book").focus();
  await page.keyboard.type("A Fictional Article");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${REQUESTS}/1`);
  await said("Request saved.");
  assert.equal((await focused(page)).text, "A Fictional Article", `${name}: the page starts at its title`);
  await page.getByText("Copy of an article or chapter").waitFor();

  // Each step is one button, and after it the page starts at the title again.
  for (const [button, state] of [
    ["Approve", "Approved, still to be sent to the partner"],
    ["The copy was delivered", "Delivered"],
  ]) {
    await page.getByRole("button", { name: button, exact: true }).focus();
    await page.keyboard.press("Enter");
    await said(`Done. Now: ${state}.`);
    assert.equal((await focused(page)).text, "A Fictional Article", `${name}: after "${button}"`);
  }
  assert.equal(await page.getByRole("heading", { name: "What to do now" }).count(), 0);
  await page.getByLabel("New comment").focus();
  await page.keyboard.type("Sent by post");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await said("Comment added.");
  await page.getByText("Sent by post").waitFor();

  await page.goto(base + REQUESTS);
  await page.getByRole("link", { name: /^Finished/ }).focus();
  await enter((url) => url.searchParams.get("passo") === "encerrados");
  await page.getByRole("link", { name: "A Fictional Article" }).waitFor();
}

// The book of a partner, from the day it arrives to the day it goes back.
async function arrivals(name, page, base, { enter, said }) {
  await page.goto(`${base}${REQUESTS}/nova`);
  assert.equal((await focused(page)).name, "cartao", `${name}: the form starts at the card`);
  await page.keyboard.type("000123");
  await page.getByLabel("Title of the book").focus();
  await page.keyboard.type("A Borrowed Book");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${REQUESTS}/2`);
  await said("Request saved.");
  await page.getByLabel("Partner library").focus();
  await page.keyboard.type("Fictional");
  await page.getByRole("button", { name: "Write down that it was asked" }).focus();
  await page.keyboard.press("Enter");
  await said("Done. Now:");

  // The staff write to the patron, and what was said stays on the page.
  await page.locator('[name="texto"]').focus();
  await page.keyboard.type("It comes next week");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  assert.equal((await focused(page)).text, "Add it and send it to the patron", `${name}: the second button`);
  await page.keyboard.press("Enter");
  await said("Sent to the patron, and kept among the comments.");
  assert.equal((await focused(page)).text, "A Borrowed Book", `${name}: after the message`);
  await page.getByText("It comes next week").waitFor();

  // What is proposed is taken as it is: only the policy is chosen.
  assert.equal(await page.getByLabel("Barcode", { exact: true }).inputValue(), "ILL-2");
  assert.notEqual(await page.getByLabel("The partner wants it back by").inputValue(), "");
  await page.getByLabel("Circulation policy").focus();
  await page.keyboard.type("Two");
  assert.equal(await page.getByLabel("Tell the patron").first().isChecked(), true, `${name}: told unless unticked`);
  await page.getByRole("button", { name: "The book arrived", exact: true }).focus();
  await page.keyboard.press("Enter");
  await said("Done. Now: The book arrived, waiting for the patron.");
  assert.equal((await focused(page)).text, "A Borrowed Book", `${name}: after the arrival`);
  await phone(name, page, base, [`${REQUESTS}/2`]);

  // Both messages wait to go.
  await page.goto(`${base}/equipe/circulacao/central-de-avisos`);
  await page.getByText("Book from another library arrived").first().waitFor();
  await page.getByText("News of a request to another library").first().waitFor();

  // Read at the return page, it says whose it is, and the field waits for the next one.
  await page.goto(`${base}/equipe/circulacao/devolucao`);
  assert.equal((await focused(page)).name, "barcode", `${name}: the return page starts at the barcode`);
  await page.keyboard.type("ILL-2");
  await page.keyboard.press("Enter");
  await page.getByText("came for the patron of request number 2").first().waitFor();
  assert.equal((await focused(page)).name, "barcode", `${name}: ready for the next one`);

  await page.goto(`${base}${REQUESTS}/2`);
  await page.getByRole("button", { name: "The book was sent back to the partner" }).focus();
  await page.keyboard.press("Enter");
  await said("Done. Now: Sent back to the partner.");
}

// A book of ours, from the day it goes to a partner to the day the desk reads it again.
async function sendings(name, page, base, { said }) {
  await page.goto(`${base}${REQUESTS}/nova?de=parceira`);
  assert.equal((await focused(page)).name, "parceira", `${name}: the form starts at who asks`);
  await page.keyboard.type("Fictional");
  await page.getByLabel("Title of the book").focus();
  await page.keyboard.type("Our Own Book");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}${REQUESTS}/3`);
  await page.getByRole("button", { name: "Approve", exact: true }).focus();
  await page.keyboard.press("Enter");
  await said("Done. Now: Approved, still to be sent to the partner.");

  // A barcode nobody has comes back as it was typed.
  await page.getByLabel("Barcode of our item").focus();
  await page.keyboard.type("OURS-9");
  await page.getByLabel("We want it back by").fill("2999-12-31");
  await page.getByRole("button", { name: "Our book was sent to the partner" }).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("alert").waitFor();
  assert.equal(await page.getByLabel("Barcode of our item").inputValue(), "OURS-9");
  await page.getByLabel("Barcode of our item").focus();
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("OURS-1");
  await page.getByRole("button", { name: "Our book was sent to the partner" }).focus();
  await page.keyboard.press("Enter");
  await said("Done. Now: Our book is with the partner.");
  assert.equal((await focused(page)).text, "Our Own Book", `${name}: after it went`);
  await phone(name, page, base, [`${REQUESTS}/3`]);

  // The page leads to the desk, where the book is read as any other.
  await page.getByRole("link", { name: "Check this book in" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(/devolucao\?codigo=OURS-1/);
  assert.equal((await focused(page)).name, "barcode", `${name}: the desk has the barcode`);
  await page.keyboard.press("Enter");
  await page.getByText("It came back from Fictional Library").first().waitFor();
  assert.equal((await focused(page)).name, "barcode", `${name}: ready for the next one`);
  await page.goto(`${base}${REQUESTS}/3`);
  await page.getByText("Our book came back").first().waitFor();
  assert.equal(await page.getByRole("heading", { name: "What to do now" }).count(), 0);
}

// A patron asks on the OPAC, from a search that found nothing, and gives it up.
async function portal(name, browser, base) {
  const context = await browser.newContext({ viewport: { width: 1100, height: 700 } });
  const page = await context.newPage();
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  const said = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
  await page.goto(`${base}/search?q=${encodeURIComponent("a book nobody has")}`);
  await page.getByRole("link", { name: "Ask another library" }).focus();
  await enter(/\/conta\/entrar\?voltar=/);
  await page.locator('.patron-login-form [name="card"]').focus();
  await page.keyboard.type("000123");
  await page.locator('.patron-login-form [name="password"]').focus();
  await page.keyboard.type(password);
  await enter(/\/conta\/pedidos-a-outras-bibliotecas\/nova\?titulo=/);
  assert.equal((await focused(page)).name, "titulo", `${name}: the form starts at the title`);
  assert.equal(await page.locator('[name="titulo"]').inputValue(), "a book nobody has");
  await page.getByLabel("Message to the library").focus();
  await page.keyboard.type("For a class");
  await page.getByRole("button", { name: "Send the request" }).focus();
  await enter((url) => url.pathname === OWN);
  await said("Request sent.");
  assert.equal((await focused(page)).text, "Requests to other libraries", `${name}: after it was sent`);
  await page.getByText("Waiting for the library to decide").waitFor();

  // What was typed is not lost by a link without a word.
  await page.getByRole("link", { name: "Ask another library" }).focus();
  await enter(`${base}${OWN}/nova`);
  assert.equal((await focused(page)).name, "titulo", `${name}: ready for the title`);
  await page.keyboard.type("Something else");
  const asked = page.waitForEvent("dialog");
  await page.getByRole("link", { name: "Requests to other libraries" }).focus();
  const pressed = page.keyboard.press("Enter");
  const dialog = await asked;
  assert.equal(dialog.type(), "beforeunload", `${name}: asked before it is lost`);
  await dialog.accept();
  await pressed;
  await page.waitForURL(base + OWN);

  // The same again is said first, and sent when confirmed.
  await page.getByRole("link", { name: "Ask another library" }).focus();
  await enter(`${base}${OWN}/nova`);
  assert.equal((await focused(page)).name, "titulo", `${name}: ready for the title`);
  await page.keyboard.type("A Book Nobody Has");
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "seems to be for the same" }).waitFor();
  assert.match((await focused(page)).text, /seems to be for the same/, `${name}: what was found is read first`);
  await page.getByRole("button", { name: "Send anyway" }).focus();
  await enter((url) => url.pathname === OWN);
  await page.getByRole("button", { name: "I no longer want it" }).first().focus();
  await enter((url) => url.searchParams.get("aviso") === "desistencia");
  await said("Noted: you no longer want this request.");
  await page.getByText("Cancelled", { exact: true }).waitFor();

  await page.locator("summary", { hasText: "Change the message to the library" }).focus();
  await page.keyboard.press("Enter");
  await page.getByLabel("Message to the library").focus();
  await page.keyboard.type("Any edition");
  await page.keyboard.press("Tab");
  await enter((url) => url.searchParams.get("aviso") === "nota");
  await page.getByText("Your message: ").waitFor();
  await phone(name, page, base, [OWN, `${OWN}/nova`]);
  await context.close();
}

// The forms and the lists fit a phone.
async function phone(name, page, base, paths) {
  const wide = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 800 });
  for (const path of paths) {
    await page.goto(base + path);
    const over = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    assert.equal(over, false, `${name}: ${path} fits a phone`);
  }
  await page.setViewportSize(wide);
}

async function walk(name, browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  const said = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  await partners(name, page, base, { enter, said });
  await requests(name, page, base, { enter, said });
  await arrivals(name, page, base, { enter, said });
  await sendings(name, page, base, { said });
  await portal(name, browser, base);
  await page.goto(base + REQUESTS);
  await page.getByText("Asked for by the patron on the catalog.").first().waitFor();
  await phone(name, page, base, [PARTNERS, `${PARTNERS}/1`, REQUESTS, `${REQUESTS}/nova`, `${REQUESTS}/1`]);
  await page.close();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(name, browser, base);
    console.log(`${name}: ${PARTNERS}, ${REQUESTS} and ${OWN} passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
