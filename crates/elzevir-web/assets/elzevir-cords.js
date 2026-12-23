// SPDX-License-Identifier: GPL-3.0-or-later
// Cords of the catalog canvas, shared by the staff listing and the OPAC record
// (docs/specs/catalog/listing.md, sketch v9; docs/specs/opac/search-and-record.md, item 21):
// one Bezier curve from each parent block to each child block, with the label the server
// wrote in Fluent. A block may have several parents: `data-parent` lists them separated by
// spaces and `data-cord-label` lists their labels, in the same order, separated by `|`.
// The staff canvas also says in `data-cord-missing` which parents have no role given, and
// there each authority's cord carries its own role (docs/specs/catalog/cord-list.md, items
// 15 and 16); the OPAC keeps one label for the authorities of a Work.
// A cord never runs behind a block: between neighbouring columns it stays in the gap, and
// when it skips a column (an authority straight to its Work, past the Hub) it crosses that
// column through a free lane above, between or below the blocks there.
// No inline script or style: the CSP forbids them, so everything is set from this module.
const SVG = "http://www.w3.org/2000/svg";
// Below this horizontal distance a label would cover the blocks it joins.
const MIN_LABEL_DISTANCE = 45;
// Clearance between a cord crossing a column and the blocks it passes.
const LANE_MARGIN = 10;

export function element(name, attributes) {
  const node = document.createElementNS(SVG, name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, String(value));
  return node;
}

function cordClass(parent, missing) {
  if (parent.classList.contains("card-auth")) {
    if (missing) return "cord-path dashed missing";
    return parent.dataset.block?.startsWith("assunto-") ? "cord-path dashed dotted" : "cord-path dashed";
  }
  if (missing) return "cord-path missing";
  if (parent.classList.contains("card-hub") || parent.classList.contains("card-work")) {
    return "cord-path primary";
  }
  return "cord-path";
}

// The y where a cord can cross the blocks in its way: the one closest to where it is going.
function lane(target, obstacles, height) {
  const blocked = (y) => obstacles.some((o) => y > o.top - LANE_MARGIN && y < o.bottom + LANE_MARGIN);
  if (!blocked(target)) return target;
  const candidates = obstacles
    .flatMap((o) => [o.top - LANE_MARGIN, o.bottom + LANE_MARGIN])
    .filter((y) => y >= 0 && y <= height && !blocked(y));
  return candidates.reduce((best, y) => (Math.abs(y - target) < Math.abs(best - target) ? y : best), height);
}

function route(link, cards, box) {
  const { x1, x2 } = link;
  const obstacles = cards
    .filter((card) => card.left - box.left < x2 - 1 && card.right - box.left > x1 + 1)
    .map((card) => ({ left: card.left - box.left, right: card.right - box.left, top: card.top - box.top, bottom: card.bottom - box.top }));
  if (obstacles.length === 0) return link;
  const xa = Math.min(...obstacles.map((o) => o.left));
  const xb = Math.max(...obstacles.map((o) => o.right));
  if (xa - x1 < 8 || x2 - xb < 8) return link;
  return { ...link, lane: { xa, xb, y: lane(link.y2, obstacles, box.height) } };
}

function curve(x1, y1, x2, y2) {
  const dx = Math.abs(x2 - x1) * 0.48;
  return `C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
}

export function measure(family) {
  const box = family.getBoundingClientRect();
  const blocks = [...family.querySelectorAll(".card, .item-pill")];
  const rects = new Map(blocks.map((block) => [block, block.getBoundingClientRect()]));
  const links = [];
  const ports = new Map();
  for (const child of family.querySelectorAll("[data-parent]")) {
    const parents = child.dataset.parent.split(" ").filter(Boolean);
    const labels = (child.dataset.cordLabel || "").split("|");
    const missing = child.dataset.cordMissing?.split(" ");
    const to = child.getBoundingClientRect();
    const childId = nodeId(child);
    parents.forEach((id, index) => {
      const parent = family.querySelector(`[data-node="${id}"]`);
      if (!parent) return;
      const from = parent.getBoundingClientRect();
      if (from.width < 10 || to.width < 10 || to.left < from.right) return; // stacked
      // One label per parent and kind of link: its children share the meaning, so the
      // drawing shows it on the first of those cords with room for it.
      const label = labels[index] || "";
      const x1 = from.right - box.left;
      const y1 = from.top + from.height / 2 - box.top;
      ports.set(id, { x: x1, y: y1, auth: parent.classList.contains("card-auth") });
      const others = blocks.filter((block) => block !== parent && block !== child).map((block) => rects.get(block)).filter((rect) => rect.width > 0);
      const link = {
        x1,
        y1,
        x2: to.left - box.left,
        y2: to.top + to.height / 2 - box.top,
        kind: cordClass(parent, missing?.includes(id)),
        label,
        // Authorities meet at a Work on one trunk: one label per Work there, naming every
        // kind of link on it ("written by · about"), not one per authority, unless each
        // says its role.
        labelKey: !parent.classList.contains("card-auth") ? `${id}|${label}` : missing ? `${id}|${childId}` : `${childId}|authorities`,
        // A role is worth reading in part: it is cut to the space between the blocks.
        cut: Boolean(missing) && parent.classList.contains("card-auth"),
        from: id,
        to: childId,
      };
      links.push(route(link, others, box));
    });
  }
  // Where labels must not go: every block, in the family's coordinates.
  const blocked = [...rects.values()]
    .filter((rect) => rect.width > 0)
    .map((rect) => ({ left: rect.left - box.left - 2, right: rect.right - box.left + 2, top: rect.top - box.top - 2, bottom: rect.bottom - box.top + 2 }));
  return { width: box.width, height: box.height, links, ports: [...ports.values()], blocked, font: getComputedStyle(family).fontFamily };
}

// The node a block stands for in the chain of cords: its `data-node`, or its Item.
export function nodeId(block) {
  if (block.dataset.node) return block.dataset.node;
  if (block.dataset.item) return `x${block.dataset.item}`;
  return `more-${block.dataset.parent}`;
}

// A point of the cord's Bezier curve (see `curve`) at `t`.
function curvePoint(x1, y1, x2, y2, t) {
  const dx = Math.abs(x2 - x1) * 0.48;
  const u = 1 - t;
  const at = (a, b, c, d) => u * u * u * a + 3 * u * u * t * b + 3 * u * t * t * c + t * t * t * d;
  return { x: at(x1, x1 + dx, x2 - dx, x2), y: at(y1, y1, y2, y2) };
}

// Where a label may sit along its cord, the middle first (listagem.md, item 45k).
function labelSpots({ x1, y1, x2, y2, lane: crossing }) {
  if (crossing) {
    return [0.5, 0.3, 0.7, 0.15, 0.85].map((f) => ({ x: crossing.xa + (crossing.xb - crossing.xa) * f, y: crossing.y }));
  }
  return [0.5, 0.4, 0.6, 0.3, 0.7].map((t) => curvePoint(x1, y1, x2, y2, t));
}

const overlaps = (a, b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;

let measureContext = null;
function labelWidth(text, font) {
  measureContext ??= document.createElement("canvas").getContext("2d");
  if (!measureContext) return text.length * 6.5 + 14;
  measureContext.font = `600 11px ${font}`;
  return Math.ceil(measureContext.measureText(text).width) + 14;
}

// `text` cut to `width` with an ellipsis; empty when not even three letters fit.
function cutLabel(text, font, width) {
  if (labelWidth(text, font) <= width) return text;
  for (let length = text.length - 1; length >= 3; length -= 1) {
    const shorter = `${text.slice(0, length).trimEnd()}…`;
    if (labelWidth(shorter, font) <= width) return shorter;
  }
  return "";
}

export function draw(family, { width, height, links, ports, blocked, font }) {
  let svg = family.querySelector(":scope > svg.cords");
  if (!svg) {
    svg = element("svg", { class: "cords", "aria-hidden": "true" });
    family.prepend(svg);
  }
  svg.setAttribute("width", String(width));
  svg.setAttribute("height", String(height));
  const paths = [];
  const labels = [];
  const placed = [];
  const labelled = new Set();
  // Every label and parent that shares a label key, so the one label drawn names them all.
  const shared = new Map();
  for (const { label, labelKey, from } of links) {
    if (!label) continue;
    const entry = shared.get(labelKey) ?? { texts: [], froms: [] };
    if (!entry.texts.includes(label)) entry.texts.push(label);
    if (!entry.froms.includes(from)) entry.froms.push(from);
    shared.set(labelKey, entry);
  }
  for (const link of links) {
    const { x1, y1, x2, y2, kind, label, labelKey, cut, lane: crossing, from, to } = link;
    const d = crossing
      ? `M ${x1} ${y1} ${curve(x1, y1, crossing.xa, crossing.y)} L ${crossing.xb} ${crossing.y} ${curve(crossing.xb, crossing.y, x2, y2)}`
      : `M ${x1} ${y1} ${curve(x1, y1, x2, y2)}`;
    paths.push(element("path", { class: kind, d, "data-from": from, "data-to": to }));
    if (!label || labelled.has(labelKey) || Math.abs(x2 - x1) <= MIN_LABEL_DISTANCE) continue;
    // A routed cord carries its label on the straight stretch across the skipped column.
    // A label goes where it covers no block and no other label; with no such place along
    // its cord it is left out, since the same label is on the cord beside it.
    const { texts, froms } = shared.get(labelKey) ?? { texts: [label], froms: [from] };
    const text = cut ? cutLabel(texts.join(" · "), font, (crossing ? crossing.xb - crossing.xa : x2 - x1) - 8) : texts.join(" · ");
    if (!text) continue;
    const w = labelWidth(text, font);
    const spot = labelSpots(link)
      .map(({ x, y }) => ({ left: x - w / 2, right: x + w / 2, top: y - 9, bottom: y + 9, x, y }))
      .find((box) => !blocked.some((block) => overlaps(box, block)) && !placed.some((other) => overlaps(box, other)));
    if (!spot) continue;
    labelled.add(labelKey);
    placed.push({ left: spot.left - 3, right: spot.right + 3, top: spot.top - 2, bottom: spot.bottom + 2 });
    const group = element("g", { class: "cord-label", "data-from": froms.join(" "), "data-to": to });
    group.append(element("rect", { class: "cord-label-bg", x: spot.left, y: spot.top, width: w, height: 18, rx: 5 }));
    const caption = element("text", { class: "cord-label-text", x: spot.x, y: spot.y + 3.5, "text-anchor": "middle" });
    caption.textContent = text;
    group.append(caption);
    labels.push(group);
  }
  // One port on the edge of each parent, as in the sketch.
  const dots = ports.map(({ x, y, auth }) =>
    element("circle", { class: auth ? "cord-port auth" : "cord-port", cx: x, cy: y, r: 5 }),
  );
  // Labels and ports go last so no cord crosses over them.
  svg.replaceChildren(...paths, ...labels, ...dots);
  if (family.dataset.lit) light(family, family.dataset.lit);
}

// Hover and focus light a block's chain at once, with no transition (listagem.md, item
// 45j): the block, every block above it (its Work, Hub and authorities) and every block
// below it (its Instances and Items), and the cords between them; the rest fades.
export function chain(family, start) {
  const up = new Map();
  const down = new Map();
  for (const child of family.querySelectorAll("[data-parent]")) {
    const id = nodeId(child);
    for (const parent of child.dataset.parent.split(" ").filter(Boolean)) {
      up.set(id, [...(up.get(id) ?? []), parent]);
      down.set(parent, [...(down.get(parent) ?? []), id]);
    }
  }
  const walk = (edges) => {
    const seen = new Set([start]);
    const queue = [start];
    while (queue.length > 0) {
      for (const next of edges.get(queue.pop()) ?? []) {
        if (!seen.has(next)) {
          seen.add(next);
          queue.push(next);
        }
      }
    }
    return seen;
  };
  return new Set([...walk(up), ...walk(down)]);
}

export function light(family, start) {
  const lit = chain(family, start);
  family.dataset.lit = start;
  for (const block of family.querySelectorAll(".card[data-level], .item-pill")) {
    block.classList.toggle("lit", lit.has(nodeId(block)));
  }
  for (const part of family.querySelectorAll("svg.cords [data-from]")) {
    // A shared label lists its parents: it is lit when any of its cords is.
    const fromLit = (part.dataset.from ?? "").split(" ").some((id) => lit.has(id));
    part.classList.toggle("lit", fromLit && lit.has(part.dataset.to ?? ""));
  }
}

export function unlight(family) {
  if (!family.dataset.lit) return;
  delete family.dataset.lit;
  for (const part of family.querySelectorAll(".lit")) part.classList.remove("lit");
}

// The block under the pointer, or the focused one when the pointer leaves the blocks.
document.addEventListener("pointerover", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  const block = target?.closest(".family-grid .card[data-level], .family-grid .item-pill");
  for (const family of document.querySelectorAll(".family-grid[data-lit]")) {
    if (!block || !family.contains(block)) {
      const focused = family.querySelector(".card.focused");
      if (focused) light(family, nodeId(focused));
      else unlight(family);
    }
  }
  if (block) light(block.closest(".family-grid"), nodeId(block));
});

// Redrawn whenever rows change size: new font, window, wrapped text, or a row that
// becomes visible (rows off screen are not laid out). Every position is read before
// anything is written, so layout runs once per batch.
const observer = new ResizeObserver((entries) => {
  const measured = entries.map((entry) => [entry.target, measure(entry.target)]);
  for (const [family, geometry] of measured) draw(family, geometry);
});

export function watch() {
  for (const grid of document.querySelectorAll(".family-grid:not([data-cords])")) {
    grid.dataset.cords = "";
    observer.observe(grid);
  }
}

// Only families on screen: in the full view every family is open (interface §24.5), and
// the rows off screen are drawn by the observer when they scroll in.
function onScreen(grid) {
  const box = grid.getBoundingClientRect();
  return box.bottom > 0 && box.top < window.innerHeight && box.height > 0;
}

export function redrawAll() {
  const families = [...document.querySelectorAll(".family-grid")].filter(onScreen);
  const measured = families.map((family) => [family, measure(family)]);
  for (const [family, geometry] of measured) draw(family, geometry);
}

// Every canvas already on the page is drawn as soon as the module loads.
watch();
