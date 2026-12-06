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
  box?.focus();
});

// Covers (covers.md, item 27): an outside cover that does not load leaves the placeholder
// drawn after it, so the page looks as if the record had no cover. Without this script the
// browser shows its own sign of a missing picture.
function coverFailed(img) {
  "use strict";
  const shown = img.closest("[data-cover-box]") || img;
  const placeholder = shown.nextElementSibling;
  if (placeholder && placeholder.classList.contains("book-cover")) placeholder.hidden = false;
  shown.remove();
}
document.addEventListener("error", (event) => {
  "use strict";
  const img = event.target;
  if (img instanceof HTMLImageElement && img.hasAttribute("data-cover")) coverFailed(img);
}, true);
// A picture that failed before this script ran.
for (const img of document.querySelectorAll("img[data-cover]")) {
  if (img.complete && img.naturalWidth === 0) coverFailed(img);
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
