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
// image. Esc closes the panel, as every dialog does. Without this script the link opens the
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
  const stack = img.closest(".cover-stack");
  if (stack) stack.classList.add("is-loaded");
}
function coverFailed(img) {
  "use strict";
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
