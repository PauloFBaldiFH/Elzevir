// SPDX-License-Identifier: GPL-3.0-or-later
// The sounds of the desk (docs/specs/interface/account-preferences.md, items 25 and 26), for
// the accounts that turned them on: a low tone for what needs attention and, when asked, a
// high one for what went well. Each says what the page already says in words.

const chosen = document.documentElement.dataset.sound;
// What needs a person: a refusal, a question, a notice of the reading, a next step.
const ATTENTION = ".strip-refused, .codes-refused, [data-outcome=refused], [data-outcome=asking]";
const NOTICED = ".strip-warn, .strip-line:not(.cover-line) .strip-next";
const RESULT = ".strip-line, .codes-alert[role]";
const LOW = 220;
const HIGH = 880;

let audio = null;

/** Plays `tones` one after the other; false when the browser does not let the page. */
async function play(...tones) {
  try {
    audio ??= new AudioContext();
    // A blocked context never answers, so nobody waits for it for long.
    await Promise.race([audio.resume(), new Promise((resolve) => setTimeout(resolve, 300))]);
    if (audio.state !== "running") return false;
    tones.forEach((frequency, at) => {
      const start = audio.currentTime + at * 0.4;
      const tone = audio.createOscillator();
      const volume = audio.createGain();
      tone.frequency.value = frequency;
      volume.gain.value = 0.2;
      tone.connect(volume).connect(audio.destination);
      tone.start(start);
      tone.stop(start + (frequency === LOW ? 0.25 : 0.1));
    });
    return true;
  } catch {
    return false;
  }
}

const attention = (result) => result.matches(ATTENTION) || result.querySelector(NOTICED) !== null;

/** One sound for `results`, however many: attention wins. */
function say(results) {
  if (!results.length) return;
  const tone = results.some(attention) ? LOW : chosen === "every" ? HIGH : 0;
  if (!tone) return;
  // For the browser scripts, which cannot hear.
  document.documentElement.dataset.sounded = `${document.documentElement.dataset.sounded ?? ""}${tone === LOW ? "!" : "."}`;
  void play(tone);
}

if (chosen) {
  // The page that answers a reading, on a screen that receives them; the lines of the
  // readings before it sounded in their turn.
  const answered = () => {
    if (!document.querySelector("main [data-scan]")) return;
    say([...document.querySelectorAll(`main :is(${RESULT})`)].filter((line) => !line.closest(".earlier-readings")));
  };
  document.addEventListener("elzevir:navigate", answered);
  answered();
  // The lines that arrive in the page. The live inventory has a sound of its own.
  new MutationObserver((changes) => {
    const added = changes.flatMap((change) => [...change.addedNodes]);
    const lines = added.filter((node) => node instanceof Element && node.matches(".strip-line:not(.shelf-line)"));
    say(lines);
  }).observe(document.body, { childList: true, subtree: true });
}

const box = document.querySelector("[data-sound-try]");
if (box) {
  box.hidden = false;
  box.querySelector("button").addEventListener("click", async () => {
    const played = await play(HIGH, LOW);
    box.querySelector("[role=status]").textContent = played ? box.dataset.played : box.dataset.blocked;
  });
}
