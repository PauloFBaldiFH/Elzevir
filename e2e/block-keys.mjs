// SPDX-License-Identifier: GPL-3.0-or-later
// Building with blocks by keys alone, for the browser tests of the report editor.
import assert from "node:assert/strict";

/** Presses the keys one at a time, each after the editor has drawn and noted the last one. */
export const press = async (page, ...keys) => {
  for (const key of keys) {
    await page.keyboard.press(key);
    await page.evaluate(async () => {
      await window.Blockly.renderManagement.finishQueuedRenders();
      await new Promise((done) => requestAnimationFrame(() => setTimeout(() => setTimeout(done))));
    });
  }
};

/** What has the focus: a part of the toolbox, a block, a field, or the end of a stack. */
export const focused = (page) =>
  page.evaluate(() => {
    const node = window.Blockly.getFocusManager().getFocusedNode();
    if (node instanceof window.Blockly.Field) return `field ${node.name}`;
    if (node instanceof window.Blockly.Block) return `block ${node.type}`;
    if (node instanceof window.Blockly.Connection) return `stack ${node.getParentInput()?.name ?? "next"}`;
    return document.activeElement.textContent.trim();
  });

/** Presses a key until the focus is there. */
export async function reach(page, key, there) {
  const seen = [];
  for (let steps = 0; steps < 12; steps += 1) {
    await press(page, key);
    seen.push(await focused(page));
    if (seen.at(-1) === there) return;
  }
  assert.fail(`${key} never reached "${there}": ${seen.join(", ")}`);
}

/** Puts a block of the toolbox where the focus is. */
export async function put(page, part, block) {
  await press(page, "t");
  if ((await focused(page)) !== part) {
    await press(page, "Home");
    if ((await focused(page)) !== part) await reach(page, "ArrowDown", part);
  }
  await press(page, "ArrowRight");
  if ((await focused(page)) !== `block ${block}`) await reach(page, "ArrowDown", `block ${block}`);
  await press(page, "Enter", "Enter");
  assert.equal(await focused(page), `block ${block}`);
}

/** Opens a choice with many offers and takes the first one left by what is typed. */
export async function find(page, field, typed, taken) {
  if ((await focused(page)) !== `field ${field}`) await reach(page, "ArrowRight", `field ${field}`);
  await press(page, "Enter");
  await page.keyboard.type(typed);
  const active = await page.evaluate(() => document.getElementById(document.activeElement.getAttribute("aria-activedescendant"))?.textContent);
  assert.equal(active, taken);
  await press(page, "Enter");
  assert.equal(await focused(page), `field ${field}`);
}
