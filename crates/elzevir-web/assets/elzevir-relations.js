// SPDX-License-Identifier: GPL-3.0-or-later
// The keyboard of a relation map (docs/specs/interface/relation-map.md, item 7). The cords
// are drawn by the canvas's own script; without either, the blocks are stacked and the
// list, a plain `<details>`, has every relation.
import { light, nodeId, unlight, watch } from "/static/elzevir-cords.js";

const BLOCK = ".relation-map .card";
/** The block each list was opened from, which `Esc` gives the focus back to. */
const openedFrom = new WeakMap();

const parents = (block) => (block.dataset.parent ?? "").split(" ").filter(Boolean);

// The block `←` or `→` goes to: one tied to this in the next column, else its first.
function across(block, step) {
  const map = block.closest(".relation-map");
  const tracks = [...map.querySelectorAll(".track")].filter((track) => track.querySelector(".card"));
  const next = tracks[tracks.indexOf(block.closest(".track")) + step];
  if (!next) return null;
  const blocks = [...next.querySelectorAll(".card")];
  const tied = (other) => (step > 0 ? parents(other).includes(block.id) : parents(block).includes(other.id));
  return blocks.find(tied) ?? blocks[0];
}

function beside(list, one, step) {
  const all = [...list];
  return all[all.indexOf(one) + step] ?? null;
}

function openList(block) {
  const list = block.closest(".relations").querySelector(".relation-list");
  const line = list.querySelector(`[data-of="${CSS.escape(block.id)}"] .cord-line`);
  if (!line) return;
  openedFrom.set(list, block);
  list.open = true;
  line.focus();
}

function onBlock(event, block) {
  switch (event.key) {
    case "ArrowLeft":
    case "ArrowRight":
      return across(block, event.key === "ArrowLeft" ? -1 : 1);
    case "ArrowUp":
    case "ArrowDown":
      return beside(block.closest(".track").querySelectorAll(".card"), block, event.key === "ArrowUp" ? -1 : 1);
    case "Enter":
      // On the name itself, Enter is the link's own.
      if (event.target === block) block.querySelector("a[href]")?.click();
      return undefined;
    case "c":
    case "C":
      openList(block);
      return null;
    default:
      return undefined;
  }
}

function onList(event, list) {
  if (event.key === "Escape") {
    const from = openedFrom.get(list);
    list.open = false;
    return from ?? list.querySelector("summary");
  }
  const line = event.target.closest(".cord-line");
  if (line && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
    return beside(list.querySelectorAll(".cord-line"), line, event.key === "ArrowUp" ? -1 : 1);
  }
  if (line && event.key === "Enter") {
    return document.getElementById(line.hash.slice(1));
  }
  return undefined;
}

// `undefined` leaves the key to the browser; `null` takes it with nowhere to go.
document.addEventListener("keydown", (event) => {
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const target = event.target instanceof Element ? event.target : null;
  const block = target?.closest(BLOCK);
  const list = target?.closest(".relation-list[open]");
  const next = block ? onBlock(event, block) : list ? onList(event, list) : undefined;
  if (next === undefined) return;
  event.preventDefault();
  next?.focus();
});

// The block in focus lights its chain, as the one under the pointer does.
document.addEventListener("focusin", (event) => {
  const block = event.target instanceof Element ? event.target.closest(BLOCK) : null;
  for (const map of document.querySelectorAll(".relation-map")) {
    if (block && map.contains(block)) light(map, nodeId(block));
    else unlight(map);
  }
});

watch();
