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
