// SPDX-License-Identifier: GPL-3.0-or-later
// Subjects from a photograph, by keyboard (docs/specs/catalog/ai-proposals.md, "Subjects
// from a photograph" and "Photographs from a phone"): from the card of an edition to the screen, a provider that does not
// answer, then a reading where nothing comes marked, one subject marked and added, and the
// way to undo it. The page fits a phone, in both languages.
//
// The provider's name never resolves (`.invalid`, RFC 2606), so nothing leaves the machine.
// The page with a reading is the one that `crates/elzevir/tests/photo_subjects.rs` keeps,
// drawn by the server from a simulated reading.
//
// Usage: node photo-subjects.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node photo-subjects.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";
const endpoint = "https://provider.invalid/v1/chat/completions";
const screen = "/equipe/acervo/instancia/1/assuntos-por-foto";
const reading = readFileSync(new URL("../crates/elzevir/tests/snapshots/photo-subjects-en.html", import.meta.url), "utf8");
const photo = { name: "contents.jpg", mimeType: "image/jpeg", buffer: Buffer.from([255, 216, 255, 0]) };

/** A fictional MARC21 record with this title and this subject. */
function record(title, subject) {
  let directory = "";
  const fields = [["001", title], ["245", `10\x1fa${title}`], ["650", ` 4\x1fa${subject}`]]
    .map(([tag, data]) => [tag, Buffer.from(`${data}\x1e`, "utf8")]);
  let length = 0;
  for (const [tag, data] of fields) {
    directory += tag + String(data.length).padStart(4, "0") + String(length).padStart(5, "0");
    length += data.length;
  }
  directory += "\x1e";
  const base = 24 + directory.length;
  const leader = `${String(base + length + 1).padStart(5, "0")}nam a22${String(base).padStart(5, "0")} a 4500`;
  return Buffer.concat([Buffer.from(leader + directory), ...fields.map(([, data]) => data), Buffer.from("\x1d")]);
}

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-photo-subjects-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--cataloguing"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
  const records = [["Fictional porch", "Botânica"], ["Fictional bridge", "Educação"]];
  writeFileSync(join(dir, "records.mrc"), Buffer.concat(records.map((one) => record(...one))));
  execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
  writeFileSync(join(dir, "elzevir.toml"), `[ai]
enabled = true
provider = "Fictional provider"
protocol = "chat-completions"
endpoint = "${endpoint}"
credential = "CATALOG"
vision_model = "fictional-reader"
text_model = "fictional-writer"
timeout_seconds = 5
`);
  return dir;
}

async function serve(dir, lang) {
  const env = { ...process.env, ELZEVIR_AI_CATALOG_ENDPOINT: endpoint, ELZEVIR_AI_CATALOG_KEY: "fictional-key" };
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies", "--lang", lang], { env });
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
  return { server, base };
}

/** Fails when the answer drawn in `page` leaves the keyboard nowhere. */
const focused = (page, state) => page.waitForFunction(() => document.activeElement !== document.body, null, { timeout: 5000 }).catch(() => assert.fail(`nothing has the focus, ${state}`));

async function signIn(browser, base) {
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL(`${base}/equipe`);
  return page;
}

async function fits(page, state) {
  for (const width of [320, 390, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    const over = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    assert.ok(over <= 0, `${state}: ${over} px too wide at ${width}`);
  }
}

/** Presses Tab until the focus is on what `selector` names. */
async function tabTo(page, selector) {
  for (let step = 0; step < 80; step++) {
    if (await page.evaluate((one) => document.activeElement.matches(one), selector)) return;
    await page.keyboard.press("Tab");
  }
  assert.fail(`${selector} is out of reach of the keyboard`);
}

const send = `form[action="${screen}"] button`;

/** A photograph as a phone takes it: twelve million pixels of noise, on its side by the
 * camera's own mark (Exif orientation 6). */
async function fromPhone(page) {
  const encoded = await page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [4000, 3000];
    const context = canvas.getContext("2d");
    const tile = new ImageData(500, 500);
    let seed = 7;
    for (let at = 0; at < tile.data.length; at++) {
      seed = (seed * 16807) % 2147483647;
      tile.data[at] = at % 4 === 3 ? 255 : 180 + seed % 60;
    }
    for (let x = 0; x < 4000; x += 500) for (let y = 0; y < 3000; y += 500) context.putImageData(tile, x, y);
    const blob = await new Promise((done) => canvas.toBlob(done, "image/jpeg", 0.95));
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let text = "";
    for (let at = 0; at < bytes.length; at += 32768) text += String.fromCharCode(...bytes.subarray(at, at + 32768));
    return btoa(text);
  });
  const taken = Buffer.from(encoded, "base64");
  const turned = Buffer.from("ffe1002245786966000049492a0008000000010012010300010000000600000000000000", "hex");
  return { ...photo, buffer: Buffer.concat([taken.subarray(0, 2), turned, taken.subarray(2)]) };
}

/** What the browser would send in the place of these photographs. */
async function fitted(page, photos) {
  await page.locator("#photo-subjects-files").setInputFiles(photos);
  return page.evaluate(async () => {
    const files = [...document.querySelector("#photo-subjects-files").files];
    const { fitPhotos } = await import("/static/elzevir-photos.js");
    const all = [];
    for (const [at, file] of (await fitPhotos(files)).entries()) {
      const head = new TextDecoder("latin1").decode(await file.slice(0, 4096).arrayBuffer());
      const size = await createImageBitmap(file).then(({ width, height }) => [width, height], () => null);
      all.push({ same: file === files[at], bytes: file.size, exif: head.includes("Exif"), size });
    }
    return all;
  });
}

async function phonePhotographs(page) {
  const large = await fromPhone(page);
  assert.ok(large.buffer.length > 2 * 1024 * 1024, "larger than the server takes");
  const [alone] = await fitted(page, [large]);
  assert.ok(alone.bytes <= 2 * 1024 * 1024 && alone.size[0] * alone.size[1] <= 4_000_000);
  assert.ok(alone.size[0] * alone.size[1] > 3_900_000, "no smaller than it needs to be");
  assert.ok(Math.abs(alone.size[1] / alone.size[0] - 4 / 3) < 0.01, `upright: ${alone.size}`);
  assert.equal(alone.exif, false, "nothing of the camera goes along");
  const three = await fitted(page, [large, large, large]);
  assert.ok(three.reduce((sum, one) => sum + one.bytes, 0) <= 4 * 1024 * 1024, "three fit together");
  const [broken] = await fitted(page, [photo]);
  assert.ok(broken.same, "the server says what is wrong with what cannot be opened");
  return large;
}

/** The answer of the server to the photographs, sent by keyboard. */
async function submit(page, sent = photo) {
  await page.locator("#photo-subjects-files").setInputFiles(sent);
  await page.locator("#photo-subjects-files").focus();
  await tabTo(page, send);
  const answer = page.waitForResponse((one) => one.request().method() === "POST" && one.url().endsWith(screen));
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  return (await answer).status();
}

function subjects(dir) {
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const rows = db.prepare(`SELECT s.id, s.heading, EXISTS (SELECT 1 FROM work_subjects w
    JOIN instances i ON i.work_id = w.work_id WHERE i.id = 1 AND w.subject_id = s.id) AS present
    FROM subjects s ORDER BY s.heading`).all();
  db.close();
  return rows.map((row) => ({ ...row }));
}

async function check(name, browser, base, dir) {
  const page = await signIn(browser, base);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(`${base}/equipe/acervo?q=porch`);
  // A search that finds one family comes with it open.
  await page.locator("summary.family-row").first().focus();
  await page.locator(".card-instance").first().waitFor();
  await tabTo(page, `a[href="${screen}"]`);
  await Promise.all([page.waitForURL(base + screen), page.keyboard.press("Enter")]);
  assert.match(await page.innerText("main"), /Subjects it has now: Botânica/);
  assert.equal(await page.locator('input[name="subject"]').count(), 0);
  await fits(page, `${name}, before the photograph`);

  assert.equal(await submit(page), 503, "nobody answers at this address");
  await focused(page, "refused");
  assert.match(await page.innerText('main [role="alert"]'), /No suggestion came back/);
  await fits(page, `${name}, refused`);
  // One from a phone reaches the provider too. As the phone took it, the server refuses it.
  const large = await phonePhotographs(page);
  assert.equal(await submit(page, large), 503);
  await page.locator("#photo-subjects-files").setInputFiles(large);
  await Promise.all([page.waitForEvent("load"), page.evaluate(() => document.querySelector("#photo-subjects-files").form.submit())]);
  assert.match(await page.innerText('main [role="alert"]'), /Choose from 1 to 3 legible JPEG photographs/);

  const lacking = subjects(dir).find((one) => !one.present);
  assert.equal(lacking.heading, "Educação");
  const csrf = await page.locator('main input[name="csrf"]').first().inputValue();
  await page.route(base + screen, async (route) => {
    if (route.request().method() !== "POST") return route.continue();
    const content = reading.replaceAll("CSRF", csrf).replace(/name="subject" value="\d+"/, `name="subject" value="${lacking.id}"`);
    const blank = await (await page.request.get(base + screen)).text();
    const [head, rest] = blank.split('<div class="contents-admin photo-subjects">');
    await route.fulfill({ status: 200, contentType: "text/html; charset=utf-8", body: `${head}${content}${rest.slice(rest.indexOf("</main>"))}` });
  });
  assert.equal(await submit(page), 200);
  assert.equal(await page.locator('main input[type="checkbox"]').count(), 1, "what the work has takes no box");
  assert.equal(await page.locator("main input:checked").count(), 0, "nothing comes marked");
  await fits(page, `${name}, with suggestions`);
  await page.locator("main .contents-back a").focus();
  await tabTo(page, 'main input[name="subject"]');
  await page.keyboard.press("Space");
  await tabTo(page, `form[action="${screen}/acrescentar"] button`);
  await Promise.all([page.waitForURL((url) => url.pathname === screen && url.search !== ""), page.keyboard.press("Enter")]);
  assert.match(await page.innerText('main [role="status"]'), /1 subject was added/);
  await focused(page, "added");
  assert.match(await page.innerText("main"), /Subjects it has now: Botânica; Educação/);
  assert.ok(subjects(dir).every((one) => one.present));
  await fits(page, `${name}, added`);

  const undo = page.locator('main [role="status"] a');
  await undo.focus();
  await Promise.all([page.waitForURL(/\/equipe\/acervo\/desfazer\//), page.keyboard.press("Enter")]);
  await tabTo(page, 'main form[method="post"] button');
  await Promise.all([page.waitForEvent("load"), page.keyboard.press("Enter")]);
  assert.equal(subjects(dir).filter((one) => one.present).length, 1, "the undo takes it off again");
  assert.deepEqual(errors, [], name);
  await page.context().close();
}

async function inPortuguese(name, browser, base) {
  const page = await signIn(browser, base);
  await page.goto(base + screen);
  assert.equal(await page.innerText("main h1"), "Assuntos por fotografia");
  await fits(page, `${name}, in Portuguese`);
  await page.context().close();
}

for (const name of browsers) {
  const dir = library();
  try {
    for (const [lang, visit] of [["en", check], ["pt-BR", inPortuguese]]) {
      const { server, base } = await serve(dir, lang);
      try {
        const browser = await playwright[name].launch();
        try {
          await visit(name, browser, base, dir);
        } finally {
          await browser.close();
        }
      } finally {
        // The server writes its index as it stops; go on after it exits.
        const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
        server.kill();
        await exited;
      }
    }
    console.log(`${name}: subjects from a photograph go in only when a person marks them, by keyboard`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
