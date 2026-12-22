// SPDX-License-Identifier: GPL-3.0-or-later
// The assistant's panel beside the staff screens (docs/specs/interface/assistant.md,
// section 3). The server draws the conversation; this script opens the panel, sends the
// question and shows what comes back. Of what is on the screen it reads only which record
// is open and its title, or which screen of the registry this is. Only the record's number,
// or the screen's route without what is open in it, goes with the question.
(() => {
  "use strict";
  const ADDRESS = "/equipe/ia/assistente";
  // Only that the panel is open and a question not yet sent, for the next page of this
  // tab. The session's token says whose they are.
  const OPEN = "elzevir-assistant";
  let origin = null;
  let waiting = null;
  // The record or the screen that the person took off the question, until another one opens.
  let left = null;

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
  // The edition in focus on the catalog screen, or the first one of what is open there.
  const openRecord = () => {
    const card = document.querySelector("main .family-focus[open] .card.focused");
    const open = document.querySelectorAll("main .family-focus[open]");
    const family = card?.closest(".family-focus") ?? (open.length === 1 ? open[0] : null);
    if (!family) return null;
    const edition =
      (card?.dataset.level === "instance" && card)
      || (card?.dataset.level === "work" && family.querySelector(`.card-instance[data-parent~="${card.dataset.node}"]`))
      || family.querySelector(".card-instance");
    const title = edition?.querySelector(".title-main")?.textContent.trim();
    return title ? { field: "registro", value: edition.dataset.node.slice(1), title } : null;
  };
  const openScreen = () => {
    const { screen, screenName } = button()?.dataset ?? {};
    return screen ? { field: "tela", value: screen, title: screenName } : null;
  };
  const tag = () => {
    const line = panel()?.querySelector(".assistant-open");
    if (!line) return;
    const open = openRecord() ?? openScreen();
    if (open?.value !== left) left = null;
    line.hidden = !open || left !== null;
    line.dataset.field = line.hidden ? "" : open.field;
    line.dataset.value = line.hidden ? "" : open.value;
    const { recordLabel, screenLabel } = line.dataset;
    line.querySelector("span").textContent = open?.field === "tela" ? screenLabel : recordLabel;
    line.querySelector("bdi").textContent = line.hidden ? "" : open.title;
  };
  let looking = 0;
  const lookAgain = () => {
    if (!panel() || panel().hidden) return;
    cancelAnimationFrame(looking);
    looking = requestAnimationFrame(tag);
  };

  const isWaiting = () => Boolean(panel()?.querySelector(".assistant-turns[data-waiting]"));
  const busy = on => {
    for (const control of panel()?.querySelectorAll('.assistant-send, [data-assistant="new"]') ?? []) {
      // Still in reach of the keyboard, so the focus is not lost when it changes.
      control.setAttribute("aria-disabled", String(on));
    }
    const stop = panel()?.querySelector('[data-assistant="stop"]');
    if (!stop) return;
    const inside = document.activeElement === stop;
    stop.hidden = !on || !isWaiting();
    if (stop.hidden && inside) input().focus();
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
        const seen = panel().querySelector(".assistant-live")?.dataset.seen ?? 0;
        const reply = await request(`${ADDRESS}/resposta?visto=${seen}`);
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
        const piece = panel().querySelector(".assistant-live");
        if (reply.status === 202 && reply.text && piece) {
          piece.outerHTML = reply.text;
          // Often enough to read along.
          await new Promise(resolve => setTimeout(resolve, 250));
          continue;
        }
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
    const body = new URLSearchParams({ pergunta: question });
    const { field: kind, value } = panel().querySelector(".assistant-open").dataset;
    if (kind) body.set(kind, value);
    try {
      const reply = await request(ADDRESS, { method: "POST", body });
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

  // The answer ends on the server, and `follow` shows it like any other end.
  const stop = async () => {
    input().focus();
    const reply = await request(ADDRESS + "/parar", { method: "POST" }).catch(() => null);
    if (!reply?.ok) refuse(reply?.text || panel().querySelector("form").dataset.lost);
  };

  const fill = html => {
    panel().innerHTML = html;
    tag();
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
    tag();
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
    if (action === "stop") stop();
    if (action === "leave") {
      left = panel().querySelector(".assistant-open").dataset.value;
      tag();
      input().focus();
    }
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

  for (const event of ["click", "focusin", "keyup", "toggle"]) {
    // `toggle` does not bubble.
    document.addEventListener(event, lookAgain, true);
  }

  // The header is another one after a visit without a full page.
  const restore = () => {
    if (!button()) {
      if (panel()) {
        panel().remove();
        document.documentElement.classList.remove("with-assistant");
      }
      return;
    }
    if (panel() && !panel().hidden) {
      lookAgain();
      return expanded(true);
    }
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
