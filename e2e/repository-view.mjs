// SPDX-License-Identifier: GPL-3.0-or-later
// Viewing deposit files in the browser (docs/specs/repository/deposit.md, stage 5, items 13
// and 14). The script builds its own institution with the CLI, so it needs no account:
//   node repository-view.mjs ../target/debug/elzevir [chromium|firefox ...]
// Each named browser opens the record, follows "View" for a PDF and for an image, and
// checks the headers, that the image is drawn and that the PDF is not blocked.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node repository-view.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

/** One MARC21 record (ISO 2709) with a fictional title. */
function marcRecord(title) {
  const fields = [
    ["001", "e2e0001\x1e"],
    ["245", `10\x1fa${title}\x1e`],
  ];
  let directory = "";
  let body = "";
  for (const [tag, data] of fields) {
    directory += tag + String(Buffer.byteLength(data)).padStart(4, "0") + String(Buffer.byteLength(body)).padStart(5, "0");
    body += data;
  }
  directory += "\x1e";
  const base = 24 + Buffer.byteLength(directory);
  const total = base + Buffer.byteLength(body) + 1;
  const leader = String(total).padStart(5, "0") + "nam a22" + String(base).padStart(5, "0") + " a 4500";
  return Buffer.from(leader + directory + body + "\x1d");
}

/** A one-page PDF with its cross-reference table, small enough to read by eye. */
function pdf() {
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    "<< /Length 44 >>\nstream\nBT /F1 18 Tf 20 40 Td (Synthetic) Tj ET\nendstream",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let text = "%PDF-1.4\n";
  const offsets = [];
  objects.forEach((object, index) => {
    offsets.push(text.length);
    text += `${index + 1} 0 obj\n${object}\nendobj\n`;
  });
  const xref = text.length;
  text += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const offset of offsets) text += `${String(offset).padStart(10, "0")} 00000 n \n`;
  text += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(text, "latin1");
}

const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);

const dir = mkdtempSync(join(tmpdir(), "elzevir-view-"));
const repository = (...args) =>
  execFileSync(binary, ["repository", "--data-dir", dir, "--min-free-bytes", "0", ...args], { encoding: "utf8" }).trim();
let operation = 0;
const upload = (deposit, file, name, mediaType, bytes) => {
  const path = join(dir, `upload-${++operation}`);
  writeFileSync(path, bytes);
  repository("upload", deposit, file, path, "--name", name, "--media-type", mediaType, "--operation", operation.toString(16).padStart(32, "0"));
};

writeFileSync(join(dir, "elzevir.lock"), "");
writeFileSync(join(dir, "record.mrc"), marcRecord("Synthetic field notes"));
execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
const deposit = repository("draft", "1");
const text = repository("add-file", deposit, "Full text", "primary", "public");
const plate = repository("add-file", deposit, "Plate", "supplement", "public");
const table = repository("add-file", deposit, "Table", "supplement", "public");
upload(deposit, text, "notes.pdf", "application/pdf", pdf());
upload(deposit, plate, "plate.png", "image/png", PNG);
upload(deposit, table, "table.csv", "text/csv", "a,b\n1,2\n");
repository("publish", deposit);

const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0"]);
const base = await new Promise((resolve, reject) => {
  let output = "";
  const read = chunk => {
    output += chunk;
    const found = output.match(/listening on (http:\/\/\S+)/);
    if (found) resolve(found[1]);
  };
  server.stdout.on("data", read);
  server.stderr.on("data", read);
  server.on("exit", code => reject(new Error(`server exited ${code}: ${output}`)));
});

try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      const page = await browser.newPage();
      await page.goto(`${base}/record/1`);
      const views = await page.locator(".record-files a[href$='?view=1']").evaluateAll(links => links.map(link => link.getAttribute("href")));
      assert.equal(views.length, 2, `${name}: PDF and image get "View", the CSV does not`);
      const [pdfView, imageView] = views;

      const image = await page.goto(base + imageView);
      assert.equal(image.status(), 200);
      assert.equal(image.headers()["content-type"], "image/png");
      assert.match(image.headers()["content-disposition"], /^inline/);
      assert.match(image.headers()["content-security-policy"], /^sandbox; default-src 'none'/);
      assert.equal(await page.evaluate(() => document.images[0]?.naturalWidth), 1, `${name}: the image is drawn`);

      // A browser that shows PDFs keeps the page; one that cannot (headless Chromium) starts
      // a download instead. Either way the answer is inline, unsandboxed and not refused.
      const opened = page.waitForEvent("response", response => response.url() === base + pdfView);
      await page.goto(base + pdfView).catch(error => {
        if (!/Download is starting/.test(error.message)) throw error;
      });
      const document = await opened;
      assert.equal(document.status(), 200);
      assert.equal(document.headers()["content-type"], "application/pdf");
      assert.match(document.headers()["content-disposition"], /^inline/);
      assert.doesNotMatch(document.headers()["content-security-policy"], /sandbox/, `${name}: no sandbox on a PDF`);
      assert.equal(document.headers()["x-content-type-options"], "nosniff");
      console.log(`${name}: image drawn, PDF served inline`);
    } finally {
      await browser.close();
    }
  }
} finally {
  server.kill();
  rmSync(dir, { recursive: true, force: true });
}
