// SPDX-License-Identifier: GPL-3.0-or-later
// T-MED-05 of the evolution roadmap, the browser part: how long Chromium takes to draw
// the staff pages that hold large lists (Pass 3, document 80, M-3: the vendor list with
// 10,000 vendors weighs 3.16 MB, and its draw time was not measured). It prints numbers
// and asserts only that each page answered with its list, because machines vary. The
// results are in docs/performance/t-med-05-volume.md. Not part of CI.
//
// Usage: node measure-list-draw.mjs <elzevir binary> [repetitions]
//
// Each page is opened `repetitions` times (default 7) at normal speed and with the CPU
// slowed four times (Chrome DevTools throttling), which stands for an older desk
// computer. Times come from the page's own Navigation Timing and Paint Timing entries,
// plus "drawn": the second animation frame after the load event, when the list has been
// laid out and painted.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright";

const [binary, repetitionsArgument] = process.argv.slice(2);
assert.ok(binary, "usage: node measure-list-draw.mjs <elzevir binary> [repetitions]");
const repetitions = Number(repetitionsArgument ?? 7);

const VENDORS = 10_000;
const PATRONS = 100_000;
const LOANS_OF_ONE_PATRON = 300;

const dir = mkdtempSync(join(tmpdir(), "elzevir-list-draw-"));
writeFileSync(join(dir, "elzevir.lock"), "");
const password = "synthetic-admin-password";
execFileSync(
  binary,
  ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation"],
  { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
);

// Fictional data only: 10,000 vendors, 100,000 patrons (about 1,030 share each surname
// "Medida<n>"), and one patron with 300 open loans of 300 Items.
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO branches (id, name) VALUES (1, 'Central');
  INSERT INTO circulation_policies (id, name) VALUES (1, 'Geral');
  INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitor', 12);
  WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ${VENDORS})
  INSERT INTO vendors (name, active, notes)
  SELECT printf('Fornecedor fictício %05d', i), 1, '' FROM n;
  WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ${PATRONS})
  INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
  SELECT i, printf('M%06d', i), 'Medida' || (i % 97), 'Leitor ' || i, 1, 1, '2026-01-31', '2027-12-31'
  FROM n;
  WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ${LOANS_OF_ONE_PATRON})
  INSERT INTO works (id, title) SELECT i, printf('Obra de medida %03d', i) FROM n;
  INSERT INTO instances (id, work_id, title) SELECT id, id, title FROM works;
  INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id, call_number)
  SELECT id, id, printf('L%06d', id), 1, 1, 1, printf('869.3 M%03d', id) FROM instances;
  INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
  SELECT id, 1, 1, '2026-11-05T10:00:00-03:00[America/Sao_Paulo]',
         '2099-01-19T23:59:00-03:00[America/Sao_Paulo]', 0
  FROM items;
`);
db.close();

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
  server.on("exit", (code) => reject(new Error(`server exited ${code}: ${output}`)));
});

// Label, path, and a selector that counts the list's rows on the drawn page.
const pages = [
  [`vendor list, ${VENDORS} vendors (M-3)`, "/equipe/aquisicao/fornecedores", "a.vendor-name"],
  ["patron search, about 1,030 matches", "/equipe/leitores?q=Medida42", "li.patron-line"],
  [`patron record, ${LOANS_OF_ONE_PATRON} open loans`, "/equipe/leitores/1", "li.loan"],
  ["staff home", "/equipe", "a"],
];

// Times in milliseconds from the start of the navigation.
async function timings(page) {
  return page.evaluate(
    () =>
      new Promise((resolve) => {
        requestAnimationFrame(() =>
          requestAnimationFrame(() => {
            const [navigation] = performance.getEntriesByType("navigation");
            const paint = performance.getEntriesByName("first-contentful-paint")[0];
            resolve({
              firstByte: navigation.responseStart,
              lastByte: navigation.responseEnd,
              domReady: navigation.domContentLoadedEventEnd,
              load: navigation.loadEventEnd,
              firstPaint: paint ? paint.startTime : NaN,
              drawn: performance.now(),
              bytes: navigation.decodedBodySize,
            });
          }),
        );
      }),
  );
}

const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
};
const fixed = (value) => value.toFixed(0);

const browser = await chromium.launch();
try {
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  const devtools = await context.newCDPSession(page);
  console.log(`T-MED-05 draw\tchromium ${browser.version()}\trepetitions=${repetitions}`);
  for (const rate of [1, 4]) {
    await devtools.send("Emulation.setCPUThrottlingRate", { rate });
    for (const [label, path, rowSelector] of pages) {
      const runs = [];
      let rows = 0;
      for (let run = 0; run < repetitions; run++) {
        const response = await page.goto(`${base}${path}`, { waitUntil: "load" });
        assert.equal(response.status(), 200, `${label}: status`);
        runs.push(await timings(page));
        rows = await page.locator(rowSelector).count();
      }
      assert.ok(rows > 0, `${label}: the list is on the page`);
      const of = (key) => runs.map((entry) => entry[key]);
      console.log(
        [
          "T-MED-05 draw",
          label,
          `cpu=${rate}x`,
          `rows=${rows}`,
          `kb=${fixed(runs[0].bytes / 1000)}`,
          `first_byte_ms=${fixed(median(of("firstByte")))}`,
          `last_byte_ms=${fixed(median(of("lastByte")))}`,
          `first_paint_ms=${fixed(median(of("firstPaint")))}`,
          `dom_ready_ms=${fixed(median(of("domReady")))}`,
          `load_ms=${fixed(median(of("load")))}`,
          `drawn_ms=${fixed(median(of("drawn")))}`,
          `drawn_max_ms=${fixed(Math.max(...of("drawn")))}`,
        ].join("\t"),
      );
    }
  }
} finally {
  await browser.close();
  server.kill();
  rmSync(dir, { recursive: true, force: true });
}
