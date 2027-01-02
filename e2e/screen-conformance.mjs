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
import { leavesOnce } from "./leaves-once.mjs";
import { lengthen } from "./long-library.mjs";
import { lostUpdates } from "./lost-updates.mjs";
import { makeOdd, namesInOrder } from "./odd-library.mjs";
import { FILLINGS } from "./screen-fillings.mjs";

const [binary, option] = process.argv.slice(2);
assert.ok(binary, "usage: node screen-conformance.mjs <elzevir binary> [--write]");
const repository = fileURLToPath(new URL("..", import.meta.url));
const registry = JSON.parse(readFileSync(join(repository, "data/elzevir/staff-screens.json"), "utf8"));
const REPORT = join(repository, "data/elzevir/screen-conformance.tsv");
const password = "synthetic-conformance-password";

/** The provider of AI of the library, whose name never resolves (RFC 2606): nothing is sent. */
const PROVIDER = "https://provider.invalid/v1/chat/completions";

/** The accounts that save, one for each page that works at once. */
const WRITERS = ["writer-1", "writer-2", "writer-3", "writer-4"];

// The addresses that are not the route with 1 in place of each parameter.
const ADDRESSES = {
  "/equipe/admin/perfis/contas/{id}": "/equipe/admin/perfis/contas/8",
  "/equipe/historico/{register}": "/equipe/historico/currencies",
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
  "/equipe/relatorios/estudio/{id}/instituicao": "/equipe/relatorios/estudio/1/instituicao",
  "/equipe/acervo/instancia/{id}/capas/procurar": "/equipe/acervo/instancia/148/capas/procurar",
  "/equipe/acervo/lixeira/descricao/{block}": "/equipe/acervo/lixeira/descricao/instance.9001",
  "/equipe/conteudo/{id}/idioma/{tag}": "/equipe/conteudo/1/idioma/pt-BR",
  "/equipe/etiquetas/lotes/faixa/impressao": "/equipe/etiquetas/lotes/faixa/impressao?modo=numeros&de=900000&ate=900004",
  "/equipe/relatorios/estudio/{id}/agendas": "/equipe/relatorios/estudio/2/agendas",
  "/equipe/relatorios/estudio/{id}/agendas/{schedule}": "/equipe/relatorios/estudio/2/agendas/1",
  "/equipe/relatorios/estudio/{id}/guardados/{result}": "/equipe/relatorios/estudio/2/guardados/1",
  "/equipe/relatorios/estudio/recebido/{id}/{revision}": "/equipe/relatorios/estudio/recebido/3/1",
  "/equipe/circulacao/copias/nova": "/equipe/circulacao/copias/nova?registro=1&cartao=900303",
  "/equipe/circulacao/copias/{request}": "/equipe/circulacao/copias/101",
  "/equipe/circulacao/copias/{request}/alterar": "/equipe/circulacao/copias/102/alterar",
  "/equipe/circulacao/copias/{request}/comprovante": "/equipe/circulacao/copias/101/comprovante",
  "/equipe/circulacao/copias/{request}/historico": "/equipe/circulacao/copias/101/historico",
  "/equipe/aquisicao/notas-fiscais/{id}/receber/{line}": "/equipe/aquisicao/notas-fiscais/1/receber/2",
};

/**
 * More of what links from one screen to another: a list with what was searched for, or a screen
 * about what has that link, where the walk opens the same screen about another thing.
 */
const SHOWING = [
  "/equipe/leitores?q=Fictional",
  "/equipe/leitores/1",
  "/equipe/acervo?q=norte",
  "/equipe/acervo/autoridades?q=poesia",
  "/equipe/acervo/autoridade/9001/historico",
  "/equipe/acervo/obra/100/historico",
  "/equipe/circulacao/exemplar?codigo=000001",
  "/equipe/circulacao/caixa/sessoes/900",
  "/equipe/relatorios/estudio/2/rodar",
];

/** The addresses that show a list of the long library where the plain one asks for a search first. */
const LISTED = {
  "/equipe/acervo/autoridades": "/equipe/acervo/autoridades?q=unused",
  "/equipe/periodicos/reclamacoes": "/equipe/periodicos/reclamacoes?fornecedor=1",
  "/equipe/periodicos/vencimentos": "/equipe/periodicos/vencimentos?ate=2099-01-01&vencidas=1",
  "/equipe/relatorios/devolucoes": "/equipe/relatorios/devolucoes?day=2026-12-01",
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
  const key = { endpoint: PROVIDER, saved_at: "2026-12-01T10:00:00Z", key: "fictional-key-0123456789" };
  writeFileSync(join(dir, "ai-key.json"), JSON.stringify(key), { mode: 0o600 });
  // "another" comes first in the list of accounts, so it is the one whose password and access
  // the walk changes: that ends the sessions of the account.
  for (const login of ["everything", "terminal", "newcomer", ...WRITERS, "another"]) {
    execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", login], {
      env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
    });
  }
  execFileSync(binary, ["import", "--data-dir", dir, join(repository, "crates/elzevir/tests/data/advanced-search-fictional.mrc")]);
  const db = new DatabaseSync(join(dir, "elzevir.db"));
  const names = readFileSync(join(repository, "crates/elzevir-app/src/staff.rs"), "utf8").matchAll(/Self::\w+ => "([a-z_]+)"/g);
  const allow = db.prepare("INSERT OR IGNORE INTO staff_permissions (staff_id, permission) SELECT id, ? FROM staff_accounts WHERE login NOT IN ('terminal', 'newcomer')");
  for (const [, name] of names) allow.run(name);
  const modules = JSON.parse(readFileSync(join(repository, "data/elzevir/modules.json"), "utf8")).modules;
  const switchOn = db.prepare("INSERT INTO module_settings VALUES (?, 1, 1)");
  for (const { key } of modules) switchOn.run(key);
  db.exec(readFileSync(new URL("screen-library.sql", import.meta.url), "utf8"));
  db.prepare("UPDATE ai_center SET endpoint = ? WHERE id = 1").run(PROVIDER);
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

/**
 * Sends the first form of the page at `path` whose action is `action`, with `values`, and then
 * presses the button of the page that answers which sends to `next`, as after a preview.
 */
async function submit(context, base, path, action, values, files = {}, next = null) {
  const page = await context.newPage();
  await page.goto(base + path);
  const form = page.locator(`main form[action="${action}"]`).first();
  for (const [name, value] of Object.entries(values)) {
    const field = form.locator(`[name="${name}"]`).first();
    if (value === true) await field.check();
    else if (await field.evaluate((one) => one.matches("select"))) await field.selectOption(value);
    else await field.fill(value);
  }
  for (const [name, file] of Object.entries(files)) await form.locator(`[name="${name}"]`).setInputFiles(file);
  await Promise.all([page.waitForNavigation(), form.evaluate((sent) => sent.submit())]);
  if (next) await Promise.all([page.waitForNavigation(), page.locator(`main :is(form[action="${next}"] button, button[formaction="${next}"])`).first().click()]);
  const { pathname, search } = new URL(page.url());
  await page.close();
  return pathname + search;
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
  // A menu, a detail inside a line of a table, or a list of things to tick, is no list of what the library has.
  const menu = (list) => list.closest("nav, .hub-sections, table") !== null || all(":scope > li > label:only-child", list).length === list.children.length;
  const lists = all("ul, ol").filter((list) => !menu(list)).map((list) => list.querySelectorAll(":scope > li:not(.registry-new)").length);
  // A register may come as one form after another, each in a part of its own.
  const parts = [...new Set(all("section, details").map((part) => part.parentElement))].map(
    (parent) => parent.querySelectorAll(":scope > :is(section, details):not(.registry-new)").length,
  );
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
    versions: all("form input[type=hidden]").some((field) => /vers|revision|^read$|^lido/.test(field.name)),
    // Where codes are read one after another; a code that is one more field of a form to fill
    // in is no desk. One that says neither is left without an answer.
    codes: all("input").some((field) => editable(field) && field.matches("[data-scan], [data-scan-own], [data-scan-look]")),
    unsaid: all("input").some(
      (field) => editable(field) && field.autofocus && /barcode|codigo/i.test(field.name) && [...field.form.elements].filter((one) => one.matches("input[type=text], textarea")).length === 1,
    ),
    rows: Math.max(0, ...tables, ...[...lists, ...parts].filter((length) => length >= 40)),
    table: tables.length > 0,
    more: all("a[rel=next], button[name=page]").length > 0,
    numbers: (plain(`${outside?.textContent ?? ""} ${all("caption").map((caption) => caption.textContent).join(" ")}`).match(/\d[\d,.]*/g) ?? []).map((text) => Number(text.replace(/[,.]/g, ""))),
    ordered: all("[aria-sort], .sort-heading, th button[name=sort], a[href*='ordem='], select[name=ordem], select[name=order], [data-order]").length > 0,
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
function answers(screen, seen, { reached, refused, read, sent = [], saved = [], wrote = [], over = [] }) {
  const hub = registry.hubs.find((one) => one.key === screen.hub)?.route ?? "/equipe";
  // The name of a parameter is each screen's own: `{id}` and `{number}` are the same part.
  const shape = (route) => route.replace(/\{[^}]+\}/g, "{}");
  const above = registry.screens.map((one) => one.route).filter((route) => shape(screen.route).startsWith(`${shape(route)}/`) && route !== "/equipe");
  const ways = [hub, screen.from, ...above].filter(Boolean);
  // The home and the hub pages have the way back in the header, which every page carries.
  const back = screen.kind === "hub" || screen.hub === "home" || seen.back.some((path) => ways.includes(routeOf(path)));
  const typed = seen.asks.filter((asked) => asked !== null);
  // A list may refuse by going back to itself with the reason in an alert.
  const wrong = [...sent.filter((one) => one.status >= 400 || one.alerted), ...[...saved, ...wrote].filter((one) => one.status >= 400)];
  const rows = wrote.flatMap((one) => one.rows);
  // Every form was taken, and none wrote more than what the account keeps for itself.
  const own = wrote.some((one) => one.own) && wrote.every((one) => one.status < 400);
  let lists = "n/a";
  if (screen.kind === "hub") lists = "n/a";
  else if (seen.rows >= 40 || seen.more) lists = answer(wholeList(seen));
  else if (seen.table || ["worklist", "register"].includes(screen.kind)) lists = "?";
  return [
    answer(seen.framed && seen.heads === 1 && back),
    reached ? "yes" : "?",
    seen.focus === "" || [...sent, ...wrote].some((one) => !one.focused) ? "no" : seen.posts > 0 && sent.length + wrote.length === 0 ? "?" : "yes",
    read ? answer(read.sent && read.told && read.ready) : seen.unsaid ? "?" : "n/a",
    lists,
    wrong.length > 0 ? answer(wrong.every((one) => one.framed && one.explained)) : own || seen.posts === 0 ? "n/a" : "?",
    refused,
    typed.includes(false) || over.some(({ said }) => said === "lost") ? "no" : seen.versions ? together(screen, saved) : seen.posts > 0 ? "yes" : "n/a",
    seen.posts === 0 ? "n/a" : rows.length > 0 ? answer(rows.every(({ shown }) => shown)) : own ? "n/a" : "?",
    answer(!seen.raw),
  ];
}

/**
 * Reads two codes in a row in the field each of `screens` has for it, the second before the
 * answer to the first, as with a slow server: whether each reached the server, alone and once
 * and in order, whether both have their line, and whether the field is ready for a third. A
 * screen that looks one code up (data-scan-look) answers for the last, chosen whole in the field.
 */
async function readTwo(context, base, screens, addressOf) {
  const answers = new Map();
  const codes = ["READ-ONE", "READ-TWO"];
  const field = "main input:is([data-scan], [data-scan-own], [data-scan-look])";
  await each(context, screens, async (page, screen) => {
    await visit(page, base + addressOf(screen));
    const arrived = [];
    await page.route("**/*", async (route) => {
      const request = route.request();
      if (request.isNavigationRequest() || request.method() === "POST") {
        const body = `${request.postData() ?? ""}&${new URL(request.url()).search.slice(1)}`;
        const read = [...new URLSearchParams(body).values()].filter((value) => value.includes("READ-"));
        if (read.length > 0 && request.redirectedFrom() === null) {
          arrived.push(read.join(" "));
          await new Promise((done) => setTimeout(done, 300));
        }
      }
      // A navigation the browser gave up has nowhere to go on to.
      await route.continue().catch(() => {});
    });
    await page.locator(field).first().focus();
    const looks = (await page.locator("main input[data-scan-look]").count()) > 0;
    for (const code of codes) {
      await page.keyboard.type(code);
      await page.keyboard.press("Enter");
    }
    const told = await page
      .waitForFunction((wanted) => wanted.every((code) => `${document.querySelector("main")?.textContent} ${document.querySelector("[data-scan-look]")?.value}`.includes(code)), looks ? codes.slice(1) : codes, { timeout: 4000 })
      .then(() => true, () => false);
    for (let tries = 0; !looks && arrived.length < codes.length && tries < 40; tries++) await page.waitForTimeout(100);
    const ready = await page
      .waitForFunction((own) => {
        const now = document.activeElement;
        if (!now?.matches(own)) return false;
        return now.matches("[data-scan-look]") ? now.selectionEnd - now.selectionStart === now.value.length : now.value === "";
      }, field, { timeout: 2000 })
      .then(() => true, () => false);
    answers.set(screen.route, { sent: looks || arrived.join() === codes.join(), arrived, told, ready });
  });
  return answers;
}

/** By screen, the screens a form sent from it leads to: they are reached from it as by a link. */
const LEADS = new Map();

/** Stages two fictional tables, proposes their recipe, maps it, and reviews every title; the review's address. */
async function recipe(context, base, records) {
  const file = (name, text) => ({ name, mimeType: "text/csv", buffer: Buffer.from(text) });
  const titles = [1, 2, 3, 4].map((number) => `${number},Fictional title of a table ${number}\n`).join("");
  const copies = "book,barcode\n1,T1\n2,T2\n2,T3\n3,T4\n4,T5\n1,T6\n4,T7\n";
  const set = await submit(context, base, records, `${records}/conjuntos`, { origin: "Fictional tables" }, { file: [file("books.csv", `id,title\n${titles}`), file("copies.csv", copies)] });
  const page = await context.newPage();
  await page.goto(base + set);
  const press = (selector) => Promise.all([page.waitForEvent("load"), page.locator(selector).first().click()]);
  await press(`form[action="${set}/receita/propor"] button`);
  const text = page.locator("textarea[name=recipe]");
  const proposed = JSON.parse(await text.inputValue());
  proposed.mapping.columns = [{ position: 1, target: "preserve" }, { position: 2, target: "Work.title" }];
  proposed.source.members[0].primary_key = [1];
  await text.fill(JSON.stringify(proposed));
  await press(`form[action="${set}/receita"] button`);
  await press(`button[formaction="${set}/receita/conferir"]`);
  await page.waitForFunction(() => document.querySelector("#import-whole:not([hx-trigger])"), null, { timeout: 20000 });
  const { pathname } = new URL(page.url());
  await page.close();
  return pathname;
}

/** Makes, by the screens themselves, what is not worth writing in SQL. */
async function operate(context, base) {
  const made = {};
  const make = async (route, ...how) => {
    made[route] = await submit(context, base, ...how);
    LEADS.set(routeOf(how[0]), [...(LEADS.get(routeOf(how[0])) ?? []), route]);
  };
  const shelf = "/equipe/acervo/inventario/estante";
  await make(`${shelf}/{id}`, shelf, shelf, { call_number_from: "869" });
  const deposit = "/equipe/acervo/instancia/1/deposito";
  await make("/equipe/repositorio/{deposit}", deposit, deposit, {});
  const agendas = "/equipe/relatorios/estudio/2/agendas";
  await submit(context, base, agendas, agendas, { nome: "Every Monday", dia: true, hora: "08:00", conta: true });
  const run = "/equipe/relatorios/estudio/2/rodar";
  made["/equipe/relatorios/estudio/{id}/guardados/{result}"] = await submit(context, base, run, run, {}, {}, "/equipe/relatorios/estudio/2/guardados");
  const group = "/equipe/leitores/quitacoes/turma";
  made[`${group}/{id}`] = await submit(context, base, group, group, { cards: "900370" }, {}, group);
  const staged = { origin: "Fictional source" };
  const csv = (name, text) => ({ file: { name, mimeType: "text/csv", buffer: Buffer.from(text) } });
  const patrons = "/equipe/importar/leitores";
  await make(`${patrons}/{id}`, patrons, patrons, staged, csv("patrons.csv", "card,name\nF-1,Fictional Person\n"));
  // The bin receives two Instances, one to look at and one to delete for good, as from the
  // results list: the preview, then the confirmation.
  const offline = "/equipe/circulacao/offline";
  const { biblioteca, arquivo } = FILLINGS[offline];
  await make(`${offline}/conferir`, offline, offline, { biblioteca }, { arquivo: csv(arquivo.file, arquivo.text.replace("000136", "000137")).file });
  const authorities = "/equipe/importar/autoridades";
  await make(`${authorities}/{id}`, authorities, authorities, staged, csv("authorities.csv", "heading\nFictional\n"));
  const records = "/equipe/acervo/importar";
  const record = readFileSync(join(repository, "crates/elzevir/tests/data/advanced-search-fictional.mrc"));
  const drafts = { file: { name: "records.mrc", mimeType: "application/marc", buffer: record } };
  await make(`${records}/{id}`, records, records, {}, drafts);
  // What was read once cannot come in a second time, so the batch that is written is another.
  const written = await submit(context, base, records, records, {}, { file: { ...drafts.file, name: "one.mrc", buffer: record.subarray(0, Number(record.subarray(0, 5))) } });
  await submit(context, base, written, `${written}/prever`, {}, {}, `${written}/confirmar`);
  made[`${records}/{id}/resultado`] = `${written}/resultado`;
  const page = await context.newPage();
  made[`${records}/{id}/receita/conferencia`] = await recipe(context, base, records);
  LEADS.set(`${records}/{id}`, [`${records}/{id}/receita/conferencia`]);
  const bin = "/equipe/acervo/lixeira";
  await page.goto(base + bin);
  const bring = (instance) => page.evaluate(async ([list, instances]) => {
    const parse = async (response) => new DOMParser().parseFromString(await response.text(), "text/html");
    const send = async (address, fields) => parse(await fetch(address, { method: "POST", body: new URLSearchParams(fields) }));
    const csrf = document.querySelector("input[name=csrf]").value;
    const preview = await send("/equipe/acervo/registros/exclusao", { csrf, instances, works: "" });
    const form = preview.querySelector('form[action$="/confirmar"]');
    const fields = Object.fromEntries([...form.querySelectorAll("input[type=hidden]")].map((field) => [field.name, field.value]));
    await send(form.getAttribute("action"), { ...fields, emptied: "Stay" });
    const listed = await parse(await fetch(list));
    return [...listed.querySelectorAll("main a[href]")].map((link) => link.getAttribute("href")).find((href) => /lixeira\/\d+$/.test(href));
  }, [bin, instance]);
  made[`${bin}/{deletion}`] = await bring("150");
  const second = await bring("149");
  assert.ok(second && second !== made[`${bin}/{deletion}`], "the deleted Instances are in the bin, the last one first");
  made[`${bin}/{deletion}/para-sempre`] = `${second}/para-sempre`;
  // One property is changed in two Instances: a batch that can be undone.
  const batches = "/equipe/acervo/registros/lote";
  await page.goto(`${base}${batches}?head=w2&head=w3&what=instance.extent`);
  const batch = await page.evaluate(async (address) => {
    const headers = { "X-Elzevir-CSRF": document.querySelector("[data-csrf]").dataset.csrf, "Content-Type": "application/json" };
    const change = { which: "head=w2&head=w3", what: "instance.extent", how: "add", values: [{ Extent: "99 p." }] };
    const preview = await (await fetch(`${address}/previa`, { method: "POST", headers, body: JSON.stringify(change) })).text();
    const seen = new DOMParser().parseFromString(preview, "text/html").querySelector("[data-seen]")?.dataset.seen;
    if (!seen) throw new Error(`the batch has no preview: ${preview.slice(0, 400)}`);
    const done = await fetch(address, { method: "POST", headers, body: JSON.stringify({ ...change, seen: JSON.parse(seen) }) });
    return (await done.json()).url;
  }, batches);
  made[`${batches}/{number}`] = batch;
  made[`${batches}/{number}/desfazer`] = `${batch}/desfazer`;
  // The title of a Work is changed, and one heading is merged into another: both can be undone.
  await page.evaluate(async () => {
    const headers = { "X-Elzevir-CSRF": document.querySelector("input[name=csrf]").value, "Content-Type": "application/json" };
    const changed = await fetch("/equipe/acervo/obra/100", { method: "POST", headers, body: JSON.stringify({ version: 1, changes: [{ Title: "Fictional title, changed" }] }) });
    if (!changed.ok) throw new Error(`the title was not changed: ${changed.status} ${await changed.text()}`);
  });
  made["/equipe/acervo/desfazer/{save}/{removed}"] = await page.evaluate(async () => {
    const csrf = document.querySelector("input[name=csrf]").value;
    const body = JSON.stringify({ into: 9001, from_version: 1, into_version: 1 });
    const merged = await fetch("/equipe/acervo/autoridade/9002/fundir", { method: "POST", headers: { "X-Elzevir-CSRF": csrf, "Content-Type": "application/json" }, body });
    if (!merged.ok) throw new Error(`the headings were not merged: ${merged.status} ${await merged.text()}`);
    const history = await (await fetch("/equipe/acervo/autoridade/9001/historico")).text();
    return history.match(/\/equipe\/acervo\/desfazer\/\d+\/[^"?]+/)?.[0];
  });
  await page.close();
  return made;
}

/** The longest a page that is on its way may take, in milliseconds: only a busy machine gets near it. */
const PATIENCE = 20000;

/**
 * Does `act`, which sends a form of `page`, and gives the status of the answer once the page
 * that shows it is drawn; undefined when nothing was sent.
 */
async function sending(page, act) {
  await page.evaluate(() => (window.beforeSending = true));
  const post = page.waitForResponse((response) => response.request().method() === "POST", { timeout: 4000 }).catch(() => null);
  if (!(await act())) return undefined;
  const response = await post;
  if (!response) return undefined;
  const status = response.status();
  // A page that carries much, as the editor of reports, takes its time on a busy machine. A desk
  // that sends by a script stays on its page.
  if (response.request().isNavigationRequest()) {
    await page.waitForFunction(() => !window.beforeSending && document.readyState === "complete", null, { timeout: PATIENCE }).catch(() => {});
  }
  await page
    .waitForFunction(() => !window.beforeSending && document.readyState === "complete" && document.activeElement !== document.body, null, { timeout: 1500 })
    .catch(() => {});
  // The script that puts the focus in place also takes its time there. A page that never puts
  // it anywhere still answers "no", after the wait.
  await page.waitForFunction(() => document.activeElement !== document.body, null, { timeout: PATIENCE }).catch(() => {});
  return status;
}

/** The name of the hidden field that says at which version a form was read. */
const VERSIONED = "vers|revision|^read$|^lido";

/** The commands that tell of a page opened, and not of what a form saved. */
const OPENING = /\.(view|consult|end_service|active_branch|count_sign_in|sign)/;

/** The kinds of command the History of each register shows, by the register's name. */
const REGISTERED = new Map(
  [...readFileSync(join(repository, "crates/elzevir-app/src/trail/registers.rs"), "utf8").matchAll(/\n    register\(\s*"([a-z-]+)",\s*&\[([^\]]*)\]/g)].map(([, key, kinds]) => [key, kinds.match(/[a-z_.]+/g)]),
);

/** What an import by a recipe writes: its report is the page of the import. */
const REPORTED = /^recipe\.(confirm|import)$/;

/** The screens about what one account made, which the others do not open. */
const MADE = /^\/equipe\/(relatorios\/estudio|(acervo\/)?importar(\/leitores|\/autoridades)?|circulacao\/offline\/conferir)(\/|$)/;

/** What a person keeps for themselves, which no History of the library's shows. */
const OWN = /^(catalog\.change_(saved_search|saved_list|template)|staff\.list_view)$/;

/** What has its own page with who did it: a code read at the shelf, a file of a desk offline. */
const READING = /^(inventory\.read|offline\.receive)$/;

/**
 * A work done in pieces, so that the desk does not wait for it: the History has one line for the
 * whole of it, and each kind here is told by the line of one of the kinds it names.
 */
const PIECES = new Map([
  ["online.read_titles", ["online.begin_titles"]],
  ["online.apply_titles", ["online.apply_titles"]],
  ["online.look_again", ["online.look_again"]],
  ["online.read_usage", ["online.begin_usage"]],
  ["online.clean_usage", ["online.use_usage", "online.discard_usage"]],
]);

/** The types of field a person writes in. */
const WRITTEN = ["text", "textarea", "number", "date", "search", "email", "url", "tel", "password"];

/** The forms of the page that write and have a field to write in, one of each address. */
function writing(written) {
  const seen = new Set();
  return [...document.querySelectorAll("main form")].flatMap((form, at) => {
    const action = (form.getAttribute("action") ?? "").replace(/\d+/g, "#");
    const fields = [...form.elements].filter((field) => written.includes(field.type) && !field.disabled && !field.readOnly);
    if (form.getAttribute("method")?.toLowerCase() !== "post" || fields.length === 0 || seen.has(action)) return [];
    seen.add(action);
    return [at];
  });
}

/** Whether a person could send the form: a page may keep its buttons off until its script starts. */
function ready(at) {
  const buttons = [...(document.querySelectorAll("main form")[at]?.elements ?? [])].filter((field) => field.type === "submit");
  return buttons.length === 0 || buttons.some((button) => !button.disabled);
}

/** Sends the form `at` with its fields emptied, or with what no field takes, by its button. */
function sendWrong([at, how, written]) {
  const form = document.querySelectorAll("main form")[at];
  if (!form) return false;
  form.noValidate = true;
  for (const field of form.elements) {
    if (!written.includes(field.type) || field.disabled || field.readOnly) continue;
    if (how === "empty" || field.type === "date") field.value = "";
    else field.value = field.type === "number" ? "-99999999" : `~${"x".repeat(3000)}`;
  }
  form.requestSubmit([...form.elements].find((field) => field.type === "submit" && !field.disabled) ?? null);
  return true;
}

/**
 * Sends the form `at` about something that is no longer there: someone else took it away while
 * the page was open. What it names is a number, of the lines it chooses, or of its address.
 */
function sendGone(at) {
  const form = document.querySelectorAll("main form")[at];
  if (!form) return false;
  const GONE = "987654321";
  const names = (field) => /^\d+$/.test(field.value) && !/^(csrf|.*(vers|revision|token|seen|page|pagina).*)$/.test(field.name);
  form.noValidate = true;
  const address = form.getAttribute("action") ?? "";
  let changed = false;
  if (/\/\d+(?=\/|$)/.test(address)) {
    form.setAttribute("action", address.replace(/\/\d+(?=\/|$)/, `/${GONE}`));
    changed = true;
  } else for (const field of [...form.elements].sort((a, b) => (a.value === "0") - (b.value === "0"))) {
    if (!["hidden", "radio", "checkbox", "select-one"].includes(field.type) || field.disabled) continue;
    const one = field.type === "select-one" ? [...field.options].find((option) => /^\d+$/.test(option.value)) : field;
    if (!one || !names({ name: field.name, value: one.value })) continue;
    one.value = GONE;
    if (field.type === "select-one") one.selected = true;
    else if (field.type !== "hidden") field.checked = true;
    changed = true;
    break;
  }
  if (changed) form.requestSubmit([...form.elements].find((field) => field.type === "submit" && !field.disabled) ?? null);
  return changed;
}

/** How the page that answered a form stands. */
function answered() {
  const said = [...document.querySelectorAll('main [role="alert"], main [aria-invalid="true"], main [role="status"], main [aria-live]')];
  return {
    framed: document.querySelector("#bar-query") !== null && document.querySelectorAll("main h1").length === 1,
    focused: document.activeElement !== document.body,
    alerted: said.some((part) => part.matches('[role="alert"]') && part.checkVisibility() && part.textContent.trim() !== ""),
    explained: said.some((part) => part.checkVisibility() && (part.matches("[aria-invalid]") || part.textContent.trim() !== "")),
  };
}

/**
 * Changes the form that carries the version it was read at, and saves it by its button: what
 * `filling` says when the form has its fields, or else what it requires, and then one field
 * with `mark`. Gives what was written, or null when there is no such form.
 */
function changeOne([mark, versioned, filling]) {
  const usable = (field) => !field.disabled && !field.readOnly;
  const text = (field) => ["text", "textarea"].includes(field.type) && usable(field) && field.checkVisibility() && !["decimal", "numeric"].includes(field.inputMode) && !/code|codigo|barcode|date|data|cartao|card|login/.test(field.name);
  const box = (field) => field.type === "checkbox" && usable(field);
  const choice = (field) => field.type === "select-one" && usable(field) && field.options.length > 1;
  const figure = (field) => ["number", "date", "time"].includes(field.type) && usable(field);
  const radio = (field) => field.type === "radio" && usable(field) && !field.checked;
  const { press, then, ...fields } = filling ?? {};
  const plain = { number: "1", date: "2030-06-03", time: "08:00", email: "fictional@example.org", url: "https://example.org/" };
  const read = [...document.querySelectorAll("main form[method=post]")].filter((form) => [...form.elements].some((field) => field.type === "hidden" && new RegExp(versioned).test(field.name)));
  const takes = (form) => [text, box, choice, figure, radio].some((kind) => [...form.elements].some(kind));
  // Some forms only do something to what was read, and have nothing to fill in.
  for (const form of [...read.filter(takes), ...read].slice(0, 1)) {
    const all = [...form.elements];
    if (Object.keys(fields).every((name) => all.some((field) => field.name === name.split("=")[0]))) {
      for (const [name, value] of Object.entries(fields)) {
        const [key, option] = value === true ? name.split(/=(.*)/) : [name];
        const field = all.find((one) => one.name === key && (option === undefined || one.value === option));
        if (!field) continue;
        if (value === true) field.checked = true;
        else if (!value.file) field.value = value;
      }
    }
    const field = all.find((one) => text(one) && one.name in fields) ?? all.find(text) ?? all.find(box) ?? all.find(choice) ?? all.find(figure) ?? all.find(radio);
    for (const blank of all.filter((one) => one.required && usable(one) && one.value === "")) {
      blank.value = blank.type === "select-one" ? [...blank.options].find((one) => one.value !== "")?.value : plain[blank.type] ?? "1";
    }
    const written = field && text(field) ? `${field.value.slice(0, 20)} ${mark}`.trim() : "";
    if (written !== "") field.value = written;
    else if (field && (box(field) || radio(field))) field.checked = !field.checked;
    else if (field && choice(field)) field.selectedIndex = (field.selectedIndex + 1) % field.options.length;
    else if (field?.type === "number") field.stepUp();
    const buttons = all.filter((one) => one.type === "submit" && usable(one));
    form.requestSubmit(buttons.find((one) => `${one.name}=${one.value}` === press) ?? buttons.find((one) => /^(salvar|save|guardar)$/.test(one.value)) ?? buttons[0] ?? null);
    return written;
  }
  return null;
}

/**
 * What `work` finds in a new library, served apart, where no other question was answered by
 * saving something.
 */
async function apart(browser, work) {
  const dir = library();
  const { server, base } = await serve(dir);
  const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
  try {
    const context = await signIn(browser, base, "everything");
    const addressOf = addresses(await operate(context, base));
    await context.close();
    return await work(base, addressOf, db);
  } finally {
    db.close();
    const closed = once(server, "exit");
    server.kill();
    await closed;
    rmSync(dir, { recursive: true, force: true });
  }
}

/**
 * Two people open each of `screens`, and both change it and save: how the second is answered,
 * and whether what the second typed is still on the page.
 */
async function changeTogether(browser, base, screens, addressOf) {
  const left = [...screens];
  const answers = new Map();
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      const contexts = [await signIn(browser, base, "everything"), await signIn(browser, base, "everything")];
      const pages = await Promise.all(contexts.map((context) => context.newPage()));
      for (const page of pages) page.on("dialog", (dialog) => dialog.accept().catch(() => {}));
      const again = new Set();
      while (left.length > 0) {
        const screen = left.shift();
        for (const page of pages) await visit(page, base + addressOf(screen));
        const saved = [];
        for (const [at, page] of pages.entries()) {
          let typed = "";
          const status = await sending(page, async () => {
            typed = await page.evaluate(changeOne, [["first", "second"][at], VERSIONED, FILLINGS[screen.route]]);
            return typed !== null;
          });
          if (status === undefined) break;
          const kept = typed === "" || await page.evaluate((value) => [...document.querySelectorAll("main input, main textarea")].some((field) => field.value.includes(value)), typed);
          saved.push({ status, kept, at: page.url().split(/[?#]/)[0], ...(await page.evaluate(answered)) });
        }
        answers.set(screen.route, saved);
        // Another screen of the same record may have saved it between the opening and the first.
        if (saved[0]?.status >= 400 && !again.has(screen)) left.push(again.add(screen) && screen);
      }
      for (const context of contexts) await context.close();
    }),
  );
  return answers;
}

/**
 * What two people saving the same thing got, for question 8. What the first one finished or took
 * away (404) leaves nothing to write what the second typed in.
 */
function together(screen, saved) {
  const [first, second] = saved;
  if (!second || first.status >= 400) return "?";
  if (second.status >= 400) return answer(second.framed && second.explained && (second.kept || second.status === 404));
  // Each made one of its own: there was nothing to change under the other.
  return first.status === 303 && (first.at !== second.at || /\/nov[ao]$/.test(screen.route)) ? "yes" : "?";
}

/**
 * Sends each form of each of `screens` about what is gone, and each with a field to write in
 * wrong, twice, and notes how it was answered. It is the last use of the library: some take it. Each page has a session of its own, because what an
 * operation says waits in the session for the next page.
 */
async function sendAll(browser, base, screens, addressOf) {
  const left = [...screens];
  const answers = new Map();
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      const context = await signIn(browser, base, "everything");
      const page = await context.newPage();
      page.on("dialog", (dialog) => dialog.accept().catch(() => {}));
      while (left.length > 0) {
        const screen = left.shift();
        const sent = [];
        await visit(page, base + addressOf(screen));
        const fields = await page.evaluate(writing, WRITTEN);
        const forms = (await page.evaluate(posting)).map((form) => form.at);
        for (const at of new Set([...fields, ...forms])) {
          for (const how of fields.includes(at) ? ["gone", "empty", "wrong"] : ["gone"]) {
            await visit(page, base + addressOf(screen));
            // What was sent before may have taken the form from the page, and a script may keep
            // one from being sent wrong: there is no answer to look at.
            await page.waitForFunction(ready, at, { timeout: PATIENCE }).catch(() => {});
            const status = await sending(page, () => (how === "gone" ? page.evaluate(sendGone, at) : page.evaluate(sendWrong, [at, how, WRITTEN])));
            if (status === undefined) continue;
            // A desk that sends each reading by a script writes its answer a moment later.
            let end = await page.evaluate(answered);
            for (let left = 10; status >= 400 && !end.explained && left > 0; left--) {
              await page.waitForTimeout(100);
              end = await page.evaluate(answered);
            }
            sent.push({ at, how, status, ...end });
          }
        }
        answers.set(screen.route, sent);
      }
      await context.close();
    }),
  );
  return answers;
}

/** Sends the form `at` with what a person could write in each field it asks for. */
function sendRight([at, written, number]) {
  const form = document.querySelectorAll("main form")[at];
  if (!form) return false;
  const usable = (field) => !field.disabled && !field.readOnly;
  const plain = { number: "1", date: "2030-06-03", email: "fictional@example.org", url: "https://example.org/", tel: "555-0100", password: "Fictional-2030-word" };
  for (const field of form.elements) {
    if (!usable(field)) continue;
    if (written.includes(field.type) && field.value === "") {
      const money = field.inputMode === "decimal" || field.inputMode === "numeric";
      const day = /^(de|ate|data|date|day|from|until|since)$|_(on|day|date)$/.test(field.name);
      if (field.pattern && !field.required) continue;
      field.value = plain[field.type] ?? (money ? "1" : day ? "2030-06-03" : /login|codigo|code|chave|key/.test(field.name) ? `f${number}` : `Fictional ${number}`);
      if (field.maxLength > 0) field.value = field.value.slice(-field.maxLength).trim();
    }
    if (field.type === "select-one" && field.value === "") field.value = [...field.options].find((one) => one.value !== "" && !one.disabled)?.value ?? "";
    if (["checkbox", "radio"].includes(field.type) && field.required) field.checked = true;
  }
  const ticks = [...form.elements].filter((field) => field.type === "checkbox" && usable(field));
  if (ticks.length > 0 && ticks.every((field) => !field.checked)) ticks[0].checked = true;
  form.requestSubmit([...form.elements].find((field) => field.type === "submit" && usable(field)) ?? null);
  return true;
}

/**
 * Sends the form `at`, or the first that writes, with what `filling` says (screen-fillings.mjs):
 * its fields, then the ones the form requires.
 */
function sendFilled([at, filling]) {
  const forms = [...document.querySelectorAll("main form")];
  const { press, then, ...fields } = filling;
  const has = (one) => Object.keys(fields).every((name) => one.elements.namedItem(name.split("=")[0]) !== null);
  const form = at === null ? forms.find((one) => one.getAttribute("method")?.toLowerCase() === "post" && has(one)) : forms[at];
  if (!form) return false;
  const named = (name) => [...form.elements].filter((field) => field.name === name && !field.disabled);
  for (const [name, value] of Object.entries(fields)) {
    const [key, option] = value === true ? name.split(/=(.*)/) : [name];
    const field = named(key).find((one) => option === undefined || one.value === option);
    // What it chooses may be gone, taken by what was sent before.
    if (!field) return false;
    if (value === true) field.checked = true;
    else if (value.file) {
      const chosen = new DataTransfer();
      chosen.items.add(new File([value.base64 ? Uint8Array.from(atob(value.base64), (one) => one.charCodeAt(0)) : value.text], value.file, { type: value.type }));
      field.files = chosen.files;
    } else field.value = value;
  }
  for (const field of form.elements) {
    if (field.required && field.type === "select-one" && field.value === "") field.value = [...field.options].find((one) => one.value !== "" && !one.disabled)?.value ?? "";
  }
  const buttons = [...form.elements].filter((field) => field.type === "submit" && !field.disabled);
  form.requestSubmit((press ? buttons.find((one) => `${one.name}=${one.value}` === press) : buttons[0]) ?? null);
  return true;
}

/** Whether the form `at` has every field of `filling`. */
function takes([at, filling]) {
  const names = new Set([...(document.querySelectorAll("main form")[at]?.elements ?? [])].map((field) => field.name));
  return Object.keys(filling).every((name) => ["press", "then"].includes(name) || names.has(name.split("=")[0]));
}

/** The forms of the page that write, one of each address and button. */
function posting() {
  const seen = new Set();
  return [...document.querySelectorAll("main form")].flatMap((form, at) => {
    const button = [...form.elements].find((field) => field.type === "submit" && !field.disabled);
    const action = `${form.getAttribute("action") ?? ""} ${button?.name}=${button?.value}`.replace(/\d+/g, "#");
    if (form.getAttribute("method")?.toLowerCase() !== "post" || seen.has(action)) return [];
    seen.add(action);
    // What takes something away waits for the others, which may be about the same thing.
    return [{ at, takes: /exclu|remov|delet|apag|cancel|descart|desfa|merge|fundir|arquiv|baixa|encerr|fechar/.test(action) }];
  });
}

/**
 * Sends each form of each of `screens` as a person would, and reads in the library, for each
 * command it left, whether some History shows it. Each page has an account of its own, which
 * tells its commands from the others'.
 */
const saveAll = (browser, screens, seen) =>
  apart(browser, (base, addressOf, db) => writeAll(browser, base, db, screens, addressOf, seen));

/** What [`saveAll`] does, in the library served at `base`. */
async function writeAll(browser, base, db, screens, addressOf, seen) {
  const commands = new Map(screens.map((screen) => [screen.route, []]));
  const last = db.prepare("SELECT max(seq) AS seq FROM audit_log");
  const wrote = db.prepare(`SELECT kind, EXISTS (SELECT 1 FROM audit_entities WHERE audit_seq = seq) AS shown
    FROM audit_log WHERE seq > ? AND actor = (SELECT id FROM staff_accounts WHERE login = ?)`);
  let number = 0;
  const pages = await Promise.all([...WRITERS, "everything"].map(async (login) => ({ login, page: await (await signIn(browser, base, login)).newPage() })));
  for (const { page } of pages) page.on("dialog", (dialog) => dialog.accept().catch(() => {}));
  const all = async (work, wanted) => {
    const [made, others] = [true, false].map((mine) => wanted.filter((one) => MADE.test((one.screen ?? one).route) === mine));
    await Promise.all(pages.map(async (own) => {
      const left = own.login === "everything" ? made : others;
      while (left.length > 0) await work(own, left.shift());
    }));
  };
  const later = [];
  const send = async ({ login, page }, { screen, at, again }) => {
    await visit(page, base + addressOf(screen));
    const { seq } = last.get();
    const filling = FILLINGS[screen.route];
    const known = filling !== undefined && (await page.evaluate(takes, [at, filling]));
    let status = await sending(page, () => (known ? page.evaluate(sendFilled, [at, filling]) : page.evaluate(sendRight, [at, WRITTEN, ++number])));
    for (let next = known && filling.then; next && status < 400; next = next.then) status = await sending(page, () => page.evaluate(sendFilled, [null, next]));
    if (status === undefined) return;
    // Another form of the same record was saved between the opening and the answer.
    if (known && status === 422 && !again) return later.push({ screen, at, again: true });
    const stands = await page.evaluate(answered);
    const left = wrote.all(seq, login);
    const rows = left.filter(({ kind }) => ![OPENING, OWN, READING].some((other) => other.test(kind)));
    // A register's History is reached from the screen, or from where the form led, and names
    // who made the change.
    const links = [...(seen.get(screen.route)?.links ?? []), ...(await page.evaluate(() => [...document.querySelectorAll("main a[href]")].map((link) => link.getAttribute("href"))))];
    // What an import brought has a report of its own (history.md, item 5), once it was written.
    if (rows.some(({ kind }) => REPORTED.test(kind))) {
      const report = await page.waitForSelector('main a[href^="/equipe/acervo/importacoes/"]', { timeout: PATIENCE }).catch(() => null);
      const address = await report?.getAttribute("href");
      if (address) await visit(page, base + address);
      const told = address !== undefined && (await page.innerText("main")).includes(login);
      for (const row of rows) if (REPORTED.test(row.kind)) row.shown = told;
    }
    for (const row of rows.filter(({ shown }) => shown === 0)) {
      const link = links.find((address) => REGISTERED.get(address.replace("/equipe/historico/", ""))?.includes(row.kind));
      if (!link) continue;
      await visit(page, base + link);
      row.shown = await page.evaluate((who) => [...document.querySelectorAll("main .history-who")].some((part) => part.textContent === who), login);
    }
    for (const row of rows) row.shown ||= rows.some(({ kind, shown }) => shown && PIECES.get(row.kind)?.includes(kind));
    commands.get(screen.route).push({ at, status, ...stands, rows, own: left.some(({ kind }) => OWN.test(kind)) });
  };
  await all(async (own, screen) => {
    await visit(own.page, base + addressOf(screen));
    for (const { at, takes } of await own.page.evaluate(posting)) {
      if (takes) later.push({ screen, at });
      else await send(own, { screen, at });
    }
  }, [...screens]);
  await all(send, later);
  for (const { page } of pages) await page.context().close();
  return commands;
}

/** The address of a screen, given those that `operate` made. */
const addresses = (made) => ({ route }) => made[route] ?? ADDRESSES[route] ?? route.replace(/\{[^}]+\}/g, "1");

async function walk(browser, base) {
  const context = await signIn(browser, base, "everything");
  const newcomer = await signIn(browser, base, "newcomer");
  const addressOf = addresses(await operate(context, base));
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
  await each(context, registry.screens, open);
  // From each hub's page by links and forms alone, plus the bar's two searches.
  const found = new Set(registry.hubs.map((hub) => hub.route));
  const searches = [...registry.scopes].map((scope) => scope.screen);
  const queue = ["/equipe", ...found, ...searches];
  const read = new Set();
  const extra = new Map();
  for (const address of SHOWING) {
    const page = await context.newPage();
    await page.goto(base + address);
    const route = routeOf(address.split("?")[0]);
    extra.set(route, [...(extra.get(route) ?? []), ...(await page.evaluate(look)).links.map((link) => link.split(/[?#]/)[0])]);
    await page.close();
  }
  while (queue.length > 0) {
    const route = queue.shift();
    if (read.has(route)) continue;
    read.add(route);
    for (const link of [...(seen.get(route)?.links ?? []), ...(extra.get(route) ?? []), ...(LEADS.get(route) ?? [])]) {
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
  // Each in a library of its own, so beside the others.
  const posts = registry.screens.filter(({ route }) => seen.get(route)?.posts > 0);
  const together = registry.screens.filter(({ route }) => seen.get(route)?.versions);
  const changing = apart(browser, (base, addressOf) => changeTogether(browser, base, together, addressOf));
  const saving = saveAll(browser, posts, seen);
  const writing = apart(browser, async (base, addressOf) => {
    const context = await signIn(browser, base, "everything");
    return lostUpdates(context, base, posts, addressOf, FILLINGS).finally(() => context.close());
  });
  // A failure is told where it is awaited, and does not hide one of the others.
  for (const work of [changing, saving, writing]) work.catch(() => {});
  const codes = await readTwo(context, base, registry.screens.filter(({ route }) => seen.get(route)?.codes), addressOf);
  const twice = new Map();
  await each(context, posts, async (page, screen) => twice.set(screen.route, await leavesOnce(page, () => visit(page, base + addressOf(screen)))));
  const saved = await changing;
  const sent = await sendAll(browser, base, posts, addressOf);
  const wrote = await saving;
  const over = await writing;
  const lines = new Map();
  for (const screen of registry.screens) {
    const page = seen.get(screen.route);
    const reached = read.has(screen.route);
    lines.set(
      screen.route,
      page
        ? answers(screen, page, {
            reached,
            refused: refused.get(screen.route),
            read: codes.get(screen.route),
            sent: sent.get(screen.route),
            saved: saved.get(screen.route),
            wrote: wrote.get(screen.route),
            over: over.get(screen.route),
          })
        : ["?", reached ? "yes" : "?", "?", "?", "?", "?", refused.get(screen.route), "?", "?", "?"],
    );
  }
  await context.close();
  await newcomer.close();
  return { lines, status, seen, sent, saved, wrote, over, codes, twice };
}

/**
 * What `work` finds in a library made like the first and then changed by `change`, which has
 * its file while the server is stopped. `work` gets the address of a screen there.
 */
async function altered(browser, change, work) {
  const dir = library();
  let { server, base } = await serve(dir);
  const stop = async () => {
    const closed = once(server, "exit");
    server.kill();
    await closed;
  };
  try {
    let context = await signIn(browser, base, "everything");
    const addressOf = addresses(await operate(context, base));
    await context.close();
    await stop();
    const changed = change(join(dir, "elzevir.db"));
    ({ server, base } = await serve(dir));
    context = await signIn(browser, base, "everything");
    return await work(context, base, addressOf, changed).finally(() => context.close());
  } finally {
    if (server.exitCode === null && server.signalCode === null) await stop();
    rmSync(dir, { recursive: true, force: true });
  }
}

/**
 * What each of `screens` answers to question 5 in a library where every list is long; nothing
 * for a screen that shows no long list there either.
 */
const longLists = (browser, screens) =>
  altered(browser, lengthen, async (context, base, addressOf) => {
    const answers = new Map();
    await each(context, screens, async (page, screen) => {
      const { route } = screen;
      const response = await visit(page, base + (LISTED[route] ?? addressOf(screen)));
      if (response?.status() !== 200) return;
      const seen = await page.evaluate(look);
      if (process.env.SCREENS_DEBUG) console.log(route, seen.rows, seen.more, seen.ordered);
      if (seen.rows >= 40 || seen.more) answers.set(route, answer(wholeList(seen)));
    });
    return answers;
  });

/**
 * The screens about what lasts only while the server runs, which the odd library no longer has:
 * it stops to be written in.
 */
const PASSING = ["/equipe/circulacao/offline/conferir", "/equipe/acervo/importar/{id}/resultado"];

/**
 * The screens that an odd library (odd-library.mjs) takes by surprise: the ones that answer
 * otherwise than `status` has, and the ones with a list of names out of order.
 */
const surprised = (browser, screens, status) =>
  altered(browser, makeOdd, async (context, base, addressOf, { named, moments }) => {
    const wrong = [];
    let lists = 0;
    await each(context, screens, async (page, screen) => {
      const { route } = screen;
      if (PASSING.includes(route)) return;
      const now = (await visit(page, base + addressOf(screen)))?.status() ?? 0;
      if (now !== status.get(route)) return wrong.push(`${route}: answers ${now}, and ${status.get(route)} in the first library`);
      const names = await namesInOrder(page);
      lists += names.right;
      wrong.push(...names.wrong.map((order) => `${route}: a list of names in the order of the computer: ${order}`));
    });
    return { wrong, lists, named: named.length, moments };
  });

/** The report as it is kept, by route. */
function kept() {
  const lines = readFileSync(REPORT, "utf8").split("\n").filter((line) => line !== "" && !line.startsWith("#"));
  return new Map(lines.map((line) => line.split("\t")).map(([route, ...line]) => [route, line]));
}

/**
 * The measured line with the answers that name a proof, where the walk itself has none. A "yes"
 * with its proof also stays when the walk measures the same: a form that a script draws is not
 * always there to be sent.
 */
const proven = (line, before) => line.map((cell, at) => ((cell === "?" && /^(yes|n\/a):/.test(before?.[at] ?? "")) || (cell === "yes" && before?.[at]?.startsWith("yes:")) ? before[at] : cell));

/**
 * The answers to questions 8 and 9 come from forms saved by several people at once in one
 * library, so whether one could be saved depends on what the others did first. Where one side
 * has "yes" and the other could not tell, the "yes" stands; a "no" always counts.
 */
const settled = (line, before) => line.map((cell, at) => ([7, 8].includes(at) && cell === "?" && before?.[at] === "yes" ? "yes" : cell));

const HEADING = `# The ten interaction questions, by screen (docs/specs/interface/screen-conformance.md).
# Written by \`node e2e/screen-conformance.mjs <elzevir binary> --write\`; an answer the walk cannot
# measure is written by hand, with its proof.
#route\t${Array.from({ length: 10 }, (_, at) => at + 1).join("\t")}
`;

const dir = library();
const { server, base } = await serve(dir);
const browser = await playwright.chromium.launch();
try {
  const { lines, status, seen, sent, saved, wrote, over, codes, twice } = await walk(browser, base);
  if (process.env.SCREENS_DEBUG) {
    const all = [...lines].map(([route, line]) => ({ route, line, status: status.get(route), answers: sent.get(route), saved: saved.get(route), wrote: wrote.get(route), over: over.get(route), codes2: codes.get(route), ...seen.get(route) }));
    writeFileSync(process.env.SCREENS_DEBUG, JSON.stringify(all));
  }
  const pressed = [...twice].flatMap(([route, buttons]) => buttons.map((button) => ({ route, ...button })));
  const again = pressed.filter(({ count }) => count > 1).map(({ route, does, count }) => `${route}: ${does} left ${count} times`);
  assert.deepEqual(again, [], "pressed twice, a form leaves once (interaction-patterns.md, 1.10, item 6)");
  const [long, odd] = await Promise.all([
    longLists(browser, registry.screens.filter(({ route }) => lines.get(route)[4] === "?")),
    surprised(browser, registry.screens, status),
  ]);
  assert.deepEqual(odd.wrong, [], "a library with accented names, whose clock had another law, shows its screens as any other");
  for (const [route, said] of long) lines.get(route)[4] = said;
  const before = kept();
  const now = [...lines].map(([route, line]) => [route, ...settled(proven(line, before.get(route)), before.get(route))]);
  if (option === "--write") {
    writeFileSync(REPORT, `${HEADING}${now.map((line) => line.join("\t")).join("\n")}\n`);
  } else {
    const wrong = now.flatMap(([route, ...line]) =>
      line.flatMap((cell, at) => {
        const said = before.get(route)?.[at];
        // Better than the report, as above: whoever writes it next takes it in.
        if ([7, 8].includes(at) && said === "?" && cell === "yes") return [];
        return said === cell ? [] : [`${route}, question ${at + 1}: the report says ${said ?? "nothing"}, the screen says ${cell}`];
      }),
    );
    assert.deepEqual(wrong, [], "a screen no longer answers as in the report; correct the screen, or write the report again when it got better");
  }
  const cells = now.flatMap(([, ...line]) => line);
  const count = (start) => cells.filter((cell) => cell.startsWith(start)).length;
  console.log(`${pressed.length} buttons pressed twice, ${pressed.filter(({ count }) => count === 1).length} of them left once and the others not at all`);
  console.log(`${odd.lists} lists of names in order, with names in ${odd.named} tables and ${odd.moments} moments of another law`);
  console.log(`${now.length} screens, ${seen.size} opened: ${count("yes")} yes, ${count("n/a")} not applicable, ${count("no")} no, ${count("?")} to check`);
} finally {
  await browser.close();
  const closed = once(server, "exit");
  server.kill();
  await closed;
  rmSync(dir, { recursive: true, force: true });
}
