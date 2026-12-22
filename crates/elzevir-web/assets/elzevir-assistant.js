// SPDX-License-Identifier: GPL-3.0-or-later
// The assistant's panel beside the staff screens (docs/specs/interface/assistant.md,
// section 3). The server draws the conversation; this script opens the panel, sends the
// question and shows what comes back. It never reads what is on the screen.
(() => {
  "use strict";
  const ADDRESS = "/equipe/ia/assistente";
  // Only that the panel is open and a question not yet sent, for the next page of this
  // tab. The session's token says whose they are.
  const OPEN = "elzevir-assistant";
  let origin = null;
  let waiting = null;

  const panel = () => document.getElementById("assistant");
  const button = () => document.querySelector('.ai-btn[aria-controls="assistant"]');
  const token = () =>
    document.querySelector('#staff-bar form[action="/equipe/logout"] input[name="csrf"]')?.value;
  const input = () => panel()?.querySelector("textarea");

  const remembered = () => {
    try {
      const kept = JSON.parse(sessionStorage.getItem(OPEN));
      return kept?.token && kept.token === token() ? kept : null;
    } catch {
      return null;
    }
  };
  const remember = () => {
    try {
      const open = panel() && !panel().hidden;
      if (open) {
        sessionStorage.setItem(OPEN, JSON.stringify({ token: token(), draft: input()?.value ?? "" }));
      } else {
        sessionStorage.removeItem(OPEN);
      }
    } catch {
      // Without this storage the panel starts closed on the next page, and nothing else.
    }
  };

  const request = async (address, options = {}) => {
    const response = await fetch(address, {
      ...options,
      headers: { ...options.headers, "x-elzevir-csrf": token() ?? "" },
      mode: "same-origin", cache: "no-store", redirect: "error", referrerPolicy: "no-referrer",
    });
    return { status: response.status, ok: response.ok, text: await response.text() };
  };

  const say = text => {
    const status = panel()?.querySelector("[role=status]");
    if (status) status.textContent = text;
  };
  const refuse = text => {
    const line = panel()?.querySelector("#assistant-refused");
    if (!line) return;
    line.textContent = text;
    line.hidden = !text;
  };
  const draw = html => {
    const log = panel()?.querySelector(".assistant-log");
    if (!log) return;
    log.innerHTML = html;
    const last = log.querySelector(".assistant-turn:last-child");
    // The start of the last question, so a long answer is read from its beginning.
    if (last) log.scrollTop = last.offsetTop - log.offsetTop;
  };
  const isWaiting = () => Boolean(panel()?.querySelector(".assistant-turns[data-waiting]"));
  const busy = on => {
    for (const control of panel()?.querySelectorAll('.assistant-send, [data-assistant="new"]') ?? []) {
      // Still in reach of the keyboard, so the focus is not lost when it changes.
      control.setAttribute("aria-disabled", String(on));
    }
  };

  // Asks until the answer is there. The server holds each request for some seconds.
  const follow = async () => {
    if (waiting || !isWaiting()) return;
    const mine = waiting = {};
    busy(true);
    say(panel().querySelector("[role=status]").dataset.waits);
    let failed = 0;
    while (waiting === mine && isWaiting()) {
      const started = Date.now();
      try {
        const reply = await request(ADDRESS + "/resposta");
        if (waiting !== mine) return;
        if (reply.status === 200) {
          draw(reply.text);
          const last = panel().querySelector(".assistant-turn:last-child .assistant-answer");
          say(`${panel().querySelector("[role=status]").dataset.ready} ${last?.textContent.trim() ?? ""}`);
        } else if (reply.status !== 202) {
          refuse(reply.text);
          break;
        }
        failed = 0;
      } catch {
        failed += 1;
        if (failed === 3) {
          refuse(panel()?.querySelector("form").dataset.lost ?? "");
          break;
        }
      }
      if (isWaiting() && Date.now() - started < 2000) {
        await new Promise(resolve => setTimeout(resolve, 2000));
      }
    }
    if (waiting === mine) waiting = null;
    busy(false);
  };

  const ask = async () => {
    const field = input();
    const form = field?.form;
    if (!form || waiting || isWaiting()) return;
    const question = field.value;
    refuse("");
    busy(true);
    const mine = waiting = {};
    try {
      const reply = await request(ADDRESS, {
        method: "POST", body: new URLSearchParams({ pergunta: question }),
      });
      if (reply.status === 202) {
        // What was typed while the question went stays.
        if (field.value === question) field.value = "";
        draw(reply.text);
      } else {
        refuse(reply.text || form.dataset.lost);
      }
    } catch {
      refuse(form.dataset.lost);
    }
    if (waiting === mine) waiting = null;
    busy(false);
    remember();
    follow();
  };

  const fill = html => {
    panel().innerHTML = html;
    const log = panel().querySelector(".assistant-log");
    log.scrollTop = log.scrollHeight;
  };

  const startAgain = async () => {
    if (waiting || isWaiting()) return;
    refuse("");
    const reply = await request(ADDRESS + "/nova", { method: "POST" }).catch(() => null);
    if (!reply?.ok) {
      refuse(reply?.text || panel().querySelector("form").dataset.lost);
      return;
    }
    const draft = input().value;
    fill(reply.text);
    input().value = draft;
    input().focus();
  };

  const expanded = on => button()?.setAttribute("aria-expanded", String(on));

  const close = () => {
    if (!panel() || panel().hidden) return;
    const inside = panel().contains(document.activeElement);
    panel().hidden = true;
    document.documentElement.classList.remove("with-assistant");
    expanded(false);
    remember();
    if (inside) (origin?.isConnected ? origin : button())?.focus();
    origin = null;
  };

  // With `quiet` the page opened it again by itself, so the focus stays in the page.
  const open = async (quiet, draft = "") => {
    let aside = panel();
    if (!quiet) origin = document.activeElement;
    if (!aside) {
      aside = document.createElement("aside");
      aside.id = "assistant";
      aside.className = "assistant";
      aside.setAttribute("aria-labelledby", "assistant-title");
      aside.hidden = true;
      document.body.append(aside);
    }
    if (!aside.childElementCount) {
      const reply = await request(ADDRESS).catch(() => null);
      if (!reply?.ok) {
        aside.remove();
        // Whatever keeps the conversation from opening, the local help still explains
        // the screen.
        if (!quiet) document.dispatchEvent(new CustomEvent("elzevir:help"));
        return;
      }
      fill(reply.text);
      input().value = draft;
    }
    aside.hidden = false;
    document.documentElement.classList.add("with-assistant");
    expanded(true);
    remember();
    if (!quiet) input().focus();
    follow();
  };

  document.addEventListener("click", event => {
    if (!(event.target instanceof Element)) return;
    const bar = event.target.closest('.ai-btn[aria-controls="assistant"]');
    if (bar) {
      const shown = panel() && !panel().hidden;
      if (!shown) open(false);
      // From the page the key reaches the field first; from the panel it closes it.
      else if (panel().contains(document.activeElement) || document.activeElement === bar) close();
      else {
        origin = document.activeElement;
        input().focus();
      }
      return;
    }
    if (!panel()?.contains(event.target)) return;
    const action = event.target.closest("[data-assistant]")?.dataset.assistant;
    if (action === "close") close();
    if (action === "new") startAgain();
    const example = event.target.closest("[data-example]");
    if (example) {
      input().value = example.textContent;
      input().focus();
      remember();
    }
  });
  document.addEventListener("submit", event => {
    if (!event.target.matches?.(".assistant-form")) return;
    event.preventDefault();
    ask();
  });
  document.addEventListener("input", event => {
    if (event.target === input()) remember();
  });
  document.addEventListener("keydown", event => {
    if (!panel()?.contains(event.target)) return;
    if (event.key === "Escape" && !event.isComposing) {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === "Enter" && event.target === input() && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      input().form.requestSubmit();
    }
  }, true);

  // The header is another one after a visit without a full page.
  const restore = () => {
    if (!button()) {
      if (panel()) {
        panel().remove();
        document.documentElement.classList.remove("with-assistant");
      }
      return;
    }
    if (panel() && !panel().hidden) return expanded(true);
    const kept = remembered();
    if (kept) open(true, kept.draft);
    else if (!panel()) remember();
  };
  document.addEventListener("elzevir:navigate", restore);
  document.addEventListener("htmx:afterSettle", event => {
    if (event.target.id === "staff-bar") restore();
  });
  restore();
})();
