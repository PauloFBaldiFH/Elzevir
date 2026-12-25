// SPDX-License-Identifier: GPL-3.0-or-later
// The staff sign-in counts refused passwords and answers with a growing wait
// (docs/specs/operations/staff-profiles.md, items 21 to 26; evolution roadmap item W1-18).
// This is the Pass 3 browser probe that got the same refusal for twelve wrong passwords and
// then signed in at once, with its finding turned into assertions: from the sixth wrong
// password on the answer carries the wait, the right password only enters after it, and the
// audit log shows the refusals.
//
// Usage: node staff-sign-in-wait.mjs <elzevir binary> [browser ...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import * as playwright from "playwright";

const [binary, ...names] = process.argv.slice(2);
assert.ok(binary, "usage: node staff-sign-in-wait.mjs <elzevir binary> [browser ...]");
const browsers = names.length > 0 ? names : ["chromium", "firefox"];

const dir = mkdtempSync(join(tmpdir(), "elzevir-sign-in-wait-"));
writeFileSync(join(dir, "elzevir.lock"), "");
const password = "synthetic-admin-password";
// One account for each browser: they share the origin, and each run needs its own count.
for (const name of browsers) {
  execFileSync(binary, ["staff", "add", "--data-dir", dir, "--login", `admin-${name}`, "--admin"], {
    env: { ...process.env, ELZEVIR_STAFF_PASSWORD: password },
  });
}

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

/** Types `login` and `secret` into the form and returns the answer to the post. */
async function attempt(page, login, secret) {
  if (!page.url().endsWith("/equipe/login")) await page.goto(`${base}/equipe/login`);
  await page.fill("#login", login);
  await page.fill("#password", secret);
  // Both waits start before the form is sent: the answer's page must have loaded before
  // anything is read from it, and a wait started afterwards can see the page before it.
  const [response] = await Promise.all([
    page.waitForResponse((r) => r.request().method() === "POST"),
    page.waitForEvent("load"),
    page.keyboard.press("Enter"),
  ]);
  return response;
}

const alert = (page) => page.locator("[role=alert]").textContent();

async function check(browser, name) {
  const login = `admin-${name}`;
  const page = await (await browser.newContext({ locale: "en-US" })).newPage();

  for (let nth = 1; nth <= 4; nth++) {
    const refused = await attempt(page, login, `wrong-password-${nth}`);
    assert.equal(refused.status(), 401, `${name}: wrong password ${nth}`);
    assert.equal(await alert(page), "Invalid username or password.", `${name}: wrong password ${nth}`);
  }
  const fifth = await attempt(page, login, "wrong-password-5");
  assert.equal(fifth.status(), 401, `${name}: wrong password 5`);
  assert.equal(await alert(page), "Invalid username or password. Wait 30 seconds before trying again.", name);
  // The login is kept and the password field is ready for the next try.
  assert.equal(await page.inputValue("#login"), login, name);
  // A browser may give the focus of `autofocus` just after the page's load.
  await page.waitForFunction(() => document.activeElement?.id === "password", null, { timeout: 5000 });

  // From the sixth on, the answer carries the wait and the password is not checked.
  let left = 30;
  for (let nth = 6; nth <= 12; nth++) {
    const waiting = await attempt(page, login, `wrong-password-${nth}`);
    assert.equal(waiting.status(), 429, `${name}: wrong password ${nth}`);
    const retry = Number((await waiting.allHeaders())["retry-after"]);
    assert.ok(retry >= 1 && retry <= left, `${name}: wrong password ${nth} waits ${retry} s`);
    left = retry;
    assert.match(await alert(page), /the password was not checked\. Wait \d+ seconds? before trying again\.$/, name);
  }

  // The right password during the wait does not enter.
  const early = await attempt(page, login, password);
  assert.equal(early.status(), 429, `${name}: the right password during the wait`);
  assert.match(page.url(), /\/equipe\/login$/, name);
  const retry = Number((await early.allHeaders())["retry-after"]);

  // It enters once the wait has ended.
  await page.waitForTimeout(retry * 1000 + 250);
  await attempt(page, login, password);
  await page.waitForURL(`${base}/equipe`);
  await page.context().close();
}

/** The audit log has the five checked refusals of `login`, and nothing that was typed. */
function checkAudit(db, name) {
  const account = db.prepare("SELECT id FROM staff_accounts WHERE login = ?").get(`admin-${name}`).id;
  const rows = db
    .prepare("SELECT actor, command FROM audit_log WHERE kind = 'staff.sign_in_refused' ORDER BY seq")
    .all()
    .map((row) => ({ actor: row.actor, text: row.command, ...JSON.parse(row.command).Staff.SignInRefused }))
    .filter((row) => row.staff === account);
  assert.deepEqual(
    rows.map((row) => [row.actor, row.origin, row.refusals, row.wait_seconds]),
    [1, 2, 3, 4, 5].map((nth) => [null, "127.0.0.1", nth, nth === 5 ? 30 : 0]),
    `${name}: the refusals in the audit log`,
  );
  for (const row of rows) {
    assert.doesNotMatch(row.text, /wrong-password|admin-/, `${name}: the audit log keeps nothing typed`);
  }
}

try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    try {
      await check(browser, name);
    } finally {
      await browser.close();
    }
    const db = new DatabaseSync(join(dir, "elzevir.db"), { readOnly: true });
    try {
      checkAudit(db, name);
    } finally {
      db.close();
    }
    console.log(`${name}: the staff sign-in waits after five refusals and records them`);
  }
} finally {
  // The server writes its index as it stops; remove the folder after it exits.
  const exited = server.exitCode === null && server.signalCode === null ? once(server, "exit") : null;
  server.kill();
  await exited;
  rmSync(dir, { recursive: true, force: true });
}
