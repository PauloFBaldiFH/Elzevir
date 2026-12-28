// SPDX-License-Identifier: GPL-3.0-or-later
// Interlibrary loan (docs/specs/circulation/interlibrary-loan.md; evolution roadmap item
// W6-03): the module switched on and a partner library added, corrected after a refusal,
// found and deleted, then a copy it asks for taken from the first step to the last,
// what a patron asks for on the OPAC, a partner asked by e-mail, and what the system of another
// answers, by keyboard alone, with the focus where the work goes on.
//
// Usage: node interlibrary.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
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

// A mail server of this machine only, which keeps each message it is given.
async function mailServer() {
  const taken = [];
  const server = createServer((socket) => {
    let [rest, message] = ["", null];
    const answer = (text) => socket.write(`${text}\r\n`);
    answer("220 localhost ESMTP");
    socket.on("error", () => {});
    socket.on("data", (chunk) => {
      const lines = (rest + chunk).split("\r\n");
      rest = lines.pop();
      for (const line of lines) {
        if (message !== null) {
          if (line === ".") {
            taken.push(message);
            message = null;
            answer("250 queued");
          } else message += `${line}\n`;
        } else if (/^DATA/i.test(line)) {
          message = "";
          answer("354 go on");
        } else if (/^QUIT/i.test(line)) {
          answer("221 bye");
          socket.end();
        } else answer("250 ok");
      }
    });
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return { server, taken, port: server.address().port };
}

function library(port) {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-interlibrary-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  writeFileSync(
    join(dir, "elzevir.toml"),
    `[notices.email]\nfrom = "library@example.org"\nhost = "127.0.0.1"\nport = ${port}\nsecurity = "none"\n`,
  );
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

// A partner asked by e-mail: chosen by keyboard, the text read, sent, and kept as asked.
async function byMail(name, page, base, { enter, said }, taken) {
  await page.goto(`${base}${PARTNERS}/1`);
  await page.locator('[name="email"]').fill("partner@library.example");
  await page.locator('[name="email"]').press("Enter");
  await said("Partner library saved.");
  await page.goto(`${base}${REQUESTS}/nova`);
  await page.locator('[name="cartao"]').fill("000123");
  await page.locator('[name="titulo"]').fill("A Book by Mail");
  await page.locator('[name="titulo"]').press("Enter");
  await said("Request saved.");
  const request = page.url();
  await page.getByRole("link", { name: "Ask by e-mail" }).focus();
  await enter(`${request}/pedir-por-email`);
  assert.equal((await focused(page)).text, "Ask by e-mail", `${name}: the page starts at its title`);
  const text = await page.locator('[name="texto"]').inputValue();
  assert.match(text, /A Book by Mail/, `${name}: the text says what is asked for`);
  assert.doesNotMatch(text, /Fictional|000123|\{/, `${name}: and not who asked`);
  await phone(name, page, base, [new URL(page.url()).pathname]);

  // With nobody chosen it says so, and keeps what was typed.
  await page.getByLabel("Subject").fill("Can you lend it?");
  await page.getByLabel("Subject").press("Enter");
  await page.getByRole("alert").filter({ hasText: "no partner library was chosen" }).waitFor();
  assert.equal(await page.getByLabel("Subject").inputValue(), "Can you lend it?");
  assert.equal(taken.length, 0, `${name}: nothing went`);
  await page.getByRole("checkbox").focus();
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Send", exact: true }).focus();
  await enter(request);
  await said("Asked by e-mail:");
  assert.equal((await focused(page)).text, "A Book by Mail", `${name}: after sending`);
  await page.getByText("by e-mail to partner@library.example").waitFor();
  assert.equal(taken.length, 1, `${name}: one message`);
  assert.match(taken[0], /Subject: Can you lend it\?/);
}

// A partner asked by its own system, whose address is this machine: nothing goes there, and
// the page says so and keeps what was typed.
async function bySystem(name, page, base, dir, { enter, said }) {
  const system = `${PARTNERS}/1/sistema`;
  await page.goto(`${base}${PARTNERS}/1`);
  await page.getByRole("link", { name: "Its system" }).focus();
  await enter(base + system);
  assert.equal((await focused(page)).text, "Its system", `${name}: the page starts at its title`);
  await page.getByLabel("Address of the system").fill("https://127.0.0.1:1/iso18626");
  await page.getByLabel("Our symbol", { exact: true }).fill("XX-REQ");
  await page.getByLabel("Its symbol", { exact: true }).fill("XX-SUP");
  await page.getByLabel("Account", { exact: true }).fill("fictional");
  await page.getByLabel("Security code").fill("fictional-code");
  await page.getByLabel("Security code").press("Enter");
  await said("System saved.");
  assert.equal(await page.getByLabel("Security code").inputValue(), "", `${name}: the code is not shown`);
  await phone(name, page, base, [system]);

  await page.goto(`${base}${REQUESTS}/nova`);
  await page.locator('[name="cartao"]').fill("000123");
  await page.locator('[name="titulo"]').fill("A Book by System");
  await page.locator('[name="titulo"]').press("Enter");
  await said("Request saved.");
  const request = page.url();
  await page.getByRole("link", { name: "Ask by its system" }).focus();
  await enter(`${request}/pedir-pelo-sistema`);
  assert.equal((await focused(page)).text, "Ask by its system", `${name}: it starts at its title`);
  await phone(name, page, base, [new URL(page.url()).pathname]);
  await page.getByLabel("Note to the library").fill("Careful with it");
  await page.getByRole("checkbox").focus();
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Ask", exact: true }).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "Nothing went to" }).waitFor();
  assert.equal(await page.getByLabel("Note to the library").inputValue(), "Careful with it");
  assert.equal(await page.getByRole("checkbox").isChecked(), true, `${name}: still chosen`);

  // No partner is reached from here, so the number it would have confirmed is written instead.
  await page.goto(request);
  await page.locator('[name="parceira"]').first().selectOption({ index: 1 });
  await page.getByRole("button", { name: "Write down that it was asked" }).focus();
  await page.keyboard.press("Enter");
  await said("Done.");
  const db = new DatabaseSync(join(dir, "elzevir.db"), { timeout: 5000 });
  const number = `${request.split("/").pop()}-fictional`;
  db.prepare("UPDATE interlibrary_asks SET system_number = ? WHERE request_id = ?").run(number, Number(request.split("/").pop()));
  db.close();
  return { request, number };
}

// The system of a partner answers, and the staff sees it, uses it, and says so.
async function answers(name, page, base, { request, number }, { enter, said }) {
  const message = `<ISO18626Message xmlns="http://illtransactions.org/2013/iso18626"><supplyingAgencyMessage>
    <header><timestamp>2026-12-20 10:00:00</timestamp><requestingAgencyRequestId>${number}</requestingAgencyRequestId></header>
    <statusInfo><status>Loaned</status><dueDate>2999-01-20 12:00:00</dueDate></statusInfo>
    <deliveryInfo><itemId>FICTIONAL-9</itemId></deliveryInfo></supplyingAgencyMessage></ISO18626Message>`;
  const answer = await fetch(`${base}/iso18626`, { method: "POST", body: message });
  assert.match(await answer.text(), /<messageStatus>OK</, `${name}: the answer is confirmed`);

  await page.goto(base + REQUESTS);
  const only = page.getByRole("checkbox", { name: "Only with news of a partner that nobody saw" });
  await only.focus();
  await page.keyboard.press("Space");
  await page.locator(".worklist-filter button").focus();
  await enter((url) => url.searchParams.get("novidades") === "1");
  assert.equal(await only.isChecked(), true, `${name}: the filter stays`);
  await page.getByText("News of the partner, not seen yet.").waitFor();
  assert.equal(await page.locator("tbody tr").count(), 1, `${name}: the others are left out`);
  await page.getByRole("link", { name: "A Book by System" }).focus();
  await enter(request);
  assert.equal(await page.locator('[name="codigo"]').inputValue(), "FICTIONAL-9");
  assert.equal(await page.locator('[name="devolver"]').first().inputValue(), "2999-01-20");
  await phone(name, page, base, [new URL(request).pathname]);
  await page.getByRole("button", { name: "Seen", exact: true }).focus();
  await page.keyboard.press("Enter");
  await said("Marked as seen.");
  assert.equal(await page.getByRole("button", { name: "Seen", exact: true }).count(), 0);
}

// The partner is told by its system: what does not go says why, and its button stays.
async function told(name, page, { request }) {
  await page.goto(request);
  assert.equal(await page.getByRole("checkbox", { name: /^Tell by the system: / }).first().isChecked(), true, `${name}: with the step`);
  const where = page.getByRole("button", { name: /^Ask .* where the request is$/ });
  await where.focus();
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "was not told: its system was not found" }).waitFor();
  assert.equal(await where.count(), 1, `${name}: it can be asked again`);
}

// The library writes its terms, a request accepts them, and what it costs is charged.
async function costs(name, page, base, { enter, said }) {
  await page.goto(`${base}/equipe/admin/escolhas`);
  const choice = page.locator("form").filter({ hasText: "asks another library for a copy accept first" });
  await choice.locator("textarea").focus();
  await page.keyboard.type("The copy is for study alone.");
  await choice.getByRole("button", { name: "Save" }).focus();
  await Promise.all([page.waitForResponse((one) => one.status() === 303), page.keyboard.press("Enter")]);

  await page.goto(`${base}${REQUESTS}/nova`);
  assert.equal((await focused(page)).name, "cartao", `${name}: the form starts at the card`);
  await page.keyboard.type("000123");
  await page.getByLabel("Copy of an article or chapter").focus();
  await page.keyboard.press("Space");
  await page.locator('[name="titulo"]').focus();
  await page.keyboard.type("An Article to Pay");
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "asks for its terms to be accepted" }).waitFor();
  assert.equal((await focused(page)).text, "The copy is for study alone.", `${name}: the terms are read first`);
  await page.keyboard.press("Tab");
  assert.equal((await focused(page)).name, "resposta", `${name}: then the box that accepts them`);
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Save" }).first().focus();
  await enter((url) => /\/\d+$/.test(url.pathname));
  await said("Request saved.");
  const request = new URL(page.url()).pathname;
  await page.getByText("Terms accepted on").waitFor();

  await page.getByLabel("What the partner charges us").focus();
  await page.keyboard.type("12.50");
  await page.keyboard.press("Enter");
  await said("Amounts saved.");
  assert.equal((await focused(page)).text, "An Article to Pay", `${name}: after the amounts`);
  await page.getByRole("link", { name: "Charge the patron for this request" }).focus();
  await enter((url) => url.pathname.endsWith("/conta/debito"));
  assert.equal((await focused(page)).name, "amount", `${name}: the charge starts at the amount`);
  assert.equal(await page.locator('[name="amount"]').inputValue(), "12.50");
  await phone(name, page, base, [request, new URL(page.url()).pathname + new URL(page.url()).search]);
  await page.goto(`${base}${request}`);
  await page.getByRole("link", { name: "Charge the patron for this request" }).focus();
  await enter((url) => url.pathname.endsWith("/conta/debito"));
  await page.locator('[name="amount"]:focus').waitFor();
  await page.keyboard.press("Enter");
  await page.getByRole("status").filter({ hasText: "12.50" }).first().waitFor();
  await page.goto(`${base}${request}`);
  await page.getByText("charged to the patron: 12.50, still owed: 12.50").waitFor();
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

async function walk(name, browser, base, dir, taken) {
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
  await byMail(name, page, base, { enter, said }, taken);
  const asked = await bySystem(name, page, base, dir, { enter, said });
  await answers(name, page, base, asked, { enter, said });
  await told(name, page, asked);
  await costs(name, page, base, { enter, said });
  await page.goto(base + REQUESTS);
  await page.getByText("Asked for by the patron on the catalog.").first().waitFor();
  await phone(name, page, base, [PARTNERS, `${PARTNERS}/1`, REQUESTS, `${REQUESTS}/nova`, `${REQUESTS}/1`]);
  await page.close();
}

for (const name of browsers) {
  const mail = await mailServer();
  const dir = library(mail.port);
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(name, browser, base, dir, mail.taken);
    console.log(`${name}: ${PARTNERS}, ${REQUESTS} and ${OWN} passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    mail.server.close();
    rmSync(dir, { recursive: true, force: true });
  }
}
