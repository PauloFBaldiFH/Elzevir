// SPDX-License-Identifier: GPL-3.0-or-later
// The ten interaction questions of `CLAUDE.md`, asked of every screen of the registry
// (docs/specs/interface/screen-conformance.md; roadmap item T-CONF-01). One server with a
// fictional library (`screen-library.sql`) answers every address of
// `data/elzevir/staff-screens.json`; what a browser can see is measured, and compared with the
// report kept in `data/elzevir/screen-conformance.tsv`, one line per screen. What the walk
// cannot prove is "?", never "yes".
//
// Usage: node screen-conformance.mjs <elzevir binary> [--write]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import * as playwright from "playwright";

const [binary, option] = process.argv.slice(2);
assert.ok(binary, "usage: node screen-conformance.mjs <elzevir binary> [--write]");
const repository = fileURLToPath(new URL("..", import.meta.url));
const registry = JSON.parse(readFileSync(join(repository, "data/elzevir/staff-screens.json"), "utf8"));
const REPORT = join(repository, "data/elzevir/screen-conformance.tsv");
const password = "synthetic-conformance-password";

// The addresses that are not the route with 1 in place of each parameter.
const ADDRESSES = {
  "/equipe/acervo/cordas/{block}": "/equipe/acervo/cordas/obra-1",
  "/equipe/acervo/exemplares/numeros/{id}": "/equipe/acervo/exemplares/numeros/904",
  "/equipe/acervo/registros/lote/{number}": "/equipe/acervo/registros/lote/901",
  "/equipe/acervo/registros/lote/{number}/desfazer": "/equipe/acervo/registros/lote/901/desfazer",
  "/equipe/leitores/lotes/{id}": "/equipe/leitores/lotes/902",
  "/equipe/periodicos/assinaturas/lotes/{id}": "/equipe/periodicos/assinaturas/lotes/903",
  "/equipe/pagina/{address}": "/equipe/pagina/fictional-page",
  "/equipe/conteudo/nova": "/equipe/conteudo/nova?kind=news",
  "/equipe/leitores/carteirinhas": "/equipe/leitores/carteirinhas?leitor=1",
  "/equipe/etiquetas/etiqueta": "/equipe/etiquetas/etiqueta?codigo=000001",
  "/equipe/portal/buscas-sem-resultado/autoridade": "/equipe/portal/buscas-sem-resultado/autoridade?termo=fictional",
  "/equipe/relatorios/estudio/modelo": "/equipe/relatorios/estudio/modelo?template=bibliographic",
  "/equipe/relatorios/instituicao/{id}": "/equipe/relatorios/instituicao/2",
  "/equipe/relatorios/estudio/{id}/instituicao": "/equipe/relatorios/estudio/2/instituicao",
  "/equipe/relatorios/estudio/{id}/agendas": "/equipe/relatorios/estudio/2/agendas",
  "/equipe/relatorios/estudio/{id}/agendas/{schedule}": "/equipe/relatorios/estudio/2/agendas/1",
  "/equipe/relatorios/estudio/{id}/guardados/{result}": "/equipe/relatorios/estudio/2/guardados/1",
  "/equipe/relatorios/estudio/recebido/{id}/{revision}": "/equipe/relatorios/estudio/recebido/3/1",
  "/equipe/aquisicao/notas-fiscais/{id}/receber/{line}": "/equipe/aquisicao/notas-fiscais/1/receber/2",
};

/** The fictional library, with an account that may do everything and one that only signs in. */
function library() {
  const dir = mkdtempSync(join(tmpdir(), "elzevir-screens-"));
  writeFileSync(join(dir, "elzevir.lock"), "");
  // Nothing listens at these addresses: the screens that need them only have to open.
  writeFileSync(
    join(dir, "elzevir.toml"),
    '[notices.email]\nfrom = "library@example.org"\nhost = "127.0.0.1"\nport = 9\nsecurity = "none"\n',
  );
  for (const login of ["everything", "terminal", "newcomer"]) {
    execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", login], {
      env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
    });
  }
  execFileSync(binary, ["import", "--data-dir", dir, join(repository, "crates/elzevir/tests/data/advanced-search-fictional.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const names = readFileSync(join(repository, "crates/elzevir-app/src/staff.rs"), "utf8").matchAll(/Self::\w+ => "([a-z_]+)"/g);
  const allow = db.prepare("INSERT OR IGNORE INTO staff_permissions (staff_id, permission) VALUES (1, ?)");
  for (const [, name] of names) allow.run(name);
  const modules = JSON.parse(readFileSync(join(repository, "data/elzevir/modules.json"), "utf8")).modules;
  const switchOn = db.prepare("INSERT INTO module_settings VALUES (?, 1, 1)");
  for (const { key } of modules) switchOn.run(key);
  db.exec(readFileSync(new URL("screen-library.sql", import.meta.url), "utf8"));
  db.close();
  return dir;
}

async function serve(dir) {
  // Every way out goes to an address where nothing listens: no answer depends on the network.
  const closed = Object.fromEntries(["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "https_proxy", "http_proxy", "all_proxy"].map((name) => [name, "http://127.0.0.1:9"]));
  const server = spawn(binary, ["serve", "--data-dir", dir, "--listen", "127.0.0.1:0", "--insecure-cookies"], {
    env: { ...process.env, ...closed, NO_PROXY: "", no_proxy: "" },
  });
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

async function signIn(browser, base, login) {
  // The desk without the network keeps a worker, which would answer for the server.
  const context = await browser.newContext({ locale: "en-US", serviceWorkers: "block" });
  const page = await context.newPage();
  await page.goto(`${base}/equipe/login`);
  await page.fill("#login", login);
  await page.fill("#password", password);
  await page.press("#password", "Enter");
  await page.waitForURL((url) => !url.pathname.endsWith("/login"));
  await page.close();
  return context;
}

/** Opens `address`. An answer 503 asks to wait: the imports read one file at a time. */
async function visit(page, address) {
  for (let left = 10; ; left--) {
    const response = await page.goto(address).catch(() => null);
    if (response?.status() !== 503 || left === 0) return response;
    await page.waitForTimeout(100);
  }
}

/** Runs `work` for every one of `all`, on four pages of `context` at once. */
async function each(context, all, work) {
  const left = [...all];
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      const page = await context.newPage();
      page.on("dialog", (dialog) => dialog.accept().catch(() => {}));
      while (left.length > 0) await work(page, left.shift());
      await page.close();
    }),
  );
}

/** Sends the first form of the page at `path` whose action is `action`, with `values`. */
async function submit(context, base, path, action, values, files = {}) {
  const page = await context.newPage();
  await page.goto(base + path);
  const form = page.locator(`main form[action="${action}"]`).first();
  for (const [name, value] of Object.entries(values)) {
    const field = form.locator(`[name="${name}"]`).first();
    if (value === true) await field.check();
    else await field.fill(value);
  }
  for (const [name, file] of Object.entries(files)) await form.locator(`[name="${name}"]`).setInputFiles(file);
  await Promise.all([page.waitForNavigation(), form.evaluate((sent) => sent.requestSubmit())]);
  const address = new URL(page.url()).pathname;
  await page.close();
  return address;
}

const literal = (route) => route.split("/").filter((part) => !part.startsWith("{")).length;
const declared = [...registry.screens, ...registry.support].map((entry) => entry.route);

/** The declared route that answers `path`: the one with the most parts written out. */
function routeOf(path) {
  const parts = path.split("/");
  return declared
    .filter((route) => {
      const wanted = route.split("/");
      return wanted.length === parts.length && wanted.every((part, at) => part === parts[at] || (part.startsWith("{") && parts[at] !== ""));
    })
    .sort((a, b) => literal(b) - literal(a))[0];
}

/** What a page shows, read in the browser. Types in each form, so it is the page's last use. */
function look() {
  const main = document.querySelector("main");
  const active = document.activeElement;
  const all = (selector, inside = main) => [...(inside?.querySelectorAll(selector) ?? [])];
  const plain = (text) => text.replace(/[\u2066-\u2069]/g, "").replace(/\s+/g, " ").trim();
  const editable = (field) =>
    !["hidden", "submit", "button", "reset"].includes(field.type) &&
    !["BUTTON", "FIELDSET", "OUTPUT", "OBJECT"].includes(field.tagName) &&
    !field.disabled &&
    !field.readOnly;
  const posts = all("form").filter((form) => form.getAttribute("method")?.toLowerCase() === "post");
  const filled = posts.map((form) => [...form.elements].filter(editable));
  const types = ["text", "textarea", "search", "number", "email", "url", "tel"];
  // Whether the browser would ask before leaving with a change in one of the fields.
  const asks = (fields) => {
    const field = fields.find((one) => types.includes(one.type) && one.checkVisibility()) ?? fields.find((one) => types.includes(one.type)) ?? fields.find((one) => one.type === "checkbox");
    if (!field) return null;
    const change = (value) => {
      if (field.type === "checkbox") field.checked = value;
      else field.value = value;
      for (const name of ["input", "change"]) field.dispatchEvent(new Event(name, { bubbles: true }));
    };
    const before = field.type === "checkbox" ? field.checked : field.value;
    change(field.type === "checkbox" ? !before : field.type === "number" ? "7" : `${before}x`);
    const asked = !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    change(before);
    return asked;
  };
  const tables = all("table").map((table) => [...table.tBodies].reduce((sum, body) => sum + body.rows.length, 0));
  const lists = all("ul, ol").map((list) => list.children.length);
  const outside = main?.cloneNode(true);
  for (const table of all("table, ul, ol, select, script", outside)) table.remove();
  const heads = all("h1");
  return {
    framed: document.querySelector("#bar-query") !== null,
    heads: heads.length,
    focus: active === document.body || active === null ? "" : active.id || active.name || active.tagName,
    links: [...document.querySelectorAll("a[href], form[action], button[formaction], [hx-get]")]
      .map((link) => link.getAttribute("href") ?? link.getAttribute("formaction") ?? link.getAttribute("hx-get") ?? link.getAttribute("action"))
      .filter((address) => address?.startsWith("/equipe")),
    back: all("a[href]").map((link) => new URL(link.href).pathname),
    posts: posts.length,
    sent: filled.filter((fields) => fields.length > 0).length,
    asks: filled.filter((fields) => fields.length > 1).map(asks),
    versions: all("form input[type=hidden]").some((field) => /vers|revision/.test(field.name)),
    codes: all("input").some((field) => editable(field) && /barcode|codigo/i.test(field.name)),
    rows: Math.max(0, ...tables, ...lists.filter((length) => length >= 40)),
    table: tables.length > 0,
    more: all("a[rel=next]").length > 0,
    numbers: (plain(outside?.textContent ?? "").match(/\d[\d,.]*/g) ?? []).map((text) => Number(text.replace(/[,.]/g, ""))),
    ordered: all("[aria-sort], a[href*='ordem='], select[name=ordem], [data-order]").length > 0,
    raw: /\{\$|⟨|\b(?:undefined|NaN)\b/.test(main?.textContent ?? ""),
  };
}

const answer = (yes) => (yes ? "yes" : "no");

/** Whether the screen shows how many there are and nothing is cut in silence. */
function wholeList(seen) {
  const total = seen.numbers.some((number) => (seen.more ? number > seen.rows && number < 1000 : number === seen.rows));
  return total && seen.ordered;
}

/** The ten answers for a screen that opened. */
function answers(screen, seen, reached, refused) {
  const hub = registry.hubs.find((one) => one.key === screen.hub)?.route ?? "/equipe";
  // The name of a parameter is each screen's own: `{id}` and `{number}` are the same part.
  const shape = (route) => route.replace(/\{[^}]+\}/g, "{}");
  const above = registry.screens.map((one) => one.route).filter((route) => shape(screen.route).startsWith(`${shape(route)}/`) && route !== "/equipe");
  const ways = [hub, screen.from, ...above].filter(Boolean);
  // The home and the hub pages have the way back in the header, which every page carries.
  const back = screen.kind === "hub" || screen.hub === "home" || seen.back.some((path) => ways.includes(routeOf(path)));
  const typed = seen.asks.filter((asked) => asked !== null);
  let lists = "n/a";
  if (seen.rows >= 40) lists = answer(wholeList(seen));
  else if (seen.table || ["worklist", "register"].includes(screen.kind)) lists = "?";
  return [
    answer(seen.framed && seen.heads === 1 && back),
    reached ? "yes" : "?",
    seen.focus === "" ? "no" : seen.sent > 0 ? "?" : "yes",
    seen.codes ? "?" : "n/a",
    lists,
    seen.posts > 0 ? "?" : "n/a",
    refused,
    typed.includes(false) ? "no" : seen.versions ? "?" : seen.posts > 0 ? "yes" : "n/a",
    seen.posts > 0 ? "?" : "n/a",
    answer(!seen.raw),
  ];
}

/** Makes, by the screens themselves, what is not worth writing in SQL. */
async function operate(context, base) {
  const made = {};
  const make = async (route, ...how) => {
    made[route] = await submit(context, base, ...how);
  };
  const shelf = "/equipe/acervo/inventario/estante";
  await make(`${shelf}/{id}`, shelf, shelf, { call_number_from: "869" });
  const deposit = "/equipe/acervo/instancia/1/deposito";
  await make("/equipe/repositorio/{deposit}", deposit, deposit, {});
  const agendas = "/equipe/relatorios/estudio/2/agendas";
  await submit(context, base, agendas, agendas, { nome: "Every Monday", dia: true, hora: "08:00", conta: true });
  const run = "/equipe/relatorios/estudio/2/rodar";
  await submit(context, base, run, run, {});
  const group = "/equipe/leitores/quitacoes/turma";
  await make(`${group}/{id}`, group, group, { cards: "900370" });
  const staged = { origin: "Fictional source" };
  const csv = (name, text) => ({ file: { name, mimeType: "text/csv", buffer: Buffer.from(text) } });
  const patrons = "/equipe/importar/leitores";
  await make(`${patrons}/{id}`, patrons, patrons, staged, csv("patrons.csv", "card,name\nF-1,Fictional Person\n"));
  // The bin receives an Instance, as from the results list: the preview, then the confirmation.
  const page = await context.newPage();
  const bin = "/equipe/acervo/lixeira";
  await page.goto(base + bin);
  made[`${bin}/{deletion}`] = await page.evaluate(async (list) => {
    const parse = async (response) => new DOMParser().parseFromString(await response.text(), "text/html");
    const send = async (address, fields) => parse(await fetch(address, { method: "POST", body: new URLSearchParams(fields) }));
    const csrf = document.querySelector("input[name=csrf]").value;
    const preview = await send("/equipe/acervo/registros/exclusao", { csrf, instances: "150", works: "" });
    const form = preview.querySelector('form[action$="/confirmar"]');
    const fields = Object.fromEntries([...form.querySelectorAll("input[type=hidden]")].map((field) => [field.name, field.value]));
    await send(form.getAttribute("action"), { ...fields, emptied: "Stay" });
    const listed = await parse(await fetch(list));
    return [...listed.querySelectorAll("main a[href]")].map((link) => link.getAttribute("href")).find((href) => /lixeira\/\d+$/.test(href));
  }, bin);
  assert.ok(made[`${bin}/{deletion}`], "the deleted Instance is in the bin");
  made[`${bin}/{deletion}/para-sempre`] = `${made[`${bin}/{deletion}`]}/para-sempre`;
  await page.close();
  return made;
}

async function walk(browser, base) {
  const context = await signIn(browser, base, "everything");
  const newcomer = await signIn(browser, base, "newcomer");
  const made = await operate(context, base);
  const addressOf = ({ route }) => made[route] ?? ADDRESSES[route] ?? route.replace(/\{[^}]+\}/g, "1");
  const seen = new Map();
  const status = new Map();
  const open = async (page, screen) => {
    const response = await visit(page, base + addressOf(screen));
    status.set(screen.route, response?.status() ?? 0);
    // A page only for printing, or an answer that is no page of the staff frame, stays unseen.
    if (response?.status() !== 200) return;
    // The initial focus comes as the page is drawn, a moment after the load.
    await page.waitForFunction(() => document.activeElement !== document.body, null, { timeout: 5000 }).catch(() => {});
    const found = await page.evaluate(look);
    found.links = found.links.map((address) => address.split(/[?#]/)[0]);
    seen.set(screen.route, found);
  };
  // Without a file read, the preview goes back to the list with a refusal kept for its next
  // opening, which would be this script's own when both open at once: so it opens alone, last.
  const preview = "/equipe/circulacao/offline/conferir";
  await each(context, registry.screens.filter(({ route }) => route !== preview), open);
  await each(context, registry.screens.filter(({ route }) => route === preview), open);
  // From each hub's page by links and forms alone, plus the bar's two searches.
  const found = new Set(registry.hubs.map((hub) => hub.route));
  const searches = [...registry.scopes].map((scope) => scope.screen);
  const queue = ["/equipe", ...found, ...searches];
  const read = new Set();
  const extra = new Map();
  for (const address of ["/equipe/leitores?q=Fictional", "/equipe/acervo?q=norte"]) {
    const page = await context.newPage();
    await page.goto(base + address);
    extra.set(address.split("?")[0], (await page.evaluate(look)).links.map((link) => link.split(/[?#]/)[0]));
    await page.close();
  }
  while (queue.length > 0) {
    const route = queue.shift();
    if (read.has(route)) continue;
    read.add(route);
    for (const link of [...(seen.get(route)?.links ?? []), ...(extra.get(route) ?? [])]) {
      const to = routeOf(link);
      if (to && !read.has(to)) queue.push(to);
    }
  }
  const refused = new Map();
  await each(newcomer, registry.screens, async (page, screen) => {
    const response = await visit(page, base + addressOf(screen));
    if (response?.status() === 200) return refused.set(screen.route, "n/a");
    if (response?.status() !== 403) return refused.set(screen.route, status.get(screen.route) === 200 ? "no" : "?");
    const explains = await page.evaluate(() => document.querySelector("#bar-query") !== null && document.querySelectorAll("main h1").length === 1);
    refused.set(screen.route, answer(explains));
  });
  const lines = new Map();
  for (const screen of registry.screens) {
    const page = seen.get(screen.route);
    const reached = read.has(screen.route);
    lines.set(
      screen.route,
      page
        ? answers(screen, page, reached, refused.get(screen.route))
        : ["?", reached ? "yes" : "?", "?", "?", "?", "?", refused.get(screen.route), "?", "?", "?"],
    );
  }
  await context.close();
  await newcomer.close();
  return { lines, status, seen };
}

/** The report as it is kept, by route. */
function kept() {
  const lines = readFileSync(REPORT, "utf8").split("\n").filter((line) => line !== "" && !line.startsWith("#"));
  return new Map(lines.map((line) => line.split("\t")).map(([route, ...line]) => [route, line]));
}

/** The measured line with the answers that name a proof, where the walk itself has none. */
const proven = (line, before) => line.map((cell, at) => (cell === "?" && /^(yes|n\/a):/.test(before?.[at] ?? "") ? before[at] : cell));

const HEADING = `# The ten interaction questions, by screen (docs/specs/interface/screen-conformance.md).
# Written by \`node e2e/screen-conformance.mjs <elzevir binary> --write\`; an answer the walk cannot
# measure is written by hand, with its proof.
#route\t${Array.from({ length: 10 }, (_, at) => at + 1).join("\t")}
`;

const dir = library();
const { server, base } = await serve(dir);
const browser = await playwright.chromium.launch();
try {
  const { lines, status, seen } = await walk(browser, base);
  if (process.env.SCREENS_DEBUG) {
    const all = [...lines].map(([route, line]) => ({ route, line, status: status.get(route), ...seen.get(route) }));
    writeFileSync(process.env.SCREENS_DEBUG, JSON.stringify(all));
  }
  const before = kept();
  const now = [...lines].map(([route, line]) => [route, ...proven(line, before.get(route))]);
  if (option === "--write") {
    writeFileSync(REPORT, `${HEADING}${now.map((line) => line.join("\t")).join("\n")}\n`);
  } else {
    const wrong = now.flatMap(([route, ...line]) =>
      line.flatMap((cell, at) => {
        const said = before.get(route)?.[at];
        return said === cell ? [] : [`${route}, question ${at + 1}: the report says ${said ?? "nothing"}, the screen says ${cell}`];
      }),
    );
    assert.deepEqual(wrong, [], "a screen no longer answers as in the report; correct the screen, or write the report again when it got better");
  }
  const cells = now.flatMap(([, ...line]) => line);
  const count = (start) => cells.filter((cell) => cell.startsWith(start)).length;
  console.log(`${now.length} screens, ${seen.size} opened: ${count("yes")} yes, ${count("n/a")} not applicable, ${count("no")} no, ${count("?")} to check`);
} finally {
  await browser.close();
  const closed = once(server, "exit");
  server.kill();
  await closed;
  rmSync(dir, { recursive: true, force: true });
}
