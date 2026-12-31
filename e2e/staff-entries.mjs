// SPDX-License-Identifier: GPL-3.0-or-later
// No staff entry without a destination (docs/UI_BIBFRAME_INTERACTION_SPEC.md, §22 items 16
// and 17; evolution roadmap item W1-2). By keyboard only: the Administration module of the
// home opens its page, the Circulation module its hub page and that page its screens and the
// other hubs (item 19, W1-5b), Alt+L opens the library's lists, "Show all" and the "Go to" scope
// find a screen by a word (item 18, W1-5c), and an address nothing answers shows the not-found
// page with the focus in the header's field. In each hub the bar starts in that hub's search
// and "New" with what is created there (items 4 and 7, W2-10), and a screen the account pins
// opens with the letter it chose (personal-navigation.md). The header fits every width from a phone's up,
// with the active branch in sight and its menus on the screen (item 2).
//
// Usage: node staff-entries.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node staff-entries.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];
const password = "synthetic-admin-password";

function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-entries-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  execFileSync(
    binary,
    ["staff", "add", "--data-dir", dir, "--login", "admin", "--admin", "--patrons", "--circulation", "--cataloguing"],
    { env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password } },
  );
  // Two branches, so the header offers the change; the first has a long name.
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  db.exec("INSERT INTO branches (id, name) VALUES (1, 'Biblioteca Central Íris Quaresma de Andrade'), (2, 'Sul')");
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
    server.on("exit", (code) => reject(new Error(`server exited ${code}: ${output}`)));
  });
  return { server, base };
}

const focused = (page) => page.evaluate(() => document.activeElement?.id ?? "");

async function signIn(page, base, opens) {
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", "admin");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(`${base}${opens}`);
}

async function check(name, browser, base) {
  const context = await browser.newContext({ locale: "en-US" });
  const page = await context.newPage();
  await signIn(page, base, "/equipe");

  // The Administration module, reached and opened by keyboard.
  const module = page.locator('.module-link[href="/equipe/admin"], a.module-card[href="/equipe/admin"]');
  await module.focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/admin`);
  await page.locator("main h1").waitFor();
  assert.equal(await page.locator("main h1").textContent(), "Administration", name);
  assert.ok((await page.locator("main .hub-section a").count()) >= 3, `${name}: the administration screens`);
  assert.equal(await focused(page), "bar-query", `${name}: the focus on the Administration page`);
  // Each screen it lists opens.
  for (const href of await page.locator("main .hub-section a").evaluateAll((links) => links.map((link) => link.getAttribute("href")))) {
    const answer = await context.request.get(`${base}${href}`, { headers: { Accept: "text/html" } });
    assert.equal(answer.status(), 200, `${name}: ${href}`);
  }

  // A hub page by keyboard (§22 item 19, W1-5b): from the home, the Circulation module opens
  // its page; "Do now" comes first, and its first entry opens the check-in desk.
  await page.goto(`${base}/equipe`);
  await page.locator('main a[href="/equipe/modulo/circulacao"]').first().focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/modulo/circulacao`);
  assert.equal(await page.locator("main h1").textContent(), "Circulation", name);
  assert.equal(await page.locator("main .hub-section h2").first().textContent(), "Do now", name);
  assert.equal(await focused(page), "bar-query", `${name}: the focus on the hub page`);
  await page.locator("main .hub-section a").first().focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/circulacao/devolucao`);
  // Every other hub is one step away, by the line under the sections.
  await page.goto(`${base}/equipe/modulo/circulacao`);
  await page.locator('main .hub-others a[href="/equipe/modulo/catalogo"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/modulo/catalogo`);
  assert.equal(await page.locator("main h1").textContent(), "Catalog", name);

  // Alt+L opens the lists from any staff page, a text field included.
  assert.equal(await focused(page), "bar-query", name);
  await page.keyboard.press("Alt+KeyL");
  await page.waitForURL(`${base}/equipe/listas`);

  // The system map and "Go to" (§22 item 18, W1-5c): "Show all" opens the map with the focus
  // in its filter, a word typed there opens the one screen it names, and the bar's "Go to"
  // scope does the same from any page. Alt+M is not bound until the browser and screen
  // reader check, so the scope is chosen as any other without a letter.
  await page.goto(`${base}/equipe`);
  await page.locator('main a.sub-action[href="/equipe/mapa"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/mapa`);
  assert.equal(await page.locator("main h1").textContent(), "System map", name);
  assert.equal(await focused(page), "map-query", `${name}: the focus on the map`);
  await page.keyboard.type("feriado");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/admin/calendario**`);
  await page.goto(`${base}/equipe/modulo/catalogo`);
  await page.locator('#staff-bar label:has(input[name=escopo][value=ir])').click();
  await page.locator("#bar-query").fill("holiday");
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/admin/calendario**`);

  // What the account puts first (personal-navigation.md, W2-10), by keyboard: "Customize"
  // opens its page, a screen pinned with a letter opens with Alt and that letter from any
  // field, and leaving the page with changes not saved asks first.
  await page.goto(`${base}/equipe`);
  await page.locator('main a.sub-action[href="/equipe/navegacao"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/navegacao`);
  await page.getByLabel("Pinned screen 1", { exact: true }).selectOption("/equipe/admin/calendario");
  await page.getByLabel("Letter of pinned screen 1").selectOption("g");
  await page.locator("select[name=ordem-administration]").selectOption("1");
  // By a link or by the address: neither leaves without asking.
  for (const leave of [() => page.locator('header a[href="/equipe"]').first().click(), () => page.goto(`${base}/equipe`)]) {
    const asked = page.waitForEvent("dialog");
    const leaving = leave().catch(() => {});
    const dialog = await asked;
    assert.equal(dialog.type(), "beforeunload", `${name}: leaving with changes not saved`);
    await dialog.dismiss();
    await leaving;
  }
  await page.getByRole("button", { name: "Save my navigation" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/navegacao?salvo=1`);
  await page.goto(`${base}/equipe/acervo`);
  await page.locator("#bar-query").focus();
  await page.keyboard.press("Alt+KeyG");
  await page.waitForURL(`${base}/equipe/admin/calendario**`);
  await page.goto(`${base}/equipe`);
  assert.equal(await page.locator("main .home-pins a").getAttribute("href"), "/equipe/admin/calendario", name);
  await page.goto(`${base}/equipe/navegacao`);
  await page.getByRole("button", { name: "Back to the standard" }).click();
  await page.waitForURL(`${base}/equipe/navegacao?salvo=1`);

  // How the account likes its interface (account-preferences.md, W4-08), by keyboard: the
  // lines of the tables take the space chosen, the catalog opens in the view chosen, and
  // both and the first screen are there in another browser, after its sign-in.
  await page.goto(`${base}/equipe/acervo`);
  assert.equal(await page.locator("[data-zoom-screen=catalog]").getAttribute("data-zoom"), "compact", name);
  await page.keyboard.press("Alt+KeyZ");
  await page.keyboard.press("Alt+KeyZ");
  const lines = async (on) => {
    await on.goto(`${base}/equipe/preferencias`);
    return on.evaluate(() => {
      const main = document.querySelector("main");
      main.insertAdjacentHTML("beforeend", '<table class="notice-table" id="probe"><tbody><tr><td>1</td></tr></tbody></table>');
      return getComputedStyle(document.querySelector("#probe td")).paddingTop;
    });
  };
  assert.equal(await lines(page), "8px", `${name}: the standard lines`);
  await page.goto(`${base}/equipe`);
  await page.locator("summary.user-chip").focus();
  await page.keyboard.press("Enter");
  await page.locator('.staff-bar .menu a[href="/equipe/preferencias"]').focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/preferencias`);
  await page.getByLabel("First screen").selectOption("/equipe/admin/calendario");
  await page.getByLabel("Lines of the tables").selectOption("compact");
  await page.getByLabel("Screens with a compact and a full view").selectOption("full");
  await page.getByRole("button", { name: "Save my preferences" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/preferencias?salvo=1`);
  assert.equal(await lines(page), "2px", `${name}: compact lines`);
  await page.goto(`${base}/equipe/acervo`);
  assert.equal(await page.locator("[data-zoom-screen=catalog]").getAttribute("data-zoom"), "full", name);
  const elsewhere = await browser.newContext({ locale: "en-US" });
  const second = await elsewhere.newPage();
  // The first screen opens after the sign-in.
  await signIn(second, base, "/equipe/admin/calendario**");
  assert.equal(await lines(second), "2px", `${name}: the lines on another computer`);
  await second.getByRole("button", { name: "Back to the standard" }).click();
  await second.waitForURL(`${base}/equipe/preferencias?salvo=1`);
  await elsewhere.close();
  assert.equal(await lines(page), "8px", `${name}: back to the standard in the first browser`);

  // The sounds of the desk and the language of the account (items 25 to 30). The browser
  // cannot hear, so the page says which sound it played: "!" for attention.
  await page.goto(`${base}/equipe/preferencias`);
  await page.getByRole("button", { name: "Try the sounds" }).focus();
  await page.keyboard.press("Enter");
  await page.locator("[data-sound-try] [role=status]").filter({ hasText: /./ }).waitFor();
  await page.getByLabel("Sounds of the desk").selectOption("attention");
  await page.getByLabel("Language of the staff interface").selectOption("pt-BR");
  await page.getByRole("button", { name: "Save my preferences" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForURL(`${base}/equipe/preferencias?salvo=1`);
  assert.equal(await page.locator("html").getAttribute("lang"), "pt-BR", name);
  assert.equal(await page.locator("main h1").textContent(), "Minhas preferências", name);
  const sounded = () => page.evaluate(() => document.documentElement.dataset.sounded ?? "");
  await page.goto(`${base}/equipe/circulacao/devolucao`);
  assert.equal(await sounded(), "", `${name}: no sound before a reading`);
  await page.locator("#checkin-barcode").fill("NOBODY-HAS-IT");
  await page.keyboard.press("Enter");
  await page.locator("main .strip-refused").waitFor();
  await page.waitForFunction(() => document.documentElement.dataset.sounded === "!", null, { timeout: 5000 });
  await page.goto(`${base}/equipe/preferencias`);
  await page.getByRole("button", { name: "Voltar ao padrão" }).click();
  await page.waitForURL(`${base}/equipe/preferencias?salvo=1`);
  assert.equal(await page.locator("html").getAttribute("lang"), "en", `${name}: back to the library's language`);

  // The bar and "New" follow the hub (§22 items 4 and 7, W2-10): each hub page takes a
  // search typed at once to its own list, and Alt+N starts with what the hub creates.
  const hubs = [
    ["circulacao", "Patrons", null, "/equipe/leitores?q=arado"],
    ["leitores", "Patrons", "New patron", "/equipe/leitores?q=arado"],
    ["catalogo", "Catalog", "New record", "/equipe/acervo?q=arado"],
    ["autoridades", "Authorities", null, "/equipe/acervo/autoridades?q=arado"],
    ["periodicos", "Subscriptions", "New subscription", "/equipe/periodicos/assinaturas?busca=arado"],
    ["aquisicoes", "Orders", "New basket", "/equipe/aquisicao/linhas?titulo=arado"],
    ["portal", "News and pages", "New news item", "/equipe/conteudo?q=arado"],
  ];
  for (const [hub, scope, creates, list] of hubs) {
    const at = `${name}: the ${hub} hub`;
    await page.goto(`${base}/equipe/modulo/${hub}`);
    assert.equal((await page.locator("#bar-scope-label").textContent()).trim(), scope, at);
    if (creates) {
      await page.keyboard.press("Alt+KeyN");
      const first = page.locator("#staff-bar .bar-new .dropdown li").first();
      assert.equal((await first.textContent()).trim(), creates, `${at}: "New" starts with it`);
      assert.equal(await page.locator("#staff-bar .bar-new .dropdown-divider").count(), 1, `${at}: the line after its own`);
      await page.keyboard.press("Escape");
    }
    await page.locator("#bar-query").fill("arado");
    await page.locator("#bar-query").press("Enter");
    await page.waitForURL(`${base}${list}`);
    assert.equal((await page.locator("#bar-scope-label").textContent()).trim(), scope, `${at}: its list keeps the scope`);
  }

  // An address nothing answers: the page in the frame, ready for a search.
  const missing = await page.goto(`${base}/equipe/nao-existe`);
  assert.equal(missing.status(), 404, name);
  assert.equal(await page.locator("main h1").textContent(), "Nothing at this address", name);
  // The browser moves an `autofocus` after the load event, so the script waits for it.
  await page
    .waitForFunction(() => document.activeElement?.id === "bar-query", null, { timeout: 5000 })
    .catch(() => {});
  assert.equal(await focused(page), "bar-query", `${name}: the focus on the not-found page`);
  assert.ok(await page.locator("#staff-bar details.menu").first().isVisible(), `${name}: the full header`);

  // The header at each width (§22 item 2): the page never scrolls sideways, every tool stays
  // in sight, the active branch's name is readable, and each menu opens inside the screen.
  const tools = "#staff-bar .top-row :is(.icon-btn, .staff-brand, .new-btn, .tool-btn, .branch-chip, .user-chip)";
  for (const width of [320, 360, 390, 430, 600, 736, 760, 960, 1024, 1152, 1280]) {
    await page.setViewportSize({ width, height: 840 });
    for (const path of ["/equipe", "/equipe/circulacao/devolucao", "/equipe/modulo/aquisicoes"]) {
      await page.goto(`${base}${path}`);
      const at = `${name}: ${path} at ${width} px`;
      const wide = () => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      assert.equal(await wide(), 0, `${at}: the page is wider than the screen`);
      const boxes = await page.locator(tools).evaluateAll((all) =>
        all.map((tool) => {
          const { left, right, width, height } = tool.getBoundingClientRect();
          return { what: tool.className, left, right, width, height };
        }),
      );
      assert.equal(boxes.length, 9, `${at}: the tools of the first row`);
      for (const box of boxes) {
        assert.ok(box.width > 0 && box.height > 0 && box.left >= 0 && box.right <= width, `${at}: ${JSON.stringify(box)}`);
      }
      const branch = await page.locator("#staff-bar .branch-name").boundingBox();
      assert.ok(branch.width >= 60, `${at}: ${branch.width} px for the active branch's name`);
      // The check-in desk names the branch too, in whole words.
      const label = page.locator("main .desk-branch");
      if ((await label.count()) > 0) assert.ok((await label.boundingBox()).width >= 60, `${at}: the desk's branch is squeezed`);
    }
    for (const menu of [".bar-new", ".branch-menu", ".menu:has(> .user-chip)"]) {
      const opener = page.locator(`#staff-bar ${menu} > summary`);
      await opener.click();
      const box = await page.locator(`#staff-bar ${menu} > .dropdown`).boundingBox();
      assert.ok(box.x >= 0 && box.x + box.width <= width, `${name}: ${menu} opens off the screen at ${width} px`);
      await opener.click();
    }
  }
  await context.close();
}

const dir = library();
const { server, base } = await serve(dir);
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(name, browser, base);
    } finally {
      await browser.close();
    }
    console.log(`${name}: the staff entries lead somewhere and the not-found page is ready for a search`);
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
