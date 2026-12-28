// SPDX-License-Identifier: GPL-3.0-or-later
// Makes every list of the fictional library of `screen-conformance.mjs` longer than a page
// (docs/specs/interface/screen-conformance.md, item 5a): what `screen-library-long.sql` adds,
// then copies of the rows each table has. A list that says no total, or no order, shows it only
// when it is long.
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";

/** How many copies each row gets. */
const COPIES = 60;

/** Tables where a second row of the same kind is not a longer list but another rule. */
const SINGLE = /_settings$|^circulation_rules$/;

const quote = (name) => `"${name}"`;

/** What one table is: its columns, the ones that tell a row from another, and its parents. */
function shape(db, name) {
  const columns = db.prepare("SELECT name, pk FROM pragma_table_xinfo(?) WHERE hidden = 0").all(name);
  const key = columns.filter(({ pk }) => pk > 0).map((one) => one.name);
  const own = new Set(key.length === 1 ? key : []);
  for (const index of db.prepare('SELECT name FROM pragma_index_list(?) WHERE "unique" = 1').all(name)) {
    for (const column of db.prepare("SELECT name FROM pragma_index_info(?)").all(index.name)) if (column.name) own.add(column.name);
  }
  const parents = new Set(db.prepare('SELECT "from" FROM pragma_foreign_key_list(?)').all(name).map((one) => one.from));
  return { name, columns: columns.map((one) => one.name), key, own: [...own], parents };
}

/** The number a copy takes, far from the ones the library writes by itself. */
const apart = (value, copy, at) => value + 100_000 + copy + 1000 * at;

/**
 * The ways to make a copy another row, from the most to the least different: its own names
 * and numbers, then whom it is about. The first the library takes is the one used.
 */
function ways({ key, own, parents }) {
  const mine = own.filter((column) => !parents.has(column));
  const base = key.length === 1 && !parents.has(key[0]) ? key : [];
  const near = (value, copy) => value + copy;
  const far = [0, 1, 2, 3, 4, 5].map((at) => (value, copy) => apart(value, copy, at));
  // A row that is a part of its parent follows the parent's own copies.
  const steps = key.length === 1 && parents.has(key[0]) ? [...far, near] : [near, ...far];
  const alone = [mine, ...mine.map((column) => [...base, column]), base].filter((columns) => columns.length > 0);
  const about = own
    .filter((column) => parents.has(column))
    .flatMap((column) => steps.flatMap((step) => [mine, base].map((columns) => ({ changed: [...columns, column], step }))));
  return [...alone.map((changed) => ({ changed })), ...about];
}

/** The value of a column in a copy. */
function valueOf(table, row, column, { changed, step }, copy, at) {
  const value = row[column];
  // What came with the program has its name in the language files: a copy is the library's own.
  if (column === "factory") return null;
  if ("factory" in row && column === "name") return `Fictional ${table.name} ${at}-${copy}`;
  if ("factory" in row && column === "formula") return "Vol. {X}";
  // Only one is the one used when nothing is said.
  if (column === "is_default") return 0;
  if (!changed.includes(column) || value === null) return value;
  if (typeof value !== "number") return value.length === 64 ? String(copy).padStart(3, "0") + value.slice(3) : `${value}-${copy}`;
  return step && table.parents.has(column) ? step(value, copy) : apart(value, copy, at);
}

/** Copies the first and the last rows of a table; how many copies the library took. */
function copy(db, name) {
  const { have } = db.prepare(`SELECT count(*) AS have FROM ${quote(name)}`).get();
  if (have === 0 || have >= COPIES) return COPIES;
  const some = db.prepare(`SELECT * FROM ${quote(name)} LIMIT 3 OFFSET ?`);
  const rows = [...some.all(0), ...(have > 3 ? some.all(Math.max(3, have - 3)) : [])];
  const table = shape(db, name);
  const insert = db.prepare(`INSERT INTO ${quote(name)} (${table.columns.map(quote).join()}) VALUES (${table.columns.map(() => "?").join()})`);
  const tries = ways(table);
  let taken = 0;
  for (const [at, row] of rows.entries()) {
    for (let number = 1; number <= COPIES; number++) {
      for (const way of tries) {
        try {
          insert.run(...table.columns.map((column) => valueOf(table, row, column, way, number, at)));
          taken++;
          break;
        } catch {
          // A rule of the table refused this way: the next one.
        }
      }
    }
  }
  return taken;
}

/** Makes the lists of the library at `file` long. Nothing else may have it open. */
export function lengthen(file) {
  const db = new DatabaseSync(file);
  db.exec("PRAGMA foreign_keys = ON; BEGIN");
  db.exec(readFileSync(new URL("screen-library-long.sql", import.meta.url), "utf8"));
  const tables = db
    .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND sql NOT LIKE 'CREATE VIRTUAL%'")
    .all()
    .map(({ name }) => name)
    .filter((name) => !SINGLE.test(name));
  // A table written before its parent has its turn again.
  for (const name of tables.filter((one) => copy(db, one) < COPIES / 2)) copy(db, name);
  db.exec("COMMIT");
  db.close();
}
