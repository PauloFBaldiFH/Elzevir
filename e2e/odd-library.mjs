// SPDX-License-Identifier: GPL-3.0-or-later
// What the fictional library of `screen-conformance.mjs` rarely has and a real one always does
// (docs/specs/interface/screen-conformance.md, item 4g): names that begin with an accent or a
// small letter, typed out of order, and moments written before the law changed the clock.
import { DatabaseSync } from "node:sqlite";

/** Names as somebody types them, and in the order somebody looks for them (names.md, item 2). */
const TYPED = ["Zanetti", "Óliver", "da Costa", "Élcio", "Ávila", "Moura", "Barros", "Alves"];
const READ = ["Alves", "Ávila", "Barros", "da Costa", "Élcio", "Moura", "Óliver", "Zanetti"];

/** The orders a list gets by mistake: by the code of each letter, with and without its case. */
const plain = (one, other) => (one < other ? -1 : 1);
const MISTAKEN = [[...TYPED].sort(plain), [...TYPED].sort((one, other) => plain(one.toLowerCase(), other.toLowerCase()))];

const quote = (name) => `"${name}"`;

/** What a person calls a thing by, in the tables of the library. */
const NAME = /^(name|surname|title|label|description|heading)$/;

/** The offset the fictional library was written with, and the one another law would give. */
const [LAW, OTHER_LAW] = ["-03:00[America/Sao_Paulo]", "-02:00[America/Sao_Paulo]"];

const tablesOf = (db) =>
  db
    .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND sql NOT LIKE 'CREATE VIRTUAL%'")
    .all()
    .map(({ name }) => name);

/** One more row of `table` for each name, equal to its first but for what tells rows apart. */
function addNames(db, table) {
  const columns = db.prepare("SELECT name, pk, type FROM pragma_table_xinfo(?) WHERE hidden = 0").all(table);
  const named = columns.find(({ name }) => NAME.test(name))?.name;
  const row = named && db.prepare(`SELECT * FROM ${quote(table)} LIMIT 1`).get();
  if (!row) return 0;
  const own = new Set(columns.filter(({ pk }) => pk > 0).map(({ name }) => name));
  for (const index of db.prepare('SELECT name FROM pragma_index_list(?) WHERE "unique" = 1').all(table)) {
    for (const { name } of db.prepare("SELECT name FROM pragma_index_info(?)").all(index.name)) if (name) own.add(name);
  }
  const parents = new Set(db.prepare('SELECT "from" FROM pragma_foreign_key_list(?)').all(table).map((one) => one.from));
  const insert = db.prepare(`INSERT INTO ${quote(table)} (${columns.map(({ name }) => quote(name)).join()}) VALUES (${columns.map(() => "?").join()})`);
  let taken = 0;
  for (const [at, name] of TYPED.entries()) {
    const values = columns.map(({ name: column }) => {
      if (column === named) return name;
      // What came with the program has its name in the language files.
      if (column === "factory") return null;
      if (column === "is_default") return 0;
      if (!own.has(column) || parents.has(column) || row[column] === null) return row[column];
      return typeof row[column] === "number" ? 700_000 + at : `${row[column]}-${at}`;
    });
    try {
      insert.run(...values);
      taken++;
    } catch {
      // A rule of the table takes no second row of this kind.
    }
  }
  return taken;
}

/** Makes the library at `file` odd. Nothing else may have it open. */
export function makeOdd(file) {
  const db = new DatabaseSync(file);
  db.exec("PRAGMA foreign_keys = ON; BEGIN");
  const tables = tablesOf(db);
  const named = tables.filter((table) => addNames(db, table) === TYPED.length);
  let moments = 0;
  for (const table of tables) {
    for (const { name } of db.prepare("SELECT name FROM pragma_table_info(?) WHERE type = 'TEXT'").all(table)) {
      try {
        const changed = db.prepare(`UPDATE ${quote(table)} SET ${quote(name)} = replace(${quote(name)}, ?, ?) WHERE instr(${quote(name)}, ?) > 0`).run(LAW, OTHER_LAW, LAW);
        moments += Number(changed.changes);
      } catch {
        // What is written once and never changed, as the log: it keeps its moments.
      }
    }
  }
  db.exec("COMMIT");
  db.close();
  return { named, moments };
}

/** Runs in the page: the names of `typed` in the order each list, table or box shows them. */
function shown(typed) {
  const first = (part) => {
    const text = part.textContent.replace(/[\u2066-\u2069]/g, "").trim();
    return typed.find((name) => text.startsWith(name)) ?? typed.find((name) => text.includes(name));
  };
  const lists = [...document.querySelectorAll("main :is(select, datalist, tbody, ul, ol, fieldset, div, section)")];
  return lists
    .map((list) => [...(list.matches("select") ? list.options : list.children)].map(first).filter(Boolean))
    .filter((names) => names.length === typed.length && new Set(names).size === typed.length);
}

/** The lists of the page with every name: how many are in order, and the ones in a mistaken one. */
export async function namesInOrder(page) {
  const lists = await page.evaluate(shown, TYPED);
  const same = (names, order) => names.join() === order.join();
  const wrong = lists.filter((names) => MISTAKEN.some((order) => same(names, order) || same([...names].reverse(), order)));
  return { right: lists.filter((names) => same(names, READ)).length, wrong: wrong.map((names) => names.join(", ")) };
}
