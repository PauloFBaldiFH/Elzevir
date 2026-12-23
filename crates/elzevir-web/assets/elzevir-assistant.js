// SPDX-License-Identifier: GPL-3.0-or-later
// The assistant's panel beside the staff screens (docs/specs/interface/assistant.md,
// section 3). The server draws the conversation; this script opens the panel, sends the
// question and shows what comes back. Of what is on the screen it reads only which record
// is open and its title, or which screen of the registry this is. Only the record's number,
// or the screen's route without what is open in it, goes with the question. Of a patron,
// chosen here or whose record is open, only the number goes, and only to this server.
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
  // The patron chosen by the search of the panel, on this page only.
  let picked = null;
  // The patron of the open record that the person took off the question.
  let leftPatron = "";
  // A question that lost its field when no key answered any more.
  let unsent = "";

  const panel = () => document.getElementById("assistant");
  const button = () => document.querySelector('.ai-btn[aria-controls="assistant"]');
  const token = () =>
    document.querySelector('#staff-bar form[action="/equipe/logout"] input[name="csrf"]')?.value;
  const input = () => panel()?.querySelector("textarea");
  // Without a key there is no question to write, and the link to register one comes first.
  const enter = () => (input() ?? panel()?.querySelector(".assistant-no-key a"))?.focus();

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
  // The conversation has only the place of each card about a patron (section 5.6, item 7).
  const cards = () => {
    for (const place of panel()?.querySelectorAll("[data-patron-card], [data-proposal-card]") ?? []) {
      const { patronCard, proposalCard } = place.dataset;
      place.removeAttribute("data-patron-card");
      place.removeAttribute("data-proposal-card");
      request(ADDRESS + (patronCard ? `/leitor/${patronCard}` : `/proposta/${proposalCard}`)).then(reply => {
        if (reply.ok) place.innerHTML = reply.text;
        else place.querySelector("p").textContent = reply.text;
      }).catch(() => {
        place.querySelector("p").textContent = panel()?.querySelector(".assistant-form")?.dataset.lost ?? "";
      });
    }
  };
  const draw = html => {
    const log = panel()?.querySelector(".assistant-log");
    if (!log) return;
    log.innerHTML = html;
    cards();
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
  const openPatron = () => {
    const record = document.querySelector("main article.patron-record[data-patron]");
    const name = record?.querySelector("#patron-name")?.textContent.trim();
    if (!name || record.dataset.patron === leftPatron) return null;
    return { id: record.dataset.patron, name };
  };
  const patronTag = () => {
    const line = panel()?.querySelector(".assistant-chosen");
    if (!line) return;
    const patron = picked ?? openPatron();
    line.hidden = !patron;
    line.dataset.value = patron?.id ?? "";
    line.querySelector("span").textContent = line.dataset.label;
    line.querySelector("bdi").textContent = patron?.name ?? "";
  };
  const tag = () => {
    patronTag();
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
          refuse(panel()?.querySelector(".assistant-form").dataset.lost ?? "");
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
    const body = new URLSearchParams({ pergunta: question, destino: form.elements.destino.value });
    const { field: kind, value } = panel().querySelector(".assistant-open").dataset;
    if (kind) body.set(kind, value);
    const patron = panel().querySelector(".assistant-chosen")?.dataset.value;
    if (patron) body.set("leitor", patron);
    try {
      const reply = await request(ADDRESS, { method: "POST", body });
      if (reply.status === 202) {
        // What was typed while the question went stays.
        if (field.value === question) field.value = "";
        draw(reply.text);
      } else if (reply.status === 412) {
        // Another key or provider answers now. The panel says which, before anything goes.
        const now = await request(ADDRESS);
        if (now.ok) fill(now.text);
        if (input()) input().value = question;
        else unsent = question;
        enter();
        refuse(reply.text);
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

  // Only a press of one of the two buttons of a proposal comes here (section 7).
  const settle = async (button, end) => {
    const place = button.closest(".assistant-patron");
    const buttons = place.querySelectorAll("[data-proposal]");
    if (button.getAttribute("aria-disabled") === "true") return;
    refuse("");
    for (const one of buttons) one.setAttribute("aria-disabled", "true");
    const address = `${ADDRESS}/proposta/${button.dataset.proposal}${end}`;
    const reply = await request(address, { method: "POST" }).catch(() => null);
    if (!place.isConnected) return;
    if (reply?.ok) {
      const inside = place.contains(document.activeElement);
      place.innerHTML = reply.text;
      const outcome = place.querySelector(".assistant-outcome");
      say(outcome?.textContent.trim() ?? "");
      if (inside) outcome?.focus();
      return;
    }
    // Pressed again, the server does it once or says what the first press did.
    for (const one of buttons) one.removeAttribute("aria-disabled");
    refuse(reply?.text || panel().querySelector(".assistant-form").dataset.lost);
  };

  // The answer ends on the server, and `follow` shows it like any other end.
  const stop = async () => {
    input().focus();
    const reply = await request(ADDRESS + "/parar", { method: "POST" }).catch(() => null);
    if (!reply?.ok) refuse(reply?.text || panel().querySelector(".assistant-form").dataset.lost);
  };

  const fill = html => {
    panel().innerHTML = html;
    tag();
    cards();
    const log = panel().querySelector(".assistant-log");
    if (log) log.scrollTop = log.scrollHeight;
  };

  const startAgain = async () => {
    if (waiting || isWaiting()) return;
    refuse("");
    const reply = await request(ADDRESS + "/nova", { method: "POST" }).catch(() => null);
    if (!reply?.ok) {
      refuse(reply?.text || panel().querySelector(".assistant-form").dataset.lost);
      return;
    }
    const draft = input().value;
    fill(reply.text);
    if (input()) input().value = draft;
    enter();
  };

  // The search of patrons, which the server answers without the model.
  const picker = () => panel()?.querySelector("#assistant-patrons");
  const showPicker = on => {
    const form = picker();
    if (!form) return;
    form.hidden = !on;
    panel().querySelector('[data-assistant="patrons"]').setAttribute("aria-expanded", String(on));
    form.reset();
    form.querySelector(".assistant-found").textContent = "";
    if (on) form.elements.busca.focus();
  };
  const pick = button => {
    picked = { id: button.dataset.patron, name: button.querySelector("bdi").textContent.trim() };
    showPicker(false);
    tag();
    input().focus();
  };
  const findPatron = async () => {
    const form = picker();
    const found = form.querySelector(".assistant-found");
    const text = form.elements.busca.value;
    const body = new URLSearchParams({ busca: text });
    const reply = await request(`${ADDRESS}/leitores`, { method: "POST", body }).catch(() => null);
    // Another text was typed, or read, while this one was being looked for.
    if (form !== picker() || form.hidden || form.elements.busca.value !== text) return;
    if (!reply?.ok) {
      found.textContent = reply?.text || panel().querySelector(".assistant-form").dataset.lost;
      return;
    }
    found.innerHTML = reply.text;
    const only = found.querySelector("[data-only] button");
    if (only) pick(only);
    else form.elements.busca.select();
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
    // Without the field it said that no key answered, which may have changed.
    if (!input()) {
      const reply = await request(ADDRESS).catch(() => null);
      if (!reply?.ok) {
        aside.remove();
        // Whatever keeps the conversation from opening, the local help still explains
        // the screen.
        if (!quiet) document.dispatchEvent(new CustomEvent("elzevir:help"));
        return;
      }
      fill(reply.text);
      if (input()) {
        input().value = draft || unsent;
        unsent = "";
      }
    }
    aside.hidden = false;
    document.documentElement.classList.add("with-assistant");
    expanded(true);
    remember();
    tag();
    if (!quiet) enter();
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
        enter();
      }
      return;
    }
    if (!panel()?.contains(event.target)) return;
    const action = event.target.closest("[data-assistant]")?.dataset.assistant;
    if (action === "close") close();
    if (action === "new") startAgain();
    if (action === "stop") stop();
    if (action === "confirm") settle(event.target.closest("button"), "");
    if (action === "discard") settle(event.target.closest("button"), "/descartar");
    if (action === "leave") {
      left = panel().querySelector(".assistant-open").dataset.value;
      tag();
      input().focus();
    }
    if (action === "patrons") showPicker(picker().hidden);
    if (action === "pick") pick(event.target.closest("[data-patron]"));
    if (action === "leave-patron") {
      if (picked) picked = null;
      leftPatron = document.querySelector("main article.patron-record[data-patron]")?.dataset.patron ?? "";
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
    if (event.target.matches?.("#assistant-patrons")) {
      event.preventDefault();
      findPatron();
      return;
    }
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
      // First what is open inside the panel, then the panel.
      if (picker() && !picker().hidden && picker().contains(event.target)) {
        showPicker(false);
        panel().querySelector('[data-assistant="patrons"]').focus();
      } else close();
    } else if (event.key === "Enter" && event.target === input() && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      input().form.requestSubmit();
    }
  }, true);

  for (const event of ["click", "focusin", "keyup", "toggle"]) {
    // `toggle` does not bubble.
    document.addEventListener(event, lookAgain, true);
  }

  // Draws again the panel that is open, for whoever answers now.
  const refresh = async () => {
    if (waiting || isWaiting()) return;
    const draft = input()?.value ?? "";
    const reply = await request(ADDRESS).catch(() => null);
    if (!reply || !panel()) return;
    if (reply.ok) {
      fill(reply.text);
      if (input()) {
        input().value = draft || unsent;
        unsent = "";
      }
      expanded(true);
      remember();
      follow();
    } else {
      panel().remove();
      document.documentElement.classList.remove("with-assistant");
      expanded(false);
    }
  };

  // The header is another one after a visit without a full page.
  const restore = () => {
    if (!button()) {
      if (panel()) {
        panel().remove();
        document.documentElement.classList.remove("with-assistant");
      }
      return;
    }
    if (panel() && !panel().hidden && input() && !document.querySelector("[data-own-key-state]")) {
      lookAgain();
      return expanded(true);
    }
    // On the page of one's own key, and coming from it, whose key answers may have changed.
    if (panel() && !panel().hidden) return refresh();
    const kept = remembered();
    if (kept) open(true, kept.draft);
    else if (!panel()) remember();
  };
  document.addEventListener("elzevir:navigate", () => {
    // Whoever was chosen was for the page that is gone.
    picked = null;
    leftPatron = "";
    restore();
  });
  document.addEventListener("htmx:afterSettle", event => {
    if (event.target.id === "staff-bar") restore();
  });
  restore();
})();
