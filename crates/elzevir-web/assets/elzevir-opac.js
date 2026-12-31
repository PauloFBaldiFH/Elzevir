// SPDX-License-Identifier: GPL-3.0-or-later
// OPAC home (interface §23): the arrows of the "last catalogued" strip. Without this script
// the strip still scrolls sideways, so the arrows stay hidden until it runs.
function bindRecentStrip() {
  "use strict";
  const strip = document.getElementById("recent-strip");
  const nav = document.querySelector(".recent-nav");
  if (!strip || !nav) return;
  nav.hidden = false;
  nav.addEventListener("click", (event) => {
    const button = event.target instanceof Element ? event.target.closest("[data-recent]") : null;
    if (!button) return;
    const card = strip.querySelector(".recent-card");
    const step = card ? card.getBoundingClientRect().width + 16 : strip.clientWidth / 2;
    strip.scrollBy({ left: Number(button.dataset.recent) * step, behavior: "smooth" });
  });
}
bindRecentStrip();
document.addEventListener("elzevir:navigate", bindRecentStrip);

// The cover carousel (cover-carousel.md, items 7 to 13). The server draws every model as a
// row of links that scrolls; this script shows the buttons, turns Coverflow and Spotlight
// on, and moves the carousel by buttons, arrow keys, swipes and, when the library asks,
// by itself every 5 seconds.
// Every carousel of the page: the home's, and each Showcase block of a page or area
// (page-builder.md, item 33), which is a Strip that never moves by itself.
function bindCarousel() {
  "use strict";
  document.querySelectorAll("[data-carousel]").forEach(bindOneCarousel);
}

function bindOneCarousel(root) {
  "use strict";
  const track = root?.querySelector(".carousel-track");
  const items = track ? [...track.querySelectorAll(".carousel-item")] : [];
  if (!root || root.dataset.bound || items.length === 0) return;
  root.dataset.bound = "1";
  const model = root.dataset.model;
  const staged = model === "coverflow" || model === "spotlight";
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
  const status = root.querySelector("[data-carousel-status]");
  const link = (index) => items[index]?.querySelector(".carousel-link");
  let current = 0;
  let picks = [];
  root.querySelector(".carousel-controls").hidden = false;
  if (staged) root.classList.add("is-live");

  // The larger picture for the cover in the middle (item 6).
  const enlarge = (item) => {
    const img = item?.querySelector("img[data-large]");
    if (!img) return;
    const large = new Image();
    large.referrerPolicy = "no-referrer";
    // The small picture stays until the larger one is here, and for good when the source
    // has none: Amazon answers a blank picture of one pixel then.
    large.addEventListener("load", () => {
      if (large.naturalWidth >= Math.max(2, img.naturalWidth)) img.src = large.src;
    });
    large.src = img.dataset.large;
    img.removeAttribute("data-large");
  };
  // Coverflow: the middle cover, with the others turned at its sides; on phones only half
  // of each neighbour shows (item 13).
  const place = (item, offset) => {
    const distance = Math.abs(offset);
    const side = Math.sign(offset);
    const narrow = track.clientWidth < 640;
    const first = narrow ? track.clientWidth / 2 : 130;
    const shift = distance === 0 ? 0 : side * (first + (distance - 1) * 70);
    item.style.setProperty("--shift", `${shift}px`);
    item.style.setProperty("--turn", `${side * -45}deg`);
    item.style.setProperty("--scale", distance === 0 ? "1" : "0.8");
    item.style.setProperty("--layer", String(50 - distance));
    item.classList.toggle("is-far", distance > (narrow ? 1 : 4));
  };
  const draw = () => {
    items.forEach((item, index) => {
      const here = index === current;
      item.classList.toggle("is-current", here);
      if (here) link(index)?.setAttribute("aria-current", "true");
      else link(index)?.removeAttribute("aria-current");
      // The covers loop: the last titles wait at the left of the first.
      let offset = index - current;
      if (offset > items.length / 2) offset -= items.length;
      else if (offset < -items.length / 2) offset += items.length;
      if (model === "coverflow") place(item, offset);
    });
    picks.forEach((pick, index) => pick.classList.toggle("is-current", index === current));
    picks[current]?.scrollIntoView({ block: "nearest", inline: "nearest" });
    enlarge(items[current]);
  };
  // `said`: the reader moved it, so the live region tells where it is (item 10).
  const go = (index, said, focus) => {
    current = (index + items.length) % items.length;
    if (staged) draw();
    else track.scrollTo({ left: items[current].offsetLeft, behavior: reduced.matches ? "auto" : "smooth" });
    if (focus) link(current)?.focus({ preventScroll: staged });
    if (said && status) status.textContent = items[current].dataset.position;
  };
  // Strip: the first cover in view, since the reader may have scrolled it.
  const firstShown = () => Math.max(0, items.findIndex((item) => item.offsetLeft >= track.scrollLeft - 4));
  const atEnd = () => track.scrollLeft + track.clientWidth >= track.scrollWidth - 4;
  // `screen`: Strip moves by one screen (item 7); otherwise by one cover. `focus`: the
  // focus is on a cover, which Strip moves from and which follows the move.
  const step = (by, said, screen, focus) => {
    if (staged) {
      go(current + by, said, focus);
      return;
    }
    const focused = items.findIndex((item) => item.contains(document.activeElement));
    const first = focus && focused >= 0 ? focused : firstShown();
    const width = items[0].getBoundingClientRect().width + 16;
    const count = screen ? Math.max(1, Math.floor(track.clientWidth / width)) : 1;
    let target = first + by * count;
    const last = focus && focused >= 0 ? first === items.length - 1 : atEnd();
    if (by > 0 && last) target = 0;
    else if (target < 0) target = first === 0 ? items.length - 1 : 0;
    go(Math.min(target, items.length - 1), said, focus);
  };

  if (model === "spotlight") {
    // The row of small covers to pick another (item 7); the links already reach each
    // title by keyboard, so the row is for pointers only.
    const row = document.createElement("div");
    row.className = "carousel-picks";
    row.setAttribute("aria-hidden", "true");
    picks = items.map((item, index) => {
      const pick = document.createElement("button");
      pick.type = "button";
      pick.tabIndex = -1;
      pick.className = "carousel-pick";
      const cover = item.querySelector(".cover-stack").cloneNode(true);
      cover.querySelector("img")?.removeAttribute("data-large");
      cover.querySelector("img")?.setAttribute("alt", "");
      pick.append(cover);
      pick.addEventListener("click", () => go(index, true, false));
      return pick;
    });
    row.append(...picks);
    track.after(row);
  }

  root.querySelector(".carousel-controls").addEventListener("click", (event) => {
    const button = event.target instanceof Element ? event.target.closest("[data-carousel-step]") : null;
    if (button) step(Number(button.dataset.carouselStep), true, true, false);
  });
  root.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const onCover = event.target instanceof Element && event.target.closest(".carousel-link");
    step(event.key === "ArrowRight" ? 1 : -1, true, false, Boolean(onCover));
  });

  // Coverflow and Spotlight: a cover reached by Tab comes to the middle; a click on a
  // cover at the side brings it there before its link is followed; a swipe moves.
  let pressed = false;
  let swiped = false;
  let startX = null;
  if (staged) {
    track.addEventListener("dragstart", (event) => event.preventDefault());
    track.addEventListener("pointerdown", (event) => {
      pressed = true;
      startX = event.clientX;
    });
    track.addEventListener("pointerup", (event) => {
      const moved = startX === null ? 0 : event.clientX - startX;
      startX = null;
      if (Math.abs(moved) < 40) return;
      swiped = true;
      step(moved < 0 ? 1 : -1, true, false, false);
    });
    track.addEventListener("pointercancel", () => {
      startX = null;
      pressed = false;
    });
    // A press that ended elsewhere must not keep Tab from bringing covers to the middle.
    document.addEventListener("keydown", () => {
      pressed = false;
    }, true);
    track.addEventListener("focusin", (event) => {
      const index = items.findIndex((item) => item.contains(event.target));
      if (!pressed && index >= 0 && index !== current) go(index, false, false);
    });
    track.addEventListener("click", (event) => {
      pressed = false;
      const index = items.findIndex((item) => item.contains(event.target));
      if (swiped || (index >= 0 && index !== current)) event.preventDefault();
      if (!swiped && index >= 0 && index !== current) go(index, true, false);
      swiped = false;
    });
    window.addEventListener("resize", draw);
    draw();
  }

  // Turning by itself (item 9): a Pause button first, kept for the visit; stopped while
  // the pointer is over the carousel or the focus is inside it; never with reduced motion.
  if (!("moves" in root.dataset)) return;
  const pause = root.querySelector("[data-carousel-pause]");
  const key = "elzevir-carousel-paused";
  let paused = false;
  try {
    paused = sessionStorage.getItem(key) === "1";
  } catch {
    // Without storage the choice lasts until the page changes.
  }
  let hovered = false;
  let inside = false;
  const label = () => {
    if (!pause) return;
    pause.textContent = paused ? root.dataset.play : root.dataset.pause;
    pause.hidden = reduced.matches;
  };
  pause?.addEventListener("click", () => {
    paused = !paused;
    try {
      sessionStorage.setItem(key, paused ? "1" : "0");
    } catch {
      // As above: the choice still holds on this page.
    }
    label();
  });
  reduced.addEventListener("change", label);
  label();
  root.addEventListener("mouseenter", () => {
    hovered = true;
  });
  root.addEventListener("mouseleave", () => {
    hovered = false;
  });
  root.addEventListener("focusin", () => {
    inside = true;
  });
  root.addEventListener("focusout", (event) => {
    inside = event.relatedTarget instanceof Node && root.contains(event.relatedTarget);
  });
  const timer = window.setInterval(() => {
    if (!root.isConnected) {
      window.clearInterval(timer);
      return;
    }
    if (paused || hovered || inside || reduced.matches || document.hidden) return;
    step(1, false, false, false);
  }, 5000);
}
bindCarousel();
document.addEventListener("elzevir:navigate", bindCarousel);

// The address of the advanced search of `scope`.
function advancedUrl(scope) {
  return scope === "repositorios" ? "/search?escopo=repositorios&advanced=1" : "/search?advanced=1";
}

// The OPAC bar (deposit.md, stage 5, item 4): choosing a scope renames the chip inside the
// search box and its hint, as in the staff bar. Without this script the radio buttons
// still send the scope with the form.
document.addEventListener("change", (event) => {
  "use strict";
  const radio = event.target;
  if (!(radio instanceof HTMLInputElement) || radio.name !== "escopo" || !radio.closest(".opac-bar")) return;
  const box = document.getElementById("q");
  if (box && radio.dataset.hint) box.placeholder = radio.dataset.hint;
  const label = document.getElementById("opac-scope-label");
  label?.querySelector("use")?.setAttribute("href", `/static/elzevir-icons.svg#${radio.dataset.icon}`);
  const name = label?.querySelector("span");
  if (name) name.textContent = radio.dataset.label;
  // Each scope has its advanced search (deposit.md, stage 5, item 22).
  document.querySelector(".opac-bar .search-filter[data-advanced]")?.setAttribute("href", advancedUrl(radio.value));
  box?.focus();
});

// The advanced search (advanced-search.md, item 38): on the results page the bar's filter
// icon and Alt+K open and close the panel below the bar, and Esc closes it keeping what it
// holds; elsewhere they lead to the results page with the panel open. Without this script
// the icon is a link to that page.
(() => {
  "use strict";
  const box = () => document.getElementById("q");
  const scope = () => document.querySelector(".opac-bar input[name=escopo]:checked")?.value ?? "acervo";
  // The panel on this page, when it is the advanced search of the scope chosen in the bar.
  const shown = () => {
    const panel = document.getElementById("advanced-panel");
    const scopes = panel?.querySelector("form")?.dataset.scopes?.split(" ") ?? [];
    return panel && scopes.includes(scope()) ? panel : null;
  };
  const toggle = () => {
    const panel = shown();
    if (!panel) {
      window.location.assign(advancedUrl(scope()));
      return;
    }
    panel.hidden = !panel.hidden;
    if (panel.hidden) box()?.focus();
    else panel.querySelector("input[type=search]")?.focus();
  };
  document.addEventListener("click", (event) => {
    const filter = event.target instanceof Element ? event.target.closest(".opac-bar .search-filter[data-advanced]") : null;
    if (!filter || !shown()) return;
    event.preventDefault();
    toggle();
  });
  document.addEventListener("keydown", (event) => {
    const icon = document.querySelector(".opac-bar .search-filter[data-advanced]");
    if (event.altKey && !event.ctrlKey && !event.metaKey && event.code === "KeyK" && icon && !icon.hidden) {
      // The physical key, so Alt still works where it types accented letters (macOS).
      event.preventDefault();
      toggle();
      return;
    }
    const panel = document.getElementById("advanced-panel");
    if (event.key === "Escape" && panel && !panel.hidden && event.target instanceof Node && panel.contains(event.target)) {
      event.preventDefault();
      panel.hidden = true;
      box()?.focus();
    }
  });
})();

// "View" in the record's files block (deposit.md, stage 5, item 13): the file opens in a
// panel over the record, a PDF in a frame for the browser's own viewer and an image as an
// image, and a recording in the browser's own player, from the parts the page keeps aside
// ("Audio and video on the record", item 1). Esc closes the panel, as every dialog does. Without this script the link opens the
// file in a new tab.
document.addEventListener("click", (event) => {
  "use strict";
  const target = event.target instanceof Element ? event.target : null;
  const dialog = document.getElementById("file-viewer");
  if (!target || !(dialog instanceof HTMLDialogElement)) return;
  if (target.closest("[data-viewer-close]")) {
    dialog.close();
    return;
  }
  const link = target.closest("a[data-viewer]");
  if (!(link instanceof HTMLAnchorElement) || event.ctrlKey || event.metaKey || event.shiftKey) return;
  event.preventDefault();
  const body = dialog.querySelector(".file-viewer-body");
  const title = dialog.querySelector("#file-viewer-title");
  const download = dialog.querySelector(".file-viewer-download");
  if (!body || !title || !download) return;
  title.textContent = link.dataset.label ?? "";
  download.setAttribute("href", link.dataset.download ?? link.href);
  const parts = link.parentElement?.querySelector("template.player-parts");
  if (link.dataset.viewer === "player" && parts instanceof HTMLTemplateElement) {
    body.replaceChildren(document.importNode(parts.content, true));
    dialog.showModal();
    return;
  }
  const shown = document.createElement(link.dataset.viewer === "image" ? "img" : "iframe");
  shown.setAttribute("src", link.getAttribute("href") ?? link.href);
  if (shown instanceof HTMLImageElement) shown.alt = link.dataset.label ?? "";
  else shown.title = link.dataset.label ?? "";
  body.replaceChildren(shown);
  dialog.showModal();
});
// A closed panel lets go of the file, so a long PDF stops loading.
document.addEventListener("close", (event) => {
  "use strict";
  if (event.target instanceof HTMLDialogElement && event.target.id === "file-viewer") {
    event.target.querySelector(".file-viewer-body")?.replaceChildren();
  }
}, true);
// Covers (covers.md, items 27 and 29): a picture lies on the cover's sketch or on the
// drawn cover, which is hidden once the picture has loaded, so a narrow picture shows no
// drawing at its sides. A picture that does not load is taken away: a sketch stays, now
// with the title on it; else the drawn cover stays, and on the record page the placeholder
// drawn after it comes back. Without this script the drawing stays under the picture.
function coverLoaded(img) {
  "use strict";
  // Amazon answers a blank picture of one pixel for a cover it no longer has.
  if (img.naturalWidth <= 1) {
    coverFailed(img);
    return;
  }
  const stack = img.closest(".cover-stack");
  if (!stack) return;
  stack.classList.add("is-loaded");
  if (stack.classList.contains("carousel-cover")) frameCover(img, stack);
}
// A carousel cover fills its 2:3 box (cover-carousel.md, item 6). A picture that would lose
// more than a fifth of itself is shown whole instead, over a blurred copy that fills the box.
function frameCover(img, stack) {
  "use strict";
  const shape = (img.naturalWidth / img.naturalHeight) * 1.5;
  const framed = Math.min(shape, 1 / shape) < 0.8;
  stack.classList.toggle("is-framed", framed);
  stack.querySelector(".cover-backdrop")?.remove();
  if (!framed) return;
  const backdrop = document.createElement("img");
  backdrop.className = "cover-backdrop";
  backdrop.alt = "";
  backdrop.setAttribute("aria-hidden", "true");
  backdrop.referrerPolicy = "no-referrer";
  backdrop.src = img.currentSrc || img.src;
  img.before(backdrop);
}
function coverFailed(img) {
  "use strict";
  // A picture that names its link leaves its text behind (cover-carousel.md, item 8).
  if (img.alt && img.closest(".carousel-link")) img.before(Object.assign(document.createElement("span"), { className: "visually-hidden", textContent: img.alt }));
  const sketched = img.closest(".cover-stack.has-sketch");
  if (sketched) {
    sketched.classList.add("is-failed");
    img.remove();
    return;
  }
  const shown = img.closest("[data-cover-box]") || img;
  const placeholder = shown.nextElementSibling;
  if (placeholder && placeholder.classList.contains("book-cover")) placeholder.hidden = false;
  shown.remove();
}
document.addEventListener("load", (event) => {
  "use strict";
  const img = event.target;
  if (img instanceof HTMLImageElement && img.hasAttribute("data-cover")) coverLoaded(img);
}, true);
document.addEventListener("error", (event) => {
  "use strict";
  const img = event.target;
  if (img instanceof HTMLImageElement && img.hasAttribute("data-cover")) coverFailed(img);
}, true);
// Pictures that finished before this script ran.
for (const img of document.querySelectorAll("img[data-cover]")) {
  if (!img.complete) continue;
  if (img.naturalWidth === 0) coverFailed(img);
  else coverLoaded(img);
}
// A select whose options have icons shows the chosen one's icon beside it, as in the
// catalog (complete-bibframe.md, item 14; suggestions.md, item 7).
document.addEventListener("change", (event) => {
  "use strict";
  const select = event.target instanceof HTMLSelectElement ? event.target : null;
  const icon = select?.previousElementSibling;
  if (!icon?.classList.contains("select-icon")) return;
  const symbol = select.selectedOptions[0]?.dataset.icon ?? "";
  icon.hidden = !symbol;
  icon.querySelector("use")?.setAttribute("href", `/static/elzevir-icons.svg#${symbol}`);
});

// "Copy" beside text the reader takes away (citation-and-interchange.md, item 15): as
// formatted text too, so the title stays bold in a word processor. The button shows only
// where the browser can copy.
function bindCopy() {
  "use strict";
  document.querySelectorAll("button[data-copy]").forEach((button) => {
    const source = document.getElementById(button.dataset.copy);
    const status = button.parentElement?.querySelector("[data-copied]");
    if (!source || !navigator.clipboard || !button.hidden) return;
    button.hidden = false;
    button.addEventListener("click", async () => {
      const paragraphs = [...source.querySelectorAll("p")];
      const text = paragraphs.map((line) => line.textContent.trim()).join("\n\n");
      const html = paragraphs.map((line) => `<p>${line.innerHTML}</p>`).join("");
      let said = "copied";
      try {
        if (window.ClipboardItem) {
          await navigator.clipboard.write([
            new ClipboardItem({
              "text/html": new Blob([html], { type: "text/html" }),
              "text/plain": new Blob([text], { type: "text/plain" }),
            }),
          ]);
        } else {
          await navigator.clipboard.writeText(text);
        }
      } catch {
        said = "failed";
      }
      if (status) status.textContent = status.dataset[said] ?? "";
    });
  });
}
bindCopy();
document.addEventListener("elzevir:navigate", bindCopy);

// Walking through the results (search-and-record.md, item 21a). The list stays in this tab
// (`sessionStorage`), never on the server: what a visitor searched for is theirs.
const WALK = "elzevir-results";

function readWalk() {
  try { return JSON.parse(sessionStorage.getItem(WALK)); } catch { return null; }
}

function keepWalk(walk) {
  try { sessionStorage.setItem(WALK, JSON.stringify(walk)); } catch { /* The links stay out. */ }
}

// The results of a page, in order, with the pages before and after it.
function walkOf(results, address) {
  const page = (rel) => {
    const link = results.querySelector(`.pages a[rel="${rel}"]`);
    return link ? new URL(link.getAttribute("href"), address).href : null;
  };
  const records = [...results.querySelectorAll("a.result-title")]
    .map((link) => new URL(link.getAttribute("href"), address).pathname);
  return { address, records, previous: page("prev"), next: page("next") };
}

// In the capture phase, so that the list is kept before the page changes.
document.addEventListener("click", (event) => {
  const link = event.target instanceof Element ? event.target.closest("#results a.result-title, #results .opac-hit a") : null;
  const results = link?.closest("#results");
  if (results) keepWalk(walkOf(results, location.href));
}, true);

function bindResultsWalk() {
  "use strict";
  const nav = document.querySelector("[data-results-walk]");
  const walk = readWalk();
  const at = walk?.records?.indexOf(`/record/${nav?.dataset.resultsWalk}`) ?? -1;
  if (!nav || at < 0 || nav.dataset.bound) return;
  nav.dataset.bound = "1";
  nav.querySelector('[data-walk="back"]').href = walk.address;
  const bind = (name, step, page) => {
    const link = nav.querySelector(`[data-walk="${name}"]`);
    const record = walk.records[at + step];
    link.hidden = !record && !page;
    if (record) link.href = record;
    if (record || !page) return;
    // Past the end of the page: the next record is on another page of the results, and that
    // page itself opens when it cannot be read.
    link.href = page;
    link.dataset.noPrefetch = "";
    link.addEventListener("click", async (event) => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.button !== 0) return;
      event.preventDefault();
      let target = page;
      try {
        const answer = await fetch(page, { headers: { Accept: "text/html" } });
        const results = new DOMParser().parseFromString(await answer.text(), "text/html").getElementById("results");
        const other = results && walkOf(results, page);
        if (answer.ok && other?.records.length) {
          keepWalk(other);
          target = step > 0 ? other.records[0] : other.records[other.records.length - 1];
        }
      } catch { /* The page of results opens instead. */ }
      location.assign(target);
    });
  };
  bind("previous", -1, walk.previous);
  bind("next", 1, walk.next);
  nav.hidden = false;
}
bindResultsWalk();
document.addEventListener("elzevir:navigate", bindResultsWalk);

// A visitor's own searches (own-searches.md). They stay in this tab (`sessionStorage`) and
// are never sent: the library does not learn what anybody searched for.
const SEARCHES = "elzevir-searches";
const MOST_SEARCHES = 50;
const ON_ACCOUNT = "elzevir-searches-on-account";
const otherTabs = "BroadcastChannel" in window ? new BroadcastChannel(SEARCHES) : null;

// Only addresses of a search of this OPAC, whatever the storage holds.
function readSearches() {
  try {
    const kept = JSON.parse(sessionStorage.getItem(SEARCHES));
    return Array.isArray(kept)
      ? kept.filter((search) => typeof search?.address === "string" && search.address.startsWith("/search?"))
      : [];
  } catch { return []; }
}

function keepSearches(searches) {
  try {
    if (searches.length) sessionStorage.setItem(SEARCHES, JSON.stringify(searches));
    else sessionStorage.removeItem(SEARCHES);
  } catch { /* Without storage there is no list. */ }
}

function onAccount() {
  try { return sessionStorage.getItem(ON_ACCOUNT) !== null; } catch { return false; }
}

function forgetVisit() {
  keepSearches([]);
  try { sessionStorage.removeItem(WALK); sessionStorage.removeItem(ON_ACCOUNT); } catch { /* Nothing was kept either. */ }
  // Neither is the search still on this page kept again.
  delete document.getElementById("results")?.dataset.ownSearch;
  bindOwnSearches();
}

// The search on the page goes to the top of the list, once whatever its pages.
function keepOwnSearch() {
  const shown = document.getElementById("results")?.dataset ?? {};
  const { ownSearch: said, ownAddress: address, ownFound: found, ownToken: csrf } = shown;
  if (!said || !address) return;
  // A patron who asked for it has them on the account, and the link leads there in this visit.
  if (csrf) {
    navigator.sendBeacon("/my-searches/keep", new URLSearchParams({ csrf, address, said, found: shown.ownTotal }));
    delete shown.ownSearch;
    try { sessionStorage.setItem(ON_ACCOUNT, "1"); } catch { /* The Privacy page leads there too. */ }
    return;
  }
  const others = readSearches().filter((search) => search.address !== address);
  keepSearches([{ said, address, found }, ...others].slice(0, MOST_SEARCHES));
}

function drawOwnSearches(root) {
  const searches = readSearches();
  const list = root.querySelector("ol");
  list.replaceChildren(...searches.map((search) => {
    const line = root.querySelector("template").content.firstElementChild.cloneNode(true);
    const link = line.querySelector("a");
    link.href = search.address;
    link.textContent = search.said;
    line.querySelector("[data-found]").textContent = search.found ?? "";
    const forget = line.querySelector("[data-forget]");
    forget.setAttribute("aria-label", forget.dataset.forget.replace("{search}", search.said));
    forget.dataset.forget = search.address;
    return line;
  }));
  list.hidden = searches.length === 0;
  root.querySelector("[data-forget-all]").hidden = searches.length === 0;
  root.querySelector("[data-own-searches-none]").hidden = searches.length > 0;
  // Beside the searches of the account, an empty list of the visit says nothing.
  if ("hideEmpty" in root.dataset) root.hidden = searches.length === 0;
}

function bindOwnSearches() {
  "use strict";
  const link = document.querySelector("a[data-own-searches]");
  // The staff pages have no such link and say nothing about the choice.
  if (!link) {
    if (document.getElementById("opac-bar")) keepSearches([]);
    return;
  }
  keepOwnSearch();
  link.hidden = readSearches().length === 0 && !onAccount();
  const root = document.querySelector("[data-own-searches-list]");
  if (root) drawOwnSearches(root);
}
bindOwnSearches();
document.addEventListener("elzevir:navigate", bindOwnSearches);
document.addEventListener("htmx:afterSettle", bindOwnSearches);
// A page brought back by the Back button shows the list as it is now.
window.addEventListener("pageshow", (event) => { if (event.persisted) bindOwnSearches(); });

document.addEventListener("click", (event) => {
  const button = event.target instanceof Element ? event.target.closest("[data-forget], [data-forget-all]") : null;
  const root = button?.closest("[data-own-searches-list]");
  if (!root) return;
  if ("forgetAll" in button.dataset) {
    keepSearches([]);
  } else {
    keepSearches(readSearches().filter((search) => search.address !== button.dataset.forget));
  }
  const at = [...root.querySelectorAll("[data-forget]")].indexOf(button);
  bindOwnSearches();
  // The focus goes to the line that took the place, or to the text of the empty list.
  const left = root.querySelectorAll("[data-forget]");
  (left[Math.min(at, left.length - 1)] ?? (root.hidden ? document.querySelector("h1") : root.querySelector("[data-own-searches-none]"))).focus();
});

// Whoever signs in or out may be somebody else: the visit ends, in every tab.
document.addEventListener("submit", (event) => {
  const action = event.target instanceof HTMLFormElement ? event.target.getAttribute("action") : null;
  if (action !== "/conta/entrar" && action !== "/conta/sair") return;
  forgetVisit();
  otherTabs?.postMessage("forget");
}, true);
otherTabs?.addEventListener("message", forgetVisit);
