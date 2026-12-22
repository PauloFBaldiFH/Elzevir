// SPDX-License-Identifier: GPL-3.0-or-later
// The cover carousel on the OPAC home (docs/specs/opac/cover-carousel.md, items 6 to 13).
// The script builds its own institution with the CLI, so it needs no account:
//   node home-carousel.mjs ../target/debug/elzevir [chromium|firefox ...]
// Six fictional titles, each with a copy and a Google Books address that the browser is
// served here, so the test reaches no other site. For each model, chosen on the appearance
// page, each named browser moves the carousel by keyboard and by its buttons, with motion
// and with reduced motion, and checks that no picture comes from a host other than the
// server and Google. Then it checks "Turns by itself" with its Pause button, the page
// without scripts, the phone width, and that pictures of every shape are drawn in one shape.
// Before any choice it checks the default: Coverflow that turns by itself.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node home-carousel.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const TITLES = 6;

/** One MARC21 record (ISO 2709) with a fictional title, author and date. */
function marcRecord(number) {
  const fields = [
    ["001", `e2e-carousel-${number}\x1e`],
    ["100", `1 \x1faAutora Fictícia ${number}\x1e`],
    ["245", `10\x1faLivro de teste ${number}\x1e`],
    ["264", ` 1\x1faCidade\x1fbEditora\x1fc20${10 + number}\x1e`],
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

/** A small cover-shaped PNG of one color, served in place of Google's pictures. */
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAIAAAA2iEnWAAAAEElEQVR4nGOYZhMFRAwoFABLUQcJ5uZf+gAAAABJRU5ErkJggg==",
  "base64",
);

/** A gray PNG of `width` by `height` pixels. */
function picture(width, height) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const size = Buffer.alloc(4);
    size.writeUInt32BE(data.length);
    const sum = Buffer.alloc(4);
    sum.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, sum]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.writeUInt8(8, 8); // Eight bits of gray for each pixel.
  const rows = Buffer.alloc((width + 1) * height, 120);
  for (let row = 0; row < height; row += 1) rows.writeUInt8(0, row * (width + 1));
  return Buffer.concat([
    Buffer.from("89504e470d0a1a0a", "hex"),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** Pictures of the shapes real covers have, and whether each is shown whole over its blurred
 * copy (item 6): 2:3, 5:7, a square book, an album, a tall one, and Amazon's blank pixel. */
const SHAPES = [
  { size: [200, 300], framed: false },
  { size: [250, 350], framed: false },
  { size: [300, 300], framed: true },
  { size: [400, 250], framed: true },
  { size: [100, 260], framed: true },
  { size: [1, 1], failed: true },
];

const dir = mkdtempSync(join(tmpdir(), "elzevir-carousel-"));
writeFileSync(join(dir, "elzevir.lock"), "");
writeFileSync(join(dir, "elzevir.toml"), '[covers]\nsources = ["google"]\n');
writeFileSync(
  join(dir, "records.mrc"),
  Buffer.concat(Array.from({ length: TITLES }, (_, index) => marcRecord(index + 1))),
);
execFileSync(binary, ["import", "--data-dir", dir, join(dir, "records.mrc")]);
const db = new DatabaseSync(join(dir, "elzevir.db"));
db.exec(`
  INSERT INTO branches (id, name) VALUES (1, 'Central');
  INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
  INSERT INTO items (instance_id, home_branch, holding_branch, policy_id)
      SELECT id, 1, 1, 1 FROM instances;
  INSERT INTO cover_links (instance_id, source, address, found_at)
      SELECT id, 'google',
             'https://books.google.com/books/content?id=E2E' || id || '&printsec=frontcover&img=1&zoom=5',
             1800000000
      FROM instances;
`);
db.close();
// A fresh index is filled again from the outbox, with the copies and addresses above.
rmSync(join(dir, "index"), { recursive: true, force: true });
const adminPassword = "synthetic-admin-password";
execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin"], {
  env: { ...process.env, ELZEVIR_STAFF_PASSWORD: adminPassword },
});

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
const host = new URL(base).host;

/** Saves the carousel's model and "Turns by itself" on the appearance page. */
async function choose(browser, model, moves) {
  const page = await browser.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", adminPassword);
  await page.click("form.login button[type=submit]");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  await page.goto(`${base}/equipe/admin/aparencia`);
  const form = page.locator("#appearance-carousel-form");
  await form.locator(`input[name=model][value=${model}]`).check();
  await form.locator("input[name=moves]").setChecked(moves);
  await Promise.all([page.waitForURL(/feito=carrossel/), form.locator("button[type=submit]").click()]);
  await page.close();
}

/** A page whose pictures from Google are served here, recording every host asked. */
async function opened(context) {
  const page = await context.newPage();
  const hosts = new Set();
  const errors = [];
  page.on("request", (request) => hosts.add(new URL(request.url()).host));
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route("https://books.google.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "image/png", body: PNG }),
  );
  await page.goto(`${base}/`);
  return { page, hosts, errors };
}

const status = (page) => page.locator("[data-carousel-status]").innerText();
const currentLink = (page) => page.locator(".carousel-item.is-current .carousel-link");
const focusedPosition = (page) =>
  page.evaluate(() => document.activeElement?.closest(".carousel-item")?.dataset.position ?? null);

/** Keyboard and buttons in `model`, with motion or with reduced motion (items 7, 10, 12). */
async function moves(browser, name, model, reducedMotion) {
  const label = `${name}, ${model}, ${reducedMotion}`;
  const context = await browser.newContext({ reducedMotion, viewport: { width: 1280, height: 900 } });
  const { page, hosts, errors } = await opened(context);
  const root = page.locator("[data-carousel]");
  await root.locator(".carousel-controls:not([hidden])").waitFor();
  assert.equal(await root.getAttribute("data-model"), model, label);
  assert.equal(await root.getAttribute("aria-roledescription"), "carousel", label);
  assert.equal(await root.locator(".carousel-link").count(), TITLES, label);
  const staged = model !== "strip";
  assert.equal(await root.evaluate((node) => node.classList.contains("is-live")), staged, label);

  // Tab reaches the previous and next buttons, then each cover's link (item 10).
  await page.locator("[data-carousel-step='-1']").focus();
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement?.dataset.carouselStep), "1", label);
  await page.keyboard.press("Tab");
  assert.equal(await focusedPosition(page), `Title 1 of ${TITLES}`, label);

  // The arrow keys move it while the focus is inside, and the live region says where.
  await page.keyboard.press("ArrowRight");
  assert.equal(await focusedPosition(page), `Title 2 of ${TITLES}`, label);
  assert.equal(await status(page), `Title 2 of ${TITLES}`, label);
  if (staged) {
    assert.equal(await currentLink(page).getAttribute("aria-current"), "true", label);
    assert.equal(await page.locator(".carousel-link[aria-current]").count(), 1, label);
  }
  await page.keyboard.press("ArrowLeft");
  assert.equal(await status(page), `Title 1 of ${TITLES}`, label);
  // Going back from the first cover loops to the last.
  if (staged) {
    await page.keyboard.press("ArrowLeft");
    assert.equal(await status(page), `Title ${TITLES} of ${TITLES}`, label);
    await page.keyboard.press("ArrowRight");
  }

  // The next button: one cover in Coverflow and Spotlight, one screen in Strip.
  await page.click("[data-carousel-step='1']");
  const said = await status(page);
  if (staged) assert.equal(said, `Title 2 of ${TITLES}`, label);
  else assert.match(said, new RegExp(`^Title \\d of ${TITLES}$`), label);

  if (model === "spotlight") {
    // The row of small covers picks another.
    const picks = page.locator(".carousel-picks .carousel-pick");
    assert.equal(await picks.count(), TITLES, label);
    await picks.nth(3).click();
    assert.equal(await status(page), `Title 4 of ${TITLES}`, label);
    assert.equal(await currentLink(page).getAttribute("href"), await root.locator(".carousel-link").nth(3).getAttribute("href"));
  }
  if (model === "coverflow") {
    // A click on a cover at the side brings it to the middle instead of opening it.
    const side = root.locator(".carousel-item").nth(2);
    await side.locator(".carousel-cover").click();
    assert.equal(await status(page), `Title 3 of ${TITLES}`, label);
    assert.equal(new URL(page.url()).pathname, "/", label);
    // With reduced motion no cover turns (item 12).
    const transform = await root.locator(".carousel-item").nth(3).evaluate((node) => getComputedStyle(node).transform);
    assert.equal(transform.startsWith("matrix3d"), reducedMotion === "no-preference", `${label}: ${transform}`);
  }
  if (staged) {
    const duration = await root.locator(".carousel-item").first().evaluate((node) => getComputedStyle(node).transitionDuration);
    assert.equal(duration.split(",").every((part) => part.trim() === "0s"), reducedMotion === "reduce", `${label}: ${duration}`);
  }

  // Each cover is drawn: the served pictures load over the sketch (items 6 and 8).
  await page.waitForFunction(() => document.querySelectorAll(".carousel-track .cover-stack.is-loaded").length > 0);
  assert.equal(await page.locator(".carousel-track img.cover-picture").first().getAttribute("alt"), "Livro de teste 6");
  // Doc 03, 9.12: no picture from a host other than the server and the source turned on.
  for (const asked of hosts) assert.ok(asked === host || asked === "books.google.com", `${label}: ${asked}`);
  assert.deepEqual(errors, [], label);
  await context.close();
}

/** "Turns by itself" (item 9): it moves every 5 seconds, Pause stops it for the visit,
 * and reduced motion never lets it move. */
async function turns(browser, name) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  const { page } = await opened(context);
  const pause = page.locator("[data-carousel-pause]");
  await pause.waitFor();
  assert.equal(await pause.innerText(), "Pause", name);
  // The Pause button comes first among the controls.
  const first = await page.locator(".carousel-controls button").first().getAttribute("data-carousel-pause");
  assert.equal(first, "", name);
  await page.mouse.move(5, 5);
  await page.waitForFunction(
    () => document.querySelector(".carousel-item.is-current")?.dataset.position.startsWith("Title 2 "),
    null,
    { timeout: 7000 },
  );
  // Moving by itself says nothing in the live region.
  assert.equal(await status(page), "", name);
  await pause.click();
  assert.equal(await pause.innerText(), "Play", name);
  // The choice holds on the next page of the visit.
  await page.goto(`${base}/`);
  await page.locator("[data-carousel-pause]").waitFor();
  assert.equal(await page.locator("[data-carousel-pause]").innerText(), "Play", name);
  await page.mouse.move(5, 5);
  await page.waitForTimeout(5600);
  assert.equal(await currentLink(page).locator("xpath=..").getAttribute("data-position"), `Title 1 of ${TITLES}`, name);
  await context.close();

  const still = await browser.newContext({ reducedMotion: "reduce", viewport: { width: 1280, height: 900 } });
  const { page: calm } = await opened(still);
  await calm.locator(".carousel-controls:not([hidden])").waitFor();
  assert.equal(await calm.locator("[data-carousel-pause]").isVisible(), false, name);
  await calm.mouse.move(5, 5);
  await calm.waitForTimeout(5600);
  assert.equal(await currentLink(calm).locator("xpath=..").getAttribute("data-position"), `Title 1 of ${TITLES}`, name);
  await still.close();
}

/** Without scripts every model is a row of links that scrolls; on a phone Coverflow
 * shows the middle cover and half of each neighbour (items 11 and 13). */
async function plain(browser, name) {
  const context = await browser.newContext({ javaScriptEnabled: false, viewport: { width: 1280, height: 900 } });
  const page = await context.newPage();
  await page.route("https://books.google.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "image/png", body: PNG }),
  );
  await page.goto(`${base}/`);
  assert.equal(await page.locator(".carousel-controls").isVisible(), false, name);
  const overflow = await page.locator(".carousel-track").evaluate((node) => getComputedStyle(node).overflowX);
  assert.equal(overflow, "auto", name);
  assert.equal(await page.locator(".carousel-link").count(), TITLES, name);
  await context.close();

  // Reduced motion draws it flat at once, so the boxes are where they settle.
  const phone = await browser.newContext({ reducedMotion: "reduce", viewport: { width: 375, height: 800 } });
  const { page: small } = await opened(phone);
  await small.locator("[data-carousel].is-live").waitFor();
  const width = await small.locator(".carousel-track").evaluate((node) => node.getBoundingClientRect());
  const neighbour = await small.locator(".carousel-item").nth(1).evaluate((node) => node.getBoundingClientRect());
  assert.ok(neighbour.left < width.right && neighbour.right > width.right, `${name}: ${JSON.stringify([width, neighbour])}`);
  await phone.close();
}

/** Every cover has the same shape, whatever its picture's (item 6). */
async function shapes(browser, name, model) {
  const label = `${name}, ${model}`;
  const context = await browser.newContext({ reducedMotion: "reduce", viewport: { width: 1280, height: 900 } });
  const page = await context.newPage();
  await page.route("https://books.google.com/**", (route) => {
    const id = Number(new URL(route.request().url()).searchParams.get("id").slice(3));
    route.fulfill({ status: 200, contentType: "image/png", body: picture(...SHAPES[id % TITLES].size) });
  });
  await page.goto(`${base}/`);
  await page.locator(".carousel-controls:not([hidden])").waitFor();
  // Lazy pictures of far covers load when asked for.
  await page.locator(".carousel-track img.cover-picture").evaluateAll((images) => {
    for (const image of images) image.loading = "eager";
  });
  await page.waitForFunction(
    (count) => document.querySelectorAll(".carousel-track .cover-stack.is-loaded").length === count,
    SHAPES.filter((shape) => !shape.failed).length,
  );
  const drawn = await page.locator(".carousel-track .carousel-item").evaluateAll((items) =>
    items.map((item) => {
      const stack = item.querySelector(".cover-stack");
      const image = stack.querySelector("img.cover-picture");
      const box = (node) => (node ? [node.offsetWidth, node.offsetHeight].join("x") : null);
      return {
        id: Number(item.querySelector(".carousel-link").getAttribute("href").split("/").pop()),
        stack: box(stack),
        image: box(image),
        fit: image ? getComputedStyle(image).objectFit : null,
        backdrop: box(stack.querySelector(".cover-backdrop")),
        clipped: getComputedStyle(stack).overflow === "hidden",
      };
    }),
  );
  assert.equal(new Set(drawn.map((cover) => cover.stack)).size, 1, `${label}: ${JSON.stringify(drawn)}`);
  const [width, height] = drawn[0].stack.split("x").map(Number);
  assert.equal(width * 3, height * 2, `${label}: ${drawn[0].stack}`);
  for (const cover of drawn) {
    const shape = SHAPES[cover.id % TITLES];
    const expected = shape.failed
      ? { image: null, fit: null, backdrop: null }
      : { image: cover.stack, fit: shape.framed ? "contain" : "cover", backdrop: shape.framed ? cover.stack : null };
    assert.deepEqual({ image: cover.image, fit: cover.fit, backdrop: cover.backdrop }, expected, `${label}: ${shape.size}`);
    assert.ok(cover.clipped, label);
  }
  await context.close();
}

try {
  // Before the library chooses, the carousel is Coverflow and turns by itself (items 7, 9).
  // The server answers while its index is still being filled, and until then the home has
  // the strip of new titles in its place (item 5).
  const deadline = Date.now() + 15000;
  let fresh;
  do {
    fresh = await (await fetch(`${base}/`)).text();
  } while (!fresh.includes("data-carousel") && Date.now() < deadline);
  assert.match(fresh, /data-carousel data-model="coverflow" data-moves /);
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      for (const model of ["strip", "coverflow", "spotlight"]) {
        await choose(browser, model, false);
        for (const reducedMotion of ["no-preference", "reduce"]) await moves(browser, name, model, reducedMotion);
        await shapes(browser, name, model);
      }
      await choose(browser, "coverflow", true);
      await turns(browser, name);
      await plain(browser, name);
      console.log(`${name}: the home carousel moves by keyboard and buttons in every model`);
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
