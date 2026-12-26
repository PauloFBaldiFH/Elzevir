// SPDX-License-Identifier: GPL-3.0-or-later
// The receipt of a payment that goes to the printer by itself (docs/specs/circulation/
// receipts.md, item 13; evolution roadmap item W7-02). A library that chose it receives a
// payment by keyboard: the numbered receipt is asked for and printed once, its link stays,
// and neither the page loaded again nor a write-off prints anything. The print dialog itself
// is not seen: the page's call to the browser's printing of the PDF is what is counted.
//
// The PDF viewer is only in the full Chromium, not in the small one Playwright starts by
// default. Usage: node receipt-print.mjs <elzevir binary>
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright";

const [binary] = process.argv.slice(2);
assert.ok(binary, "usage: node receipt-print.mjs <elzevir binary>");
const password = "synthetic-receipt-password";

/** A fictional patron who owes 30.00, in a library that numbers its receipts by year. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-receipt-"));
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
      VALUES (1, '900501', 'Fictícia', 'Beatriz', 1, 1, '2026-01-02', '2099-12-31');
    UPDATE circulation_settings
       SET receipt_numbering = 'annual', open_receipt_after_payment = 1;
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

/** Notes, in the tab, each PDF the page sends to the printer. */
function watchPrinting() {
  document.addEventListener("load", (event) => {
    const frame = event.target;
    if (!(frame instanceof HTMLIFrameElement)) return;
    const { contentType, URL } = frame.contentDocument;
    frame.contentWindow.print = () => {
      const printed = JSON.parse(sessionStorage.getItem("printed") ?? "[]");
      printed.push(`${contentType} ${new window.URL(URL).pathname}`);
      sessionStorage.setItem("printed", JSON.stringify(printed));
    };
  }, true);
}

const dir = library();
const { server, base } = await serve(dir);
const browser = await chromium.launch({ channel: "chromium" });
try {
  const page = await browser.newPage();
  await page.addInitScript(watchPrinting);
  const printed = () => page.evaluate(() => JSON.parse(sessionStorage.getItem("printed") ?? "[]"));
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "adm");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  await page.goto(`${base}/equipe/leitores/1/conta/debito`);
  await page.fill("[name=amount]", "30");
  await page.fill("[name=reason]", "Capa");
  await page.press("[name=amount]", "Enter");
  await page.getByText("Charged 30.00").waitFor();
  assert.deepEqual(await printed(), [], "a charge has no receipt");

  await page.fill("#account-amount", "10");
  await page.locator("button[form=patron-account-form][value=pay]").focus();
  await page.keyboard.press("Enter");
  await page.getByText("Paid 10.00").waitFor();
  const link = page.locator(".account-receipt-offer a");
  const receipt = await link.getAttribute("href");
  await page.waitForFunction(() => sessionStorage.getItem("printed"));
  assert.deepEqual(await printed(), [`application/pdf ${receipt}`]);
  const number = `Receipt ${new Date().getFullYear()}-0001`;
  await page.getByRole("link", { name: number, exact: true }).waitFor();

  // The page loaded again prints nothing, and neither does a write-off.
  await page.reload();
  await page.getByRole("link", { name: number, exact: true }).waitFor();
  await page.fill("#account-amount", "5");
  await page.locator("button[form=patron-account-form][value=writeoff]").click();
  await page.getByText("Wrote off 5.00").waitFor();
  await page.waitForTimeout(1000);
  assert.equal((await printed()).length, 1, "only the payment is printed, once");
  console.log("chromium: the receipt went to the printer once, and its link stays");
} finally {
  await browser.close();
  server.kill();
  await once(server, "exit");
  rmSync(dir, { recursive: true, force: true });
}
