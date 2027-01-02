// SPDX-License-Identifier: GPL-3.0-or-later
// Whether a form leaves once when its button is pressed twice
// (docs/specs/interface/screen-conformance.md, item 4f; interaction-patterns.md, 1.10, item 6).
// It is asked of every form that writes, of every screen, as the page stands: nothing is filled
// in, and what leaves is stopped on the way, so the server never learns of it and no form
// decides what is left for another. Used by `screen-conformance.mjs`.

/** The moment between the two presses, in milliseconds: a double click. */
const BETWEEN = 50;

/** How long the second press has to leave too, in milliseconds. */
const PATIENCE = 60;

/**
 * How long the first answer is kept back, in milliseconds. At times the browser holds the page
 * still until the answer comes: were the answer to wait for the second press, neither would
 * ever come.
 */
const HELD = 2_000;

/** How long a page may take to answer the presses at all, in milliseconds. */
const STUCK = 15_000;

/**
 * The buttons that change a draft on the page, as "one more field" or "move it up": a script
 * asks the server to draw the form again, each press is one step more, and nothing is saved.
 */
const DRAWS = "form:is([data-label-design], [data-card-design]) button[name=action]:not([value=save]), [data-part-action]";

/**
 * Runs in the page: each form that writes, by its place, with the place of each of its buttons
 * that sends something else. A desk that reads codes keeps each reading, and answers question 4.
 */
function buttons(draws) {
  const seen = new Set();
  return [...document.querySelectorAll("main form")].flatMap((form, at) => {
    if (form.getAttribute("method")?.toLowerCase() !== "post" || form.querySelector("input[data-scan], input[data-scan-own]")) return [];
    return [...form.elements].flatMap((button, place) => {
      if (button.type !== "submit" || button.matches(draws)) return [];
      const does = `${button.getAttribute("formaction") ?? form.getAttribute("action") ?? ""} ${button.name}=${button.value}`.replace(/\d+/g, "#");
      if (seen.has(does)) return [];
      seen.add(does);
      return [{ at, place, does }];
    });
  });
}

/** Runs in the page: presses the button twice, as it is, whatever the browser would ask for first. */
async function press([{ at, place }, between]) {
  const form = document.querySelectorAll("main form")[at];
  const button = form?.elements[place];
  if (!button) return;
  form.noValidate = true;
  button.disabled = false;
  button.click();
  await new Promise((done) => setTimeout(done, between));
  button.click();
}

/**
 * How many times each button of the page `open` opens sends when it is pressed twice, the answer
 * to the first press kept back for `HELD`: `{ does, count }`, where 0 is a form its own script
 * did not let go. A page that stops is opened again and asked once more, and fails the check
 * when it stops again.
 */
export async function leavesOnce(page, open) {
  let sent = 0;
  let answer = null;
  let late = 0;
  await page.route("**/*", async (route) => {
    if (route.request().method() !== "POST") return route.continue().catch(() => {});
    sent++;
    await Promise.race([answer?.promise, new Promise((done) => setTimeout(done, HELD))]);
    // The browser stays on the page, as when what came was nothing to show.
    await route.fulfill({ status: 204 }).catch(() => {});
  });
  const times = async (button, again) => {
    sent = 0;
    answer = Promise.withResolvers();
    const stuck = new Promise((done) => { late = setTimeout(() => done("stopped"), STUCK); });
    const pressing = page.evaluate(press, [button, BETWEEN]);
    const end = await Promise.race([pressing, stuck]).finally(() => clearTimeout(late));
    if (end === "stopped") {
      if (again) throw new Error(`${page.url()}: the page stopped at ${button.does}`);
      pressing.catch(() => {});
      answer.resolve();
      return null;
    }
    await page.waitForTimeout(PATIENCE);
    const count = sent;
    answer.resolve();
    await page.waitForTimeout(0);
    return count;
  };
  const found = [];
  await open();
  for (const button of await page.evaluate(buttons, DRAWS)) {
    let count = await times(button, false);
    // What an earlier button did to the page may have kept this one from answering for itself, and
    // a page that stood still pressed again after the answer, when it may send again.
    if (count !== 1) {
      await open();
      count = await times(button, true);
    }
    found.push({ does: button.does, count });
  }
  await page.unroute("**/*");
  return found;
}
