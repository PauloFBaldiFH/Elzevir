// SPDX-License-Identifier: GPL-3.0-or-later
// A self-service station (docs/specs/circulation/self-service.md, items 13 and 14). Without
// this script the page asks again by itself once the visit is over; with it the screen clears
// after the time the library chose without use, with a warning in the last seconds.

const WARNING = 15;
const idle = document.querySelector("[data-station-idle]");
const warning = document.querySelector("[data-station-warning]");

if (idle) {
  const seconds = Number(idle.dataset.stationIdle);
  let ends = Date.now() + seconds * 1000;
  let over = false;
  const touched = () => {
    if (over) return;
    ends = Date.now() + seconds * 1000;
    if (warning) warning.textContent = "";
  };
  for (const kind of ["keydown", "pointerdown"]) document.addEventListener(kind, touched, true);
  // Something was sent: the answer is on its way, and brings its own time.
  document.addEventListener("submit", () => { over = true; }, true);
  setInterval(() => {
    if (over) return;
    const left = Math.ceil((ends - Date.now()) / 1000);
    if (left <= 0) {
      over = true;
      if (idle instanceof HTMLFormElement) idle.submit();
      else location.replace("/autoatendimento");
    } else if (warning && left <= WARNING && !warning.textContent) {
      // Said once: a number that changes every second would be read out every second.
      warning.textContent = warning.dataset.stationWarning;
    }
  }, 500);
}

const print = document.querySelector("[data-station-print]");
if (print) {
  print.hidden = false;
  print.addEventListener("click", () => window.print());
}

// The page the "Back" key brings is of a visit that may be over.
window.addEventListener("pageshow", (event) => { if (event.persisted) location.replace("/autoatendimento"); });
