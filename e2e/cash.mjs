// SPDX-License-Identifier: GPL-3.0-or-later
// A day at the cash register (docs/specs/circulation/cash-register.md, items 31 to 42;
// evolution roadmap item W7-02): the module switched on, a register added and opened, a
// payment received in cash, money taken out, and the count that does not agree closed with
// its reason, by keyboard alone, with the focus where the work goes on; then a sale to nobody.
//
// Usage: node cash.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node cash.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-cash-password";
const PAGE = "/equipe/circulacao/caixa";

// A fictional patron: no real person has this name and card number.
const CARD = "900401";

/** One branch, a patron who owes 30.00, and "Cash" among the methods. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-cash-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "adm", "--admin", "--patrons", "--circulation"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec(`
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adulto', 12);
    INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
      VALUES (1, '${CARD}', 'Fictícia', 'Beatriz', 1, 1, '2026-01-02', '2099-12-31');
    INSERT INTO patron_payment_methods (id, name) VALUES (1, 'Dinheiro');
  `);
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
    const { tagName, name, value, textContent } = document.activeElement;
    return { tag: tagName, name, value, text: textContent.trim() };
  });
};

async function walk(name, browser, base) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  const type = async (text) => {
    await page.keyboard.press("ControlOrMeta+A");
    await page.keyboard.type(text);
  };
  const said = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));

  // A charge of 30.00, and no word of a register while the module is off.
  await page.goto(`${base}/equipe/leitores/1/conta/debito`);
  await page.fill("[name=amount]", "30");
  await page.fill("[name=reason]", "Capa");
  await page.press("[name=amount]", "Enter");
  await page.getByText("Charged 30.00").waitFor();
  assert.equal(await page.locator("[name=register]").count(), 0, `${name}: off, no register`);
  assert.equal((await page.goto(base + PAGE)).status(), 404, `${name}: off, there is no page`);
  await page.goto(`${base}/equipe/admin/modulos?modulo=cash`);
  await page.getByRole("button", { name: /^Switch on/ }).focus();
  await enter(/feito=cash/);

  // The method is marked as cash, from the keyboard.
  await page.goto(`${base}/equipe/circulacao/formas-de-pagamento`);
  await page.getByRole("button", { name: /^Mark as cash/ }).focus();
  await page.keyboard.press("Enter");
  await page.getByText("Cash, goes into the drawer").waitFor();

  // From the hub: with no register yet, the page starts at the way to add one.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator(`.hub-links a[href="${PAGE}"]`).focus();
  await enter(base + PAGE);
  assert.equal((await focused(page)).text, "Add a cash register");
  await enter(`${base}/equipe/admin/caixas`);
  assert.equal((await focused(page)).name, "nome", `${name}: the new one starts at the name`);
  await page.keyboard.type("Counter");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.type("20");
  await enter(/caixas\?biblioteca=1$/);
  await said("Cash registers saved.");

  // Opening starts at the money in the drawer, already filled in.
  await page.goto(base + PAGE);
  assert.equal((await focused(page)).text, "Counter");
  await enter(`${base}${PAGE}/1`);
  let at = await focused(page);
  assert.deepEqual([at.name, at.value], ["troco", "20.00"], `${name}: the usual change is there`);
  await page.keyboard.press("Enter");
  await said("The register is open with 20.00.");

  // The payment goes into the only register, with nothing to choose.
  await page.goto(`${base}/equipe/leitores/1?secao=conta`);
  assert.equal(await page.getByLabel("Cash register").inputValue(), "1");
  await page.locator("#account-method").selectOption("1");
  await page.locator("#account-amount").focus();
  await page.keyboard.type("30");
  await page.getByRole("button", { name: "Pay", exact: true }).focus();
  await page.keyboard.press("Enter");
  await page.getByText("Paid 30.00").waitFor();

  // Money taken to the bank; what is expected is not on the page.
  await page.goto(`${base}${PAGE}/1`);
  await page.getByRole("radio", { name: "Taken out" }).focus();
  await page.keyboard.press("Space");
  await page.keyboard.press("Tab");
  assert.equal((await focused(page)).name, "valor");
  await page.keyboard.type("10");
  await page.keyboard.press("Tab");
  await page.keyboard.type("Bank");
  await page.getByRole("button", { name: "Record", exact: true }).focus();
  await page.keyboard.press("Enter");
  await said("10.00 taken out of the drawer.");
  assert.equal(await page.getByText("Expected in the drawer").count(), 0, `${name}: not before`);

  // The count is one short: the page says so and starts at the second count.
  await page.getByLabel("Money counted").focus();
  await page.keyboard.type("39");
  await enter(`${base}${PAGE}/sessoes/1`);
  await page.getByRole("alert").filter({ hasText: "does not agree" }).waitFor();
  await page.getByText("1.00 missing").waitFor();
  assert.equal((await focused(page)).name, "contado", `${name}: ready to count again`);
  await type("39.5");
  await page.keyboard.press("Enter");
  await page.getByText("0.50 missing").waitFor();
  await page.locator("textarea[name=motivo]").focus();
  await page.keyboard.type("Wrong change");
  await page.keyboard.press("Tab");
  assert.equal((await focused(page)).text, "Close");
  await page.keyboard.press("Enter");
  await said("The reason was recorded, and the register is closed.");
  assert.equal(await page.locator("[name=contado]").count(), 0, `${name}: closed, nothing asks`);

  // The summary to print, reached and left with keys, says no name of a patron.
  await page.getByRole("link", { name: "Summary to print" }).focus();
  await enter(`${base}${PAGE}/sessoes/1/resumo`);
  assert.equal((await focused(page)).text, "Use 1 of Counter");
  await page.getByText("This is not a fiscal document").waitFor();
  assert.equal(await page.getByText("Fictícia").count(), 0, `${name}: no patron`);
  await page.emulateMedia({ media: "print" });
  assert.equal(await page.getByRole("link", { name: "Back to the use" }).count(), 0, `${name}: paper`);
  await page.emulateMedia({ media: null });
  await page.getByRole("link", { name: "Back to the use" }).focus();
  await enter(`${base}${PAGE}/sessoes/1`);

  // The uses of the register start at the latest one; its History says what was done.
  await page.goto(`${base}${PAGE}/1`);
  await page.getByRole("link", { name: "Uses of this register" }).focus();
  await enter(`${base}${PAGE}/1/usos`);
  assert.equal((await focused(page)).text, "1", `${name}: the latest use`);
  await enter(`${base}${PAGE}/sessoes/1`);
  await page.getByRole("link", { name: "History", exact: true }).focus();
  await enter(`${base}${PAGE}/sessoes/1/historico`);
  await page.getByText("10.00 taken out: Bank").waitFor();
  await page.goto(base + PAGE);
  await page.getByText("Shut").waitFor();
  await sell(name, page, base);
  await page.close();
}

// A day at the counter that sells (docs/specs/circulation/sales.md, items 4 to 16; item W7-03):
// an article added, sold to nobody into the open register, and its money given back.
async function sell(name, page, base) {
  const SALES = "/equipe/circulacao/vendas";
  const enter = async (address) => {
    await page.keyboard.press("Enter");
    await page.waitForURL(address);
  };
  assert.equal((await page.goto(base + SALES)).status(), 404, `${name}: off, nothing is sold`);
  await page.goto(`${base}/equipe/admin/modulos?modulo=sales`);
  await page.getByRole("button", { name: /^Switch on/ }).focus();
  await enter(/feito=sales/);
  await page.goto(`${base}/equipe/admin/artigos/novo`);
  assert.equal((await focused(page)).name, "nome", `${name}: a new article starts at the name`);
  await page.keyboard.type("Bag");
  await page.keyboard.press("Tab");
  await page.keyboard.type("12.50");
  await page.keyboard.press("Enter");
  await page.getByRole("status").filter({ hasText: "Article saved." }).waitFor();
  await page.goto(`${base}${PAGE}/1`);
  assert.equal((await focused(page)).name, "troco");
  await page.keyboard.press("Enter");
  await page.getByRole("status").filter({ hasText: "The register is open" }).waitFor();

  // From the hub to the first quantity; the method comes before the button.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator(`.hub-links a[href="${SALES}"]`).focus();
  await enter(base + SALES);
  assert.equal((await focused(page)).name, "quantos", `${name}: ready for how many`);
  await page.keyboard.type("2");
  await page.locator("[name=metodo]").selectOption("1");
  await page.locator("[name=entregue]").focus();
  await page.keyboard.type("30");
  await page.getByRole("button", { name: "Work out the total" }).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("status").filter({ hasText: "Total: 25.00." }).waitFor();
  await page.getByText("Change to give back: 5.00.").waitFor();
  await page.getByRole("button", { name: "Sell", exact: true }).focus();
  await enter(new RegExp(`${SALES}/1`));
  await page.getByRole("status").filter({ hasText: "Sold." }).waitFor();
  await page.getByText("This is not a fiscal document").waitFor();
  assert.equal(await page.getByText("Fictícia").count(), 0, `${name}: the receipt names nobody`);

  // More than was paid is refused with the most there is, and what was typed stays.
  await page.getByRole("radio", { name: /^Bag/ }).focus();
  await page.keyboard.press("Space");
  // The form starts with all that was paid.
  await page.locator("[name=valor]").focus();
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("26");
  await page.locator("[name=motivo]").focus();
  await page.keyboard.type("Torn");
  await page.locator("form [name=metodo]").selectOption("1");
  await page.getByRole("button", { name: "Give money back" }).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("alert").filter({ hasText: "at most 25.00" }).waitFor();
  const at = await focused(page);
  assert.deepEqual([at.name, at.value], ["valor", "26"], `${name}: what was typed stays`);
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type("12.50");
  await page.getByRole("button", { name: "Give money back" }).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("status").filter({ hasText: "12.50 given back." }).waitFor();
}

for (const name of browsers) {
  const dir = library();
  const { server, base } = await serve(dir);
  const browser = await playwright[name].launch();
  try {
    await walk(name, browser, base);
    console.log(`${name}: ${PAGE} passed`);
  } finally {
    await browser.close();
    server.removeAllListeners("exit");
    server.kill();
    await once(server, "exit");
    rmSync(dir, { recursive: true, force: true });
  }
}
