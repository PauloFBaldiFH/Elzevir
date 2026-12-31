// SPDX-License-Identifier: GPL-3.0-or-later
// Viewing deposit files in the browser (docs/specs/repository/deposit.md, stage 5, items 13
// and 14). The script builds its own institution with the CLI, so it needs no account:
//   node repository-view.mjs ../target/debug/elzevir [chromium|firefox ...]
// Each named browser opens the record, opens the panel with "View" for an image and for a
// PDF, and checks the headers, that the image is drawn and that the PDF is not refused.
// Then a cataloguer opens the same files inside the record's "Digital files" card in the
// cataloging canvas, where Esc closes the file before it leaves the focus (item 16).
// A second record has a recording with captions, which plays only after the click and can be
// moved through ("Audio and video on the record").
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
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

/** Three minutes of a quiet tone: 8,000 samples a second, a byte each, in one channel. */
function recording() {
  const samples = 180 * 8000;
  const wave = Buffer.alloc(44 + samples);
  wave.write("RIFF", 0);
  wave.writeUInt32LE(36 + samples, 4);
  wave.write("WAVEfmt ", 8);
  wave.writeUInt32LE(16, 16);
  wave.writeUInt16LE(1, 20);
  wave.writeUInt16LE(1, 22);
  wave.writeUInt32LE(8000, 24);
  wave.writeUInt32LE(8000, 28);
  wave.writeUInt16LE(1, 32);
  wave.writeUInt16LE(8, 34);
  wave.write("data", 36);
  wave.writeUInt32LE(samples, 40);
  for (let i = 0; i < samples; i += 1) wave[44 + i] = 128 + Math.round(4 * Math.sin(i / 3));
  return wave;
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
writeFileSync(join(dir, "record.mrc"), Buffer.concat([marcRecord("Synthetic field notes"), marcRecord("Spoken memories")]));
execFileSync(binary, ["import", "--data-dir", dir, join(dir, "record.mrc")]);
const deposit = repository("draft", "1");
const text = repository("add-file", deposit, "Full text", "primary", "public");
const plate = repository("add-file", deposit, "Plate", "supplement", "public");
const table = repository("add-file", deposit, "Table", "supplement", "public");
upload(deposit, text, "notes.pdf", "application/pdf", pdf());
upload(deposit, plate, "plate.png", "image/png", PNG);
upload(deposit, table, "table.csv", "text/csv", "a,b\n1,2\n");
repository("publish", deposit);
const spoken = repository("draft", "2");
const talk = repository("add-file", spoken, "Interview", "primary", "public");
const captions = repository("add-file", spoken, "Captions in English", "supplement", "public");
upload(spoken, talk, "interview.wav", "audio/wav", recording());
upload(spoken, captions, "interview.vtt", "text/vtt", "WEBVTT\n\n00:00.000 --> 02:59.000\nGood morning.\n");
repository("publish", spoken);
const staffPassword = "synthetic-staff-password";
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "cataloguer", "--cataloguing"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: staffPassword },
});

const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies"]);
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

/** The files viewed inside the "Digital files" card of the cataloging canvas. */
async function cardViewer(page, name) {
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "cataloguer");
  await page.fill("#password", staffPassword);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(url => !url.pathname.endsWith("/login"));
  await page.goto(`${base}/equipe/acervo?q=Synthetic`);
  const card = page.locator(".digital-card");
  await card.locator(".digital-files").waitFor();
  const views = card.locator("a[data-card-viewer]");
  assert.equal(await views.count(), 2, `${name}: the card offers "View" for the PDF and the image`);
  const family = page.locator(".family-focus[open]");
  assert.equal(await family.count(), 1);

  // The image is drawn inside the card, the page stays, and Esc closes the file first.
  await views.nth(1).click();
  await page.waitForFunction(() => document.querySelector(".digital-card.viewing .digital-viewer-body img")?.naturalWidth === 1);
  assert.match(page.url(), /\/equipe\/acervo\?q=Synthetic$/, `${name}: the canvas stays`);
  await page.keyboard.press("Escape");
  assert.equal(await card.evaluate(element => element.classList.contains("viewing")), false);
  assert.equal(await card.locator(".digital-viewer-body > *").count(), 0, `${name}: a closed viewer lets go of the file`);
  assert.equal(await family.count(), 1, `${name}: the first Esc keeps the focus`);

  // The PDF is framed inside the card, from the staff route, inline and framable here only.
  const pdfView = await views.nth(0).getAttribute("href");
  const framed = page.waitForResponse(response => response.url() === base + pdfView);
  await views.nth(0).click();
  const document = await framed;
  assert.equal(await card.locator(".digital-viewer-body iframe").getAttribute("src"), pdfView);
  assert.match(document.headers()["content-disposition"], /^inline/);
  assert.equal(document.headers()["x-frame-options"], "SAMEORIGIN");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  assert.equal(await family.count(), 0, `${name}: the second Esc leaves the focus`);
  console.log(`${name}: image and PDF viewed inside the digital files card`);
}

/** A recording of a record: nothing of it before the click, then it plays and can be moved. */
async function playing(page, name) {
  await page.goto(`${base}/equipe/repositorio/${spoken}`);
  const form = page.locator("form.desk-text").filter({ has: page.locator(`input[name=file][value="${captions}"]`) });
  await form.locator("select[name=recording]").selectOption(talk);
  await form.locator("select[name=kind]").selectOption("captions");
  await form.locator("button").click();
  await page.waitForLoadState();
  assert.equal(await form.locator("select[name=recording]").inputValue(), talk);

  const asked = [];
  page.on("request", request => {
    if (request.url().includes(`/repository/${spoken}/`)) asked.push(request.url());
  });
  await page.goto(`${base}/record/2`);
  await page.waitForLoadState("networkidle");
  assert.deepEqual(asked, [], `${name}: nothing of the recording before the click`);
  const listen = page.locator(".record-files a[data-viewer=player]");
  assert.equal(await listen.count(), 1);
  await listen.click();
  await page.waitForFunction(() => document.querySelector("#file-viewer video")?.currentTime > 0);
  const reached = await page.evaluate(async () => {
    const player = document.querySelector("#file-viewer video");
    const moved = new Promise(done => player.addEventListener("seeked", done, { once: true }));
    player.currentTime = 170;
    await moved;
    return [Math.round(player.duration), player.currentTime >= 170, player.textTracks[0].mode, player.textTracks[0].cues?.[0]?.text];
  });
  assert.deepEqual(reached, [180, true, "showing", "Good morning."]);
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => document.querySelector("#file-viewer .file-viewer-body")?.childElementCount === 0);
  console.log(`${name}: the recording plays after the click, with captions, and can be moved through`);
}

/** Local help must never submit a deposit form or send its contents. */
async function depositHelp(page, name) {
  await page.goto(`${base}/equipe/repositorio/${deposit}`);
  const desk = page.locator("main .deposit-desk");
  const label = desk.locator(".desk-add input[name=name]");
  const draft = "<private> unsaved label";
  await label.fill(draft);
  const dialog = page.locator("#staff-help");
  const link = dialog.locator(":scope > a");
  const posts = [];
  page.on("request", request => {
    if (request.method() === "POST") posts.push(request.url());
  });
  const messages = new Set();
  for (const [control, topic] of [
    [desk.locator(".desk-head button"), "deposit"],
    [label, "deposit-file"],
    [desk.locator(".desk-upload input[type=file]").first(), "deposit-version"],
    [desk.locator(".desk-collections select"), "deposit-collection"],
    [page.locator("#bar-query"), "search"],
  ]) {
    const reply = page.waitForResponse(r => r.url().startsWith(base + "/equipe/ia/ajuda/"));
    await control.press("Alt+i");
    const response = await reply;
    assert.equal(response.url(), base + "/equipe/ia/ajuda/" + topic);
    assert.equal(response.status(), 200);
    assert.equal(response.request().method(), "GET");
    assert.equal(response.request().postData(), null);
    assert.ok(!response.request().headers().referer);
    await link.waitFor();
    if (topic !== "search") {
      assert.equal(await link.getAttribute("href"), "/equipe/repositorio");
      assert.equal(await dialog.locator("form").count(), 0);
      const message = await dialog.locator("[role=status]").innerText();
      assert.ok(message.trim() && !message.includes("help-deposit"));
      assert.doesNotMatch(message, /private|Synthetic field notes|notes\.pdf/);
      messages.add(message);
    }
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "hidden" });
    assert.ok(await control.evaluate(el => el === document.activeElement));
  }
  assert.equal(messages.size, 4);
  assert.equal(await label.inputValue(), draft);
  assert.deepEqual(posts, []);
  console.log(`${name}: deposit help follows focus and preserves the draft`);
}

try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      const page = await browser.newPage();
      const refused = [];
      page.on("console", message => {
        if (/Refused|Content.Security.Policy|frame/i.test(message.text()) && message.type() === "error") refused.push(message.text());
      });
      await page.goto(`${base}/record/1`);
      const views = page.locator(".record-files a[data-viewer]");
      assert.equal(await views.count(), 2, `${name}: PDF and image get "View", the CSV does not`);
      const viewer = page.locator("#file-viewer");

      // The image opens in the panel over the record, drawn, and Esc closes the panel.
      await views.nth(1).click();
      await viewer.locator("img").waitFor();
      await page.waitForFunction(() => document.querySelector("#file-viewer img")?.naturalWidth === 1);
      assert.equal(page.url(), `${base}/record/1`, `${name}: the record stays`);
      await page.keyboard.press("Escape");
      assert.equal(await viewer.evaluate(dialog => dialog.open), false);
      // The dialog's "close" event, which empties the panel, comes in a later task than
      // the closing itself (HTML dialog steps), so wait for it rather than read at once.
      await page.waitForFunction(() => document.querySelector("#file-viewer .file-viewer-body")?.childElementCount === 0, null, { timeout: 5000 })
        .catch(() => assert.fail(`${name}: a closed panel lets go of the file`));

      // The PDF opens in a frame of the panel. A browser that shows PDFs draws it there; a
      // headless one may download it instead. Either way the site may frame it, nothing
      // else may, and it is inline, unsandboxed and not refused.
      const pdfView = await views.nth(0).getAttribute("href");
      const framed = page.waitForResponse(response => response.url() === base + pdfView);
      page.on("download", download => download.cancel().catch(() => {}));
      await views.nth(0).click();
      const document = await framed;
      assert.equal(await viewer.locator("iframe").getAttribute("src"), pdfView);
      assert.equal(document.status(), 200);
      assert.equal(document.headers()["content-type"], "application/pdf");
      assert.match(document.headers()["content-disposition"], /^inline/);
      assert.equal(document.headers()["x-frame-options"], "SAMEORIGIN");
      assert.match(document.headers()["content-security-policy"], /frame-ancestors 'self'/);
      assert.doesNotMatch(document.headers()["content-security-policy"], /sandbox/, `${name}: no sandbox on a PDF`);
      assert.equal(document.headers()["x-content-type-options"], "nosniff");
      await page.waitForTimeout(300);
      assert.deepEqual(refused, [], `${name}: the browser refused nothing`);
      console.log(`${name}: image drawn in the panel, PDF framed inline`);
      await cardViewer(page, name);
      await depositHelp(page, name);
      await playing(page, name);
      assert.deepEqual(refused, [], `${name}: the browser refused nothing of the player`);
    } finally {
      await browser.close();
    }
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
