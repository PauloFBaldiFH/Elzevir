// SPDX-License-Identifier: GPL-3.0-or-later
// Keyboard for the staff header (interface §22 item 6): Alt+letter picks a search scope,
// Alt+N opens "New", Alt+K the advanced search, and "/" goes to the search box. The
// header arrives by htmx after the page loads, so every handler is delegated from the
// document.
(() => {
  "use strict";
  // Only a closed topic leaves this page. Never inspect a field or error message.
  const helpTopic = () => {
    const focused = document.activeElement;
    const panel = document.querySelector("#advanced-panel:not([hidden])");
    if (panel?.contains(focused)) return "advanced";
    if (focused?.closest(".search-row")) return "search";
    const station = document.querySelector(".photo-station:not([hidden])");
    if (station) return station.hasAttribute("data-daily-exhausted") ? "daily" : "photos";
    const grid = focused?.closest("elz-item-grid");
    if (grid) return grid.querySelector(".call-tools") ? "call-generate" : "other";
    if (panel) return "advanced";
    const desk = document.querySelector("main .deposit-desk");
    if (desk) {
      if (desk.querySelector(".desk-add:focus-within")) return "deposit-file";
      if (desk.querySelector(".desk-file:focus-within")) return "deposit-version";
      if (desk.querySelector(".desk-collections:focus-within")) return "deposit-collection";
      return "deposit";
    }
    if (document.querySelector("main #guided-report")) return "report-request";
    const editor = document.querySelector('main #report-editor[data-source-version="101"]');
    if (editor) {
      if (editor.contains(focused)) return "report-editor";
      return document.querySelector("main #circulation-explanation") ? "report-preview" : "report-editor";
    }
    if (location.pathname === "/equipe/admin/ia") return "settings";
    if (focused?.closest("#author-table, #table-preview")) return "call-tables";
    if (focused?.closest("#call-profiles")) return "call-profiles";
    if (location.pathname.startsWith("/equipe/acervo/exemplares/numeros")) return "call-batch";
    if (/^\/equipe\/acervo\/exemplares\/(lote\/)?conferencia$/.test(location.pathname)) return "call-check";
    if (location.pathname === "/equipe/etiquetas/trocar") return "call-labels";
    if (["/equipe", "/equipe/acervo"].includes(location.pathname)) return "search";
    return "other";
  };
  const showCandidates = (form, status, input, { candidates, question }) => {
    if (!candidates.length) {
      status.textContent = form.dataset.empty;
      return;
    }
    const list = document.createElement("ul");
    for (const match of candidates) {
      if (!/^\/record\/[0-9]+$/.test(match.href)) throw new Error();
      const item = document.createElement("li");
      const record = document.createElement("a");
      record.href = match.href;
      record.target = "_blank";
      record.rel = "noopener noreferrer";
      record.dataset.noPrefetch = "";
      const label = document.createElement("bdi");
      label.textContent = match.title;
      record.append(label);
      item.append(record);
      if (match.contributor) {
        const name = document.createElement("bdi");
        name.textContent = match.contributor;
        item.append(" · ", name);
      }
      const evidence = document.createElement("small");
      evidence.textContent = match.evidence.map(([field, word]) => field + " · " + word).join(" / ");
      item.append(document.createElement("br"), evidence);
      const { word, label: caption } = match.refinement || {};
      if (candidates.length > 1 && typeof caption === "string" && typeof word === "string"
          && /^\p{Alphabetic}[\p{Alphabetic}\p{Mark}]*$/u.test(word)) {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "tool-btn";
        button.textContent = caption;
        button.addEventListener("click", () => {
          if (!button.isConnected) return;
          const end = input.value.length;
          input.setRangeText(" " + word, end, end, "end");
          input.dispatchEvent(new Event("input", { bubbles: true }));
          input.focus();
        });
        item.append(document.createElement("br"), button);
      }
      list.append(item);
    }
    status.replaceChildren(form.dataset.results, list, question || "");
  };
  const offerSearch = (dialog, csrf, signal, deny, waiting) => {
    const template = document.getElementById("guided-search");
    if (!template) return;
    const form = template.content.querySelector("form").cloneNode(true);
    const input = form.querySelector("textarea");
    const status = form.querySelector("[role=status]");
    const link = form.querySelector("a");
    const clues = form.querySelector("input[type=checkbox]");
    const submit = form.querySelector("button");
    const original = submit.textContent;
    const stop = document.createElement("button");
    stop.type = "button";
    stop.className = "tool-btn";
    stop.textContent = waiting.stop;
    let preview;
    const finish = () => {
      preview = null;
      submit.disabled = false;
      submit.removeAttribute("aria-busy");
      if (document.activeElement === stop) input.focus();
      stop.remove();
    };
    const clear = () => {
      preview?.abort();
      finish();
      status.replaceChildren();
      link.hidden = true;
      link.removeAttribute("href");
    };
    stop.addEventListener("click", () => {
      clear();
      status.textContent = waiting.stopped;
      input.focus();
    });
    signal.addEventListener("abort", () => {
      clear();
      input.value = "";
      form.remove();
    }, { once: true });
    clues.addEventListener("change", () => {
      clear();
      form.querySelector("#guided-example").hidden = clues.checked;
      form.querySelector("#guided-privacy").hidden = clues.checked;
      form.querySelector("#guided-hint").hidden = !clues.checked;
      input.setAttribute("aria-describedby", clues.checked ? "guided-hint" : "guided-example guided-privacy");
      submit.textContent = clues.checked ? submit.dataset.find : original;
    });
    input.addEventListener("input", clear);
    input.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.isComposing) {
        event.preventDefault();
        form.requestSubmit();
      }
    });
    form.addEventListener("submit", async event => {
      event.preventDefault();
      if (preview || signal.aborted) return;
      clear();
      // A maxlength attribute would silently truncate pasted conditions.
      const text = input.value;
      if (document.activeElement === submit) input.focus();
      if (text.length > 1024 || [...text].length > (clues.checked ? 256 : 512)) {
        status.textContent = clues.checked ? form.dataset.invalid : form.dataset.unsupported;
        return;
      }
      const request = new AbortController();
      preview = request;
      submit.disabled = true;
      submit.setAttribute("aria-busy", "true");
      submit.after(stop);
      status.textContent = clues.checked ? waiting.clues : waiting.filters;
      try {
        const response = await fetch(clues.checked ? "/equipe/ia/pistas" : form.action, {
          method: "POST", body: text, headers: { "x-elzevir-csrf": csrf },
          mode: "same-origin", cache: "no-store", redirect: "error",
          referrerPolicy: "no-referrer", signal: request.signal,
        });
        if (request.signal.aborted) return;
        if (response.status === 401 || response.status === 403) return deny();
        if (response.status === 422) {
          if (!clues.checked) {
            status.textContent = form.dataset.unsupported;
            return;
          }
          const { message } = await response.json();
          if (request.signal.aborted) return;
          if (typeof message !== "string" || !message) throw new Error();
          status.textContent = message;
          return;
        }
        if (response.status === 503 && clues.checked) {
          status.textContent = form.dataset.unavailable;
          return;
        }
        if (!response.ok) throw new Error();
        const result = await response.json();
        if (request.signal.aborted) return;
        if (clues.checked) return showCandidates(form, status, input, result);
        if (typeof result.href !== "string" || !result.href.startsWith("/search?")) throw new Error();
        const list = document.createElement("ul");
        for (const [field, value] of result.filters) {
          const item = document.createElement("li");
          const term = document.createElement("bdi");
          term.textContent = value;
          item.append(field, " · ", term);
          list.append(item);
        }
        status.replaceChildren(list);
        link.href = result.href;
        link.hidden = false;
      } catch {
        if (!request.signal.aborted) status.textContent = dialog.dataset.failed;
      } finally {
        // An aborted request can settle after the next one has started.
        if (preview === request) finish();
      }
    });
    dialog.append(form);
  };
  let pending;
  const clearHelp = dialog => {
    pending?.abort();
    pending = null;
    dialog.querySelector("[role=status]").textContent = "";
    const link = dialog.querySelector("a");
    link.hidden = true;
    link.textContent = "";
    link.removeAttribute("href");
  };
  const closeHelp = () => {
    const dialog = document.getElementById("staff-help");
    if (!dialog) return;
    clearHelp(dialog);
    dialog.close();
  };
  window.addEventListener("pagehide", closeHelp);
  document.addEventListener("elzevir:navigate", closeHelp);
  const openHelp = async () => {
    const dialog = document.getElementById("staff-help");
    const csrf = document.querySelector('#staff-bar form[action="/equipe/logout"] input[name="csrf"]');
    if (!dialog || !csrf || document.querySelector("dialog[open]")) return;
    const topic = helpTopic();
    const status = dialog.querySelector("[role=status]");
    const link = dialog.querySelector("a");
    clearHelp(dialog);
    const request = new AbortController();
    pending = request;
    // A native close event can arrive after the operator has already reopened help.
    dialog.onclose = () => { if (!dialog.open) clearHelp(dialog); };
    const deny = () => {
      if (request.signal.aborted || !dialog.open) return;
      clearHelp(dialog);
      status.textContent = dialog.dataset.failed;
      dialog.querySelector(".card-dialog-head button").focus();
    };
    status.textContent = dialog.dataset.loading;
    // Keep document shortcuts (including new record) out of this modal.
    dialog.onkeydown = event => event.stopPropagation();
    dialog.showModal();
    try {
      const response = await fetch("/equipe/ia/ajuda/" + topic, {
        headers: { "x-elzevir-csrf": csrf.value }, signal: request.signal,
        mode: "same-origin", cache: "no-store", redirect: "error", referrerPolicy: "no-referrer",
      });
      if (!response.ok) throw new Error();
      const result = await response.json();
      if (request.signal.aborted || !dialog.open || !dialog.isConnected) return;
      const href = result.href;
      if (typeof href !== "string" || !(href === "/equipe" || href.startsWith("/equipe/")) ||
          !/^\/equipe(?:\/|$)/.test(new URL(href, location.origin).pathname)) throw new Error();
      status.textContent = result.text;
      link.textContent = result.label + " · " + dialog.dataset.tab;
      link.href = href;
      link.hidden = false;
      if (topic === "search" || topic === "advanced") {
        offerSearch(dialog, csrf.value, request.signal, deny, result.waiting);
      }
    } catch {
      deny();
    }
  };
  // The assistant falls back on this help when its conversation cannot open.
  document.addEventListener("elzevir:help", openHelp);
  const query = () => document.getElementById("bar-query");
  const typing = (element) =>
    element instanceof HTMLElement &&
    (element.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(element.tagName));
  // The chip inside the search box names the chosen scope, in its tone, as in the draft.
  const showHint = (radio) => {
    const box = query();
    if (box && radio.dataset.hint) box.placeholder = radio.dataset.hint;
    const label = document.getElementById("bar-scope-label");
    if (!label) return;
    label.className = `active-scope tone-${radio.dataset.tone}`;
    label.querySelector("use")?.setAttribute("href", `/static/elzevir-icons.svg#${radio.dataset.icon}`);
    const name = label.querySelector("span");
    if (name) name.textContent = radio.dataset.label;
  };
  // The advanced search button belongs to the Catalog scope (advanced-search.md, item 13)
  // and to the Repository scope, the same listing (deposit.md, stage 5, item 15).
  const showFilter = (radio) => {
    const catalog = radio.value === "acervo" || radio.value === "repositorios";
    document.querySelector(".search-filter[data-advanced]")?.toggleAttribute("hidden", !catalog);
  };
  // On the catalog screen the button and Alt+K open and close the panel below the bar;
  // elsewhere they lead to the catalog with the panel open.
  const toggleAdvanced = () => {
    const panel = document.getElementById("advanced-panel");
    if (!panel) {
      window.location.assign("/equipe/acervo?advanced=1");
      return;
    }
    panel.hidden = !panel.hidden;
    if (panel.hidden) query()?.focus();
    else panel.querySelector("input[type=search]")?.focus();
  };
  document.addEventListener("change", (event) => {
    const radio = event.target;
    if (radio instanceof HTMLInputElement && radio.name === "escopo") {
      showHint(radio);
      showFilter(radio);
      query()?.focus();
    }
  });
  // A click outside an open menu closes it.
  document.addEventListener("click", (event) => {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest('button[aria-controls="staff-help"]')) openHelp();
    if (event.target.closest("#staff-help .card-dialog-head button")) closeHelp();
    if (event.target.closest("button[data-keys]")) {
      for (const menu of document.querySelectorAll("details.menu[open]")) menu.open = false;
      document.getElementById("staff-keys")?.showModal();
      return;
    }
    const filter = event.target.closest(".search-filter[data-advanced]");
    if (filter && document.getElementById("advanced-panel")) {
      event.preventDefault();
      toggleAdvanced();
      return;
    }
    for (const menu of document.querySelectorAll("details.menu[open]")) {
      if (!(event.target instanceof Node) || !menu.contains(event.target)) menu.open = false;
    }
  });
  document.addEventListener("keydown", (event) => {
    if (document.querySelector("#staff-help[open]")) return;
    if (event.altKey && !event.ctrlKey && !event.metaKey && event.code.startsWith("Key")) {
      // The physical key, so Alt still works where it types accented letters (macOS).
      const letter = event.code.slice(3).toLowerCase();
      if (letter === "i" && document.getElementById("staff-help")) {
        event.preventDefault();
        // The AI button opens the conversation for whoever may use it.
        const talk = document.querySelector('.ai-btn[aria-controls="assistant"]');
        if (talk) talk.click();
        else openHelp();
        return;
      }
      if (letter === "k") {
        event.preventDefault();
        toggleAdvanced();
        return;
      }
      const menu = document.querySelector(".bar-new");
      if (letter === "n" && menu) {
        event.preventDefault();
        menu.open = !menu.open;
        if (menu.open) menu.querySelector("a")?.focus();
        return;
      }
      // A screen with a letter of its own: Lists, or one the account pinned to its menu
      // (personal-navigation.md, item 3).
      const tool = document.querySelector(`.top-tools a[data-shortcut="${letter}"], .drawer-pins a[data-shortcut="${letter}"]`);
      if (tool instanceof HTMLAnchorElement) {
        event.preventDefault();
        tool.click();
        return;
      }
      const radio = document.querySelector(`.scope-actions input[data-shortcut="${letter}"]:not(:disabled)`);
      if (radio instanceof HTMLInputElement) {
        event.preventDefault();
        const other = !radio.checked;
        radio.checked = true;
        // Choosing by key is choosing: what listens for a change of scope hears it.
        if (other) radio.dispatchEvent(new Event("change", { bubbles: true }));
        showHint(radio);
        showFilter(radio);
        query()?.focus();
      }
      return;
    }
    // ? opens the keyboard help, drawn from the registry (interface §22 item 6).
    if (event.key === "?" && !event.ctrlKey && !event.metaKey && !typing(event.target)) {
      const keys = document.getElementById("staff-keys");
      if (keys instanceof HTMLDialogElement && !document.querySelector("dialog[open]")) {
        event.preventDefault();
        keys.showModal();
      }
      return;
    }
    if (event.key === "/" && !typing(event.target) && query()) {
      event.preventDefault();
      query().focus();
      return;
    }
    // Esc closes the panel and keeps what it holds (advanced-search.md, item 16).
    const panel = document.getElementById("advanced-panel");
    if (event.key === "Escape" && panel && !panel.hidden && event.target instanceof Node && panel.contains(event.target)) {
      event.preventDefault();
      panel.hidden = true;
      query()?.focus();
      return;
    }
    const open = document.querySelector("details.menu[open]");
    if (event.key === "Escape" && open) {
      event.preventDefault();
      open.open = false;
      open.querySelector("summary")?.focus();
    }
  });
})();

// The codes of a pasted text of several lines, one per line; null for one code or none
// (docs/specs/catalog/barcode-scan.md, item 21).
window.elzevirPastedList = (event) => {
  const codes = (event.clipboardData?.getData("text/plain") ?? "")
    .split(/[\r\n]+/)
    .map((code) => code.trim())
    .filter(Boolean);
  return codes.length > 1 ? codes : null;
};

// The slip of a hold the check-in set aside by itself goes to the printer at once when the
// library chose so (docs/specs/circulation/holds.md, item 50a). The slip is printed from a
// frame without scripts, one at a time and once for each reading, so a page loaded again
// prints nothing; its link stays, to print it by hand. The receipt of a payment goes the same
// way (docs/specs/circulation/receipts.md, item 13): it is a PDF, which the browser shows and
// prints with its own viewer, and whose printing it does not say when it ended.
const printSlips = (() => {
  "use strict";
  const waiting = [];
  let printing = false;
  const next = () => {
    const slip = waiting.shift();
    printing = Boolean(slip);
    if (!slip) return;
    const { href, pdf } = slip;
    const frame = document.createElement("iframe");
    frame.className = "visually-hidden";
    frame.tabIndex = -1;
    frame.setAttribute("aria-hidden", "true");
    // The viewer of PDFs does not run in a sandbox.
    if (!pdf) frame.setAttribute("sandbox", "allow-same-origin allow-modals");
    let over = false;
    const done = () => {
      if (over) return;
      over = true;
      frame.remove();
      next();
    };
    frame.addEventListener("error", done, { once: true });
    frame.addEventListener("load", () => {
      const shown = frame.contentWindow;
      if (pdf) {
        if (over || frame.contentDocument?.contentType === "text/html") return done();
        over = true;
        try {
          shown.print();
        } catch {
          // A browser that keeps its viewer apart from the page: the receipt opens in a tab,
          // when the browser lets it, to be printed by hand.
          frame.remove();
          window.open(href, "_blank");
        }
        return next();
      }
      // A session that ended or a hold picked up meanwhile answers with another page.
      if (!frame.contentDocument?.querySelector(".hold-slip-item, .sale-receipt")) return done();
      shown.addEventListener("afterprint", done, { once: true });
      shown.print();
    }, { once: true });
    frame.src = href;
    document.body.append(frame);
    // A browser told to save every PDF shows nothing here, and what comes next must not wait.
    if (pdf) setTimeout(done, 10000);
  };
  return (within) => {
    for (const link of within.querySelectorAll("a[data-print-slip]")) {
      const href = link.getAttribute("href");
      const key = `elzevir-slip ${href} ${link.dataset.printSlip}`;
      if (sessionStorage.getItem(key)) continue;
      sessionStorage.setItem(key, "1");
      waiting.push({ href, pdf: "printPdf" in link.dataset });
    }
    if (!printing) next();
  };
})();
printSlips(document);

// The header operates in place (interface §22 item 2; barcode-scan.md, item 20): in an
// operation scope each reading is sent on its own, in the order read, and its answer is
// one line of the result strip under the bar. The field is emptied the moment a reading
// leaves, so the next one can arrive at once; nothing is lost, joined or sent twice.
// Without this script the same form is answered with the desk.
(() => {
  "use strict";
  const strip = () => document.getElementById("bar-strip");
  const pending = [];
  let sending = false;
  // What stands between the codes of a pasted list in the one-line field.
  const BETWEEN = " · ";

  const inOperation = (form) =>
    Boolean(form.querySelector('input[name="escopo"]:checked')?.closest(".scope-btn.operation"));

  const count = () => {
    const box = strip();
    const label = box?.querySelector(".strip-count > span");
    if (!box || !label) return;
    const lines = [...box.querySelectorAll(".strip-lines > li")];
    const refused = lines.filter((line) => line.dataset.outcome === "refused").length;
    label.textContent = (box.dataset.count ?? "")
      .replace("{done}", String(lines.length - refused))
      .replace("{refused}", String(refused));
  };
  const clear = () => {
    const box = strip();
    if (!box) return false;
    const shown = !box.hidden;
    box.hidden = true;
    box.querySelector(".strip-lines")?.replaceChildren();
    count();
    return shown;
  };
  // The newest reading is on top; the codes of one list keep the list's order.
  const show = (line, list) => {
    const box = strip();
    if (list?.last?.isConnected) list.last.after(line);
    else box?.querySelector(".strip-lines")?.prepend(line);
    if (list) list.last = line;
    if (box) box.hidden = false;
    count();
    printSlips(line);
  };
  const refusal = (text) => {
    const line = document.createElement("li");
    line.className = "strip-line strip-refused";
    line.dataset.outcome = "refused";
    line.textContent = text;
    return line;
  };
  const failed = (code) => refusal((strip()?.dataset.failed ?? "").replace("{code}", code));

  const send = async (action) => {
    if (sending) return;
    sending = true;
    while (pending.length > 0) {
      const { body, code, list } = pending.shift();
      try {
        const response = await fetch(action, {
          method: "POST",
          body,
          credentials: "same-origin",
          headers: { "HX-Request": "true" },
        });
        const elsewhere = response.headers.get("HX-Redirect");
        if (elsewhere) {
          pending.length = 0;
          window.location.assign(elsewhere);
          return;
        }
        const holder = document.createElement("template");
        holder.innerHTML = (await response.text()).trim();
        const line = holder.content.firstElementChild;
        show(line?.matches("li.strip-line") ? line : failed(code), list);
      } catch {
        show(failed(code), list);
      }
    }
    sending = false;
  };

  document.addEventListener("submit", (event) => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement) || !form.matches("form.search-row")) return;
    const input = form.querySelector("#bar-query");
    if (!(input instanceof HTMLInputElement) || !inOperation(form)) return;
    const codes = input.value
      .split(BETWEEN)
      .map((code) => code.trim())
      .filter(Boolean);
    // An empty field opens the desk, as without the script.
    if (codes.length === 0) return;
    event.preventDefault();
    const { over = "", limit = "0" } = strip()?.dataset ?? {};
    if (codes.length > Number(limit)) {
      show(refusal(over.replace("{count}", String(codes.length))));
      return;
    }
    const list = codes.length > 1 ? { last: null } : null;
    for (const code of codes) {
      const body = new URLSearchParams(new FormData(form));
      body.set(input.name, code);
      pending.push({ body, code, list });
    }
    input.value = "";
    input.focus();
    send(form.action);
  });
  // A list pasted into the field (barcode-scan.md, item 27): the browser would join its
  // lines into one code. It waits in the field for Enter.
  document.addEventListener("paste", (event) => {
    const input = event.target;
    if (!(input instanceof HTMLInputElement) || input.id !== "bar-query") return;
    if (!input.form || !inOperation(input.form)) return;
    const codes = window.elzevirPastedList(event);
    if (!codes) return;
    event.preventDefault();
    // The length limit is for one code; past it the browser would refuse the submit.
    input.removeAttribute("maxlength");
    input.value = [input.value.trim(), ...codes].filter(Boolean).join(BETWEEN);
  });
  // Codes of a list still waiting would be lost with the page.
  window.addEventListener("beforeunload", (event) => {
    if (pending.some((reading) => reading.list)) event.preventDefault();
  });
  // Another scope starts another sequence.
  document.addEventListener("change", (event) => {
    if (event.target instanceof HTMLInputElement && event.target.name === "escopo") clear();
  });
  // Esc with the field empty clears the strip before anything else Esc does on the screen.
  window.addEventListener(
    "keydown",
    (event) => {
      const input = event.target;
      if (event.key !== "Escape" || !(input instanceof HTMLInputElement) || input.id !== "bar-query") return;
      if (input.value === "" && clear()) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    },
    true,
  );
})();

// The return date of a check-in (check-in.md, items 22 to 27). The radio buttons hold the
// mode and the styles draw its band; this adds F6, keeps the desk's control and the
// header's saying the same, and goes back to now when the operator leaves the scope or
// comes back to a page the browser kept.
(() => {
  "use strict";
  const controls = () => [...document.querySelectorAll("fieldset[data-return-when]")];
  const names = ["devolvido", "devolvido_data", "devolvido_hora"];
  const inBar = (control) => Boolean(control.closest("#staff-bar"));
  const modes = (control) => [...control.querySelectorAll('input[name="devolvido"]')];
  const field = (control, name) => control.querySelector(`input[name="${name}"]`);

  /** Copies what `from` says to every other control. */
  const share = (from) => {
    const mode = modes(from).find((radio) => radio.checked)?.value;
    for (const control of controls()) {
      if (control === from) continue;
      for (const radio of modes(control)) radio.checked = radio.value === mode;
      for (const name of names.slice(1)) field(control, name).value = field(from, name).value;
    }
  };
  const toNow = () => {
    for (const control of controls()) {
      for (const radio of modes(control)) radio.checked = radio.value === "agora";
      for (const name of names.slice(1)) field(control, name).value = "";
    }
  };
  /** The barcode field of the form the control is in. */
  const scanField = (control) => control.closest("form")?.querySelector("#bar-query, [data-scan]");
  /** After a mode is chosen: a date is typed next, or a barcode read. */
  const goOn = (control) => {
    const given = modes(control).find((radio) => radio.checked)?.value === "data";
    (given ? field(control, "devolvido_data") : scanField(control))?.focus();
  };
  const barInScope = () =>
    Boolean(document.querySelector('#staff-bar input[name="escopo"][value="devolucao"]:checked'));
  /** The control F6 works on: the one of the form in use, else the screen's own. */
  const current = () => {
    const usable = controls().filter((control) => !inBar(control) || barInScope());
    const form = document.activeElement?.closest("form");
    return usable.find((control) => control.closest("form") === form) ?? usable.find((control) => !inBar(control)) ?? usable[0];
  };

  document.addEventListener("change", (event) => {
    const input = event.target;
    if (!(input instanceof HTMLInputElement)) return;
    if (input.name === "escopo") toNow();
    const control = input.closest("fieldset[data-return-when]");
    if (control) share(control);
  });
  // A click chooses and goes on; the arrows move between the modes and stay.
  document.addEventListener("click", (event) => {
    const radio = event.target;
    if (!(radio instanceof HTMLInputElement) || radio.name !== "devolvido" || event.detail === 0) return;
    goOn(radio.closest("fieldset[data-return-when]"));
  });
  document.addEventListener("keydown", (event) => {
    if (event.altKey || event.ctrlKey || event.metaKey || document.querySelector("dialog[open]")) return;
    const within = event.target instanceof Element && event.target.closest("fieldset[data-return-when]");
    if (event.key === "Enter" && within) {
      // Enter here ends the choice; it never sends a form without a code.
      event.preventDefault();
      scanField(within)?.focus();
      return;
    }
    if (event.key !== "F6") return;
    const control = current();
    if (!control) return;
    event.preventDefault();
    const offered = modes(control).filter((radio) => !radio.disabled);
    const at = offered.findIndex((radio) => radio.checked);
    const next = offered[(at + (event.shiftKey ? offered.length - 1 : 1)) % offered.length];
    if (!next) return;
    next.checked = true;
    share(control);
    goOn(control);
  });
  window.addEventListener("pageshow", (event) => {
    if (event.persisted) toNow();
  });

  // The strip's line for a reading refused because the mode ended at midnight brings the
  // control of the new day.
  new MutationObserver((changes) => {
    for (const change of changes) {
      for (const node of change.addedNodes) {
        const fresh = node instanceof Element && node.querySelector("template[data-return-ended]");
        if (!fresh) continue;
        for (const control of controls()) control.replaceWith(fresh.content.cloneNode(true));
        fresh.remove();
      }
    }
  }).observe(document.documentElement, { childList: true, subtree: true });
})();

// Zoom, cords and the crossing of the wall (interface §24). The zoom is only an attribute
// on the page; the cookie lets the server send the next page already in the chosen zoom.
(() => {
  "use strict";
  const SVG = "http://www.w3.org/2000/svg";
  const CROSS = "elzevir-cross";
  const ARRIVED = "elzevir-arrived";
  const reduced = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const root = () => document.querySelector("[data-zoom-screen]");
  let firstDraw = true;

  const drawCords = () => {
    const wall = document.querySelector(".wall");
    const svg = wall?.querySelector(".wall-cords");
    const target = wall?.querySelector(".patron-port");
    if (!wall || !svg) return;
    svg.replaceChildren();
    if (!target || getComputedStyle(svg).display === "none") return;
    const box = wall.getBoundingClientRect();
    const centre = (element) => {
      const r = element.getBoundingClientRect();
      return [r.left + r.width / 2 - box.left, r.top + r.height / 2 - box.top];
    };
    const [tx, ty] = centre(target);
    // Every position is read before the first path is added: a read after a write makes
    // the browser lay the page out again, once per loan (T-MED-05: 300 loans took 430 ms).
    const ports = [...wall.querySelectorAll(".loan-port")].map((port) => [port, centre(port)]);
    for (const [port, [x, y]] of ports) {
      const middle = (x + tx) / 2;
      const path = document.createElementNS(SVG, "path");
      path.setAttribute("d", `M${x} ${y} C${middle} ${y} ${middle} ${ty} ${tx} ${ty}`);
      const loan = port.closest(".loan");
      // The cord says what the card says in words (§24.3, item 5).
      for (const [state, look] of [["urgency-late", "late"], ["urgency-soon", "soon"], ["loan-held", "held"], ["loan-on-site", "on-site"]]) {
        if (loan?.classList.contains(state)) path.classList.add(look);
      }
      if (firstDraw && loan?.classList.contains("loan-new")) path.classList.add("drawn-new");
      svg.append(path);
      if (loan?.classList.contains("loan-auto")) {
        const knot = document.createElementNS(SVG, "circle");
        knot.setAttribute("cx", String(middle));
        knot.setAttribute("cy", String((y + ty) / 2));
        knot.setAttribute("r", "4");
        svg.append(knot);
      }
    }
    firstDraw = false;
  };

  const setZoom = (mode, animate) => {
    const page = root();
    if (!page || page.dataset.zoom === mode) return;
    const apply = () => {
      page.dataset.zoom = mode;
      const full = mode === "full";
      const button = page.querySelector("[data-zoom-toggle]");
      if (button) {
        button.setAttribute("aria-pressed", String(full));
        button.title = full ? button.dataset.tipFull : button.dataset.tipCompact;
      }
      const status = page.querySelector("[data-zoom-status]");
      if (status) status.textContent = full ? status.dataset.saidFull : status.dataset.saidCompact;
      const secure = window.location.protocol === "https:" ? "; secure" : "";
      document.cookie = `elzevir_zoom_${page.dataset.zoomScreen}=${mode}; path=/equipe; max-age=31536000; samesite=lax${secure}`;
      drawCords();
    };
    if (animate && document.startViewTransition && !reduced()) {
      document.startViewTransition(apply).finished.then(drawCords, drawCords);
    } else {
      apply();
    }
  };
  const toggle = () => {
    const page = root();
    if (page) setZoom(page.dataset.zoom === "full" ? "compact" : "full", true);
  };

  document.addEventListener("click", (event) => {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest("[data-zoom-toggle]")) {
      toggle();
      return;
    }
    // A link to what only the full view shows opens it first, so the anchor exists.
    if (event.target.closest("[data-zoom-to]")) setZoom("full", false);
    const card = event.target.closest("[data-cross]");
    const arrow = event.target.closest(".pill-arrow");
    const item = card?.dataset.cross ?? arrow?.getAttribute("href")?.split("/").pop();
    if (item) {
      try {
        sessionStorage.setItem(CROSS, JSON.stringify({ item, to: card ? "catalog" : "patron" }));
      } catch {
        // Without storage the page still opens; only the animation is lost.
      }
    }
  });
  // Enter on a checkbox of a form marked data-no-enter sends nothing: those forms delete,
  // and only their button may send them (authority-merge.md, item 23).
  document.addEventListener("keydown", (event) => {
    const box = event.target;
    if (event.key === "Enter" && box instanceof HTMLInputElement && box.type === "checkbox" && box.form?.hasAttribute("data-no-enter")) {
      event.preventDefault();
    }
  });
  document.addEventListener("keydown", (event) => {
    if (event.altKey && !event.ctrlKey && !event.metaKey && event.code === "KeyZ" && root()) {
      event.preventDefault();
      toggle();
    }
  });

  // The sections of the patron record (§24.2, item 8). Without scripts each is an address;
  // here it opens in place, and the address follows so Back returns to the one before.
  const strip = () => document.querySelector(".patron-sections");
  const sectionLinks = () => [...(strip()?.querySelectorAll("a[data-section-to]") ?? [])];
  const showSection = (name) => {
    const link = sectionLinks().find((each) => each.dataset.sectionTo === name);
    if (!link) return null;
    for (const each of sectionLinks()) {
      if (each === link) each.setAttribute("aria-current", "true");
      else each.removeAttribute("aria-current");
    }
    for (const panel of document.querySelectorAll(".patron-panel")) panel.hidden = panel.dataset.section !== name;
    return link;
  };
  const openSection = (name, focus) => {
    const link = showSection(name);
    if (!link) return false;
    setZoom("full", false);
    if (window.location.href !== link.href) window.history.pushState(null, "", link.href);
    const field = focus ? document.getElementById(focus) : null;
    if (field) {
      field.focus();
      return true;
    }
    const status = strip().querySelector("[data-section-status]");
    const said = [...link.childNodes].filter((part) => part.nodeName !== "KBD").map((part) => part.textContent);
    if (status) status.textContent = said.join("").trim();
    return true;
  };
  document.addEventListener("click", (event) => {
    if (event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    const link = event.target instanceof Element ? event.target.closest("[data-section-to]") : null;
    if (link && openSection(link.dataset.sectionTo, link.dataset.sectionFocus)) event.preventDefault();
  });
  // An address without a section shows the one the server opened.
  const current = () => sectionLinks().find((each) => each.hasAttribute("aria-current"))?.dataset.sectionTo;
  let opened = current();
  window.addEventListener("popstate", () => {
    if (strip()) showSection(new URLSearchParams(window.location.search).get("secao") ?? opened);
  });
  // The loans of the Loans section: one is chosen from the barcode field, which keeps the
  // focus, and the status names it (§24.2, item 9).
  const loanRows = () => [...document.querySelectorAll("[data-loan-row]")];
  const chosenLoan = () => {
    const row = document.querySelector("[data-loan-row].loan-chosen");
    return row?.offsetParent ? row : null;
  };
  const sayLoan = (row) => {
    const status = strip().querySelector("[data-section-status]");
    const marked = row.querySelector("input[type=checkbox]").checked;
    if (status) status.textContent = `${row.dataset.loanRow}, ${marked ? status.dataset.saidMarked : status.dataset.saidUnmarked}`;
  };
  const chooseLoan = (step) => {
    const rows = loanRows();
    if (!rows.length) return false;
    const at = rows.indexOf(chosenLoan());
    if (rows[0].offsetParent === null) openSection("emprestimos");
    const next = at < 0 ? (step > 0 ? 0 : rows.length - 1) : Math.min(Math.max(at + step, 0), rows.length - 1);
    for (const row of rows) row.classList.toggle("loan-chosen", row === rows[next]);
    rows[next].scrollIntoView({ block: "nearest" });
    sayLoan(rows[next]);
    return true;
  };
  // One press renews once: a second one before the answer would renew the loans again.
  const sent = new WeakSet();
  const renewLoans = () => {
    const rows = loanRows();
    if (!rows.length) return false;
    const box = (row) => row.querySelector("input[type=checkbox]");
    const chosen = chosenLoan();
    const marked = rows.some((row) => box(row).checked);
    if (!marked && chosen) box(chosen).checked = true;
    const button = document.querySelector(marked || chosen ? "[data-renew-marked]" : "[data-renew-all]");
    if (!sent.has(button.form)) {
      sent.add(button.form);
      button.click();
    }
    return true;
  };
  // Esc twice ends the service (§24.4, item 5): the first says so, and any other key or a
  // click takes it back. Something typed and not saved is never dropped: it gets the focus.
  const serviceEnd = () => document.querySelector(".service-end");
  const sayEnd = (text) => {
    const status = serviceEnd()?.querySelector("[role=status]");
    if (status && status.textContent !== text) status.textContent = text;
  };
  let ending = false;
  const typedField = () =>
    [...document.querySelectorAll(".patron-page input, .patron-page textarea")].find(
      (field) =>
        field.offsetParent && !["hidden", "checkbox", "radio", "submit", "button"].includes(field.type) && field.value !== field.defaultValue,
    );
  const keepsTyped = () => {
    const field = typedField();
    if (!field) return false;
    ending = false;
    sayEnd(serviceEnd().dataset.saidTyped);
    field.focus();
    return true;
  };
  document.addEventListener("submit", (event) => {
    if (event.target === serviceEnd() && keepsTyped()) event.preventDefault();
  });
  document.addEventListener("keydown", (event) => {
    if (!serviceEnd() || event.defaultPrevented || document.querySelector("dialog[open]")) return;
    if (event.key !== "Escape") {
      if (ending) sayEnd("");
      ending = false;
      return;
    }
    if (event.repeat || keepsTyped()) return;
    if (ending) serviceEnd().requestSubmit();
    else {
      ending = true;
      sayEnd(serviceEnd().dataset.saidAgain);
    }
  });
  document.addEventListener("pointerdown", () => {
    if (ending) sayEnd("");
    ending = false;
  });
  // The due date chosen at the desk (checkout.md, items 33 to 35): the strip says while it is
  // in force, and closing it goes back to the loan period.
  const chosenDue = () => document.getElementById("chosen-due");
  const dueDay = () => document.getElementById("chosen-due-day");
  const sayDue = () => chosenDue()?.toggleAttribute("data-in-force", dueDay().value !== "");
  document.addEventListener("input", (event) => {
    if (event.target === dueDay()) sayDue();
  });
  document.addEventListener(
    "toggle",
    (event) => {
      if (event.target !== chosenDue() || chosenDue().open) return;
      dueDay().value = "";
      chosenDue().querySelector("[name=keep_due]").checked = false;
      sayDue();
    },
    true,
  );
  // The record's keys. A barcode reader sends none of them, and none types into a field;
  // Ctrl with an arrow moves by word where there is text, so it needs an empty field.
  document.addEventListener("keydown", (event) => {
    if (!strip() || event.altKey || event.metaKey || event.shiftKey || document.querySelector("dialog[open]")) return;
    const press = (target) => {
      if (!target) return;
      event.preventDefault();
      target.click();
    };
    const field = event.target;
    if (field instanceof HTMLTextAreaElement || field instanceof HTMLSelectElement) return;
    if (event.ctrlKey) {
      if (event.key === "ArrowUp" || event.key === "ArrowDown") {
        if (chooseLoan(event.key === "ArrowDown" ? 1 : -1)) event.preventDefault();
        return;
      }
      if (event.code === "Space") {
        const row = chosenLoan();
        if (!row || field.type === "checkbox") return;
        event.preventDefault();
        row.querySelector("input[type=checkbox]").click();
        sayLoan(row);
        return;
      }
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      if (field instanceof HTMLInputElement && field.value && !["checkbox", "radio"].includes(field.type)) return;
      const links = sectionLinks();
      const at = links.findIndex((each) => each.hasAttribute("aria-current"));
      // From the compact view the first press opens the current section.
      const step = root().dataset.zoom === "full" ? (event.key === "ArrowRight" ? 1 : -1) : 0;
      event.preventDefault();
      openSection(links[(at + step + links.length) % links.length].dataset.sectionTo);
    } else if (event.key === "F2") press(document.querySelector(".patron-tools [data-record-edit]"));
    else if (event.key === "F8") press(document.querySelector(".patron-tools [data-record-slip]"));
    else if (event.key === "F4") {
      if (event.repeat || renewLoans()) event.preventDefault();
    } else if (event.key === "F7" && chosenDue()) {
      event.preventDefault();
      chosenDue().open = true;
      dueDay().focus();
    } else if (event.key === "Enter" && field === dueDay()) {
      // The date is not a reading: Enter goes back to the checkout field.
      event.preventDefault();
      document.getElementById("checkout-barcode").focus();
    } else if (event.key === "F9" && document.getElementById("account-amount")) {
      event.preventDefault();
      openSection("conta", "account-amount");
    }
  });

  const read = (key) => {
    try {
      return JSON.parse(sessionStorage.getItem(key) ?? "null");
    } catch {
      return null;
    }
  };
  const named = (item) => document.querySelector(`[data-item="${CSS.escape(String(item))}"]`);
  // Only a crossing animates; any other page change stays as it was.
  window.addEventListener("pageswap", (event) => {
    const transition = event.viewTransition;
    if (!transition) return;
    // A page change that is skipped or cut short rejects `ready`, on which nobody waits.
    transition.ready.catch(() => {});
    let cross = read(CROSS);
    const arrived = read(ARRIVED);
    if (!cross && arrived?.url === window.location.href && event.activation?.navigationType === "traverse") {
      cross = { item: arrived.item, to: arrived.to === "catalog" ? "patron" : "catalog" };
      try {
        sessionStorage.setItem(CROSS, JSON.stringify(cross));
      } catch {
        // The way back then has no animation.
      }
    }
    if (!cross) {
      transition.skipTransition();
      return;
    }
    transition.types?.add(`to-${cross.to}`);
    const own = named(cross.item);
    if (own instanceof HTMLElement) own.style.viewTransitionName = "crossing";
  });
  window.addEventListener("pagereveal", (event) => {
    const cross = read(CROSS);
    try {
      sessionStorage.removeItem(CROSS);
      if (cross) sessionStorage.setItem(ARRIVED, JSON.stringify({ ...cross, url: window.location.href }));
    } catch {
      // Nothing to keep.
    }
    const transition = event.viewTransition;
    if (!transition) return;
    // A page change that is skipped or cut short rejects `ready`, on which nobody waits.
    transition.ready.catch(() => {});
    if (!cross) {
      transition.skipTransition();
      return;
    }
    transition.types?.add(`to-${cross.to}`);
    const target = named(cross.item);
    if (target instanceof HTMLElement) {
      target.style.viewTransitionName = "crossing";
      transition.finished.finally(() => {
        target.style.viewTransitionName = "";
      });
    }
  });

  const start = () => {
    const wall = document.querySelector(".wall");
    if (!wall) return;
    drawCords();
    new ResizeObserver(drawCords).observe(wall);
  };
  // The answer to a reading, shown in the place of the record.
  document.addEventListener("elzevir:navigate", () => {
    firstDraw = true;
    ending = false;
    opened = current();
    start();
  });
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();

// The patron list (docs/specs/circulation/patrons.md, item 10) and the list of authorities
// (docs/specs/catalog/authorities.md, item 39): Down from the search field goes to the
// first row, Down and Up move between rows, Up on the first returns to the field, and Enter
// opens the one with the focus, as any link does. The toolbar between them is not in the
// way.
document.addEventListener("keydown", (event) => {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const lists = [
    [".patron-list .patron-line-name a", "patron-query"],
    [".authority-list .authority-line-name a", "authority-query"],
  ];
  for (const [rows, field] of lists) {
    const links = [...document.querySelectorAll(rows)];
    if (links.length === 0) continue;
    const at = links.indexOf(document.activeElement);
    if (at === -1) {
      if (event.key !== "ArrowDown" || document.activeElement?.id !== field) continue;
      event.preventDefault();
      links[0].focus();
      return;
    }
    event.preventDefault();
    if (event.key === "ArrowUp" && at === 0) {
      document.getElementById(field)?.focus();
      return;
    }
    links[event.key === "ArrowDown" ? Math.min(at + 1, links.length - 1) : at - 1].focus();
    return;
  }
});

// News and pages: "Add image" sends the chosen file and writes its Markdown where the
// cursor is, with the description selected to be typed over (docs/specs/interface/
// news-and-pages.md, item 17). The box stays hidden without scripts.
(() => {
  "use strict";
  const status = (box, text, failed) => {
    const line = box.querySelector(".content-image-status");
    if (!line) return;
    line.textContent = text;
    line.classList.toggle("is-error", Boolean(failed));
  };
  const insert = (box, markdown, url) => {
    const text = document.getElementById(box.dataset.target || "content-text");
    // A block's image field takes the address alone.
    if (text instanceof HTMLInputElement) {
      text.value = url;
      text.focus();
      return;
    }
    if (!(text instanceof HTMLTextAreaElement)) return;
    const start = text.selectionStart;
    const before = text.value.slice(0, start);
    const after = text.value.slice(text.selectionEnd);
    // The image is a paragraph of its own: a blank line before and after it.
    const breaks = (side) => (side.match(/\n*$/)?.[0].length ?? 0);
    const gap = before ? "\n".repeat(Math.max(0, 2 - breaks(before))) : "";
    const trail = "\n".repeat(Math.max(0, 2 - (after.match(/^\n*/)?.[0].length ?? 0)));
    text.value = `${before}${gap}${markdown}${trail}${after}`;
    const open = before.length + gap.length + 2;
    const close = open + markdown.indexOf("](") - 2;
    text.focus();
    text.setSelectionRange(open, close);
    // The page editor's live preview and unsaved-changes guard listen for input.
    text.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const send = async (box, input) => {
    const file = input.files?.[0];
    if (!file) return;
    status(box, box.dataset.sending, false);
    const body = new FormData();
    body.append("csrf", box.dataset.csrf || "");
    body.append("image", file);
    try {
      const answer = await fetch(box.dataset.imageUpload, { method: "POST", body, credentials: "same-origin" });
      const reply = await answer.json().catch(() => ({}));
      if (answer.ok && typeof reply.markdown === "string") {
        status(box, "", false);
        insert(box, reply.markdown, typeof reply.url === "string" ? reply.url : "");
      } else {
        status(box, typeof reply.error === "string" ? reply.error : box.dataset.failed, true);
      }
    } catch {
      status(box, box.dataset.failed, true);
    } finally {
      input.value = "";
    }
  };
  // One listener for every box, so a box the page editor copies with its block uploads
  // too (page-builder.md, item 20).
  const start = () => {
    document.querySelectorAll("[data-image-upload]").forEach((box) => {
      box.hidden = false;
    });
    document.addEventListener("change", (event) => {
      const input = event.target;
      if (!(input instanceof HTMLInputElement) || input.type !== "file") return;
      const box = input.closest("[data-image-upload]");
      if (box) send(box, input);
    });
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
// The appearance page (docs/specs/interface/appearance.md, items 6 and 21): the OPAC bar
// sample and the samples of the backgrounds follow the chosen color, and the bar the
// typed name, before saving.
(() => {
  "use strict";
  document.addEventListener("change", (event) => {
    const radio = event.target;
    if (!(radio instanceof HTMLInputElement) || radio.name !== "accent") return;
    document.querySelectorAll("[data-accent-preview]").forEach((preview) => {
      preview.dataset.accent = radio.value;
    });
  });
  document.addEventListener("input", (event) => {
    const field = event.target;
    if (!(field instanceof HTMLInputElement) || !field.hasAttribute("data-name-input")) return;
    const name = document.querySelector("[data-name-preview]");
    if (name) name.textContent = field.value.trim() || field.dataset.empty || "";
  });
})();
// The address of a page in the staff list (docs/specs/interface/page-builder.md, item 8):
// "Copy address" copies the whole address with this server's origin. Without the
// clipboard the button stays hidden and the address is still there to select.
(() => {
  "use strict";
  const start = () => {
    if (!navigator.clipboard) return;
    document.querySelectorAll("[data-copy-address]").forEach((button) => { button.hidden = false; });
  };
  document.addEventListener("click", async (event) => {
    const button = event.target instanceof Element ? event.target.closest("[data-copy-address]") : null;
    if (!(button instanceof HTMLButtonElement)) return;
    const address = new URL(button.dataset.copyAddress || "/", window.location.origin).href;
    try {
      await navigator.clipboard.writeText(address);
    } catch {
      // A refused clipboard leaves the address on screen to select by hand.
      return;
    }
    const status = button.parentElement?.querySelector(".contents-copied");
    if (!status) return;
    status.textContent = button.dataset.copied || "";
    window.setTimeout(() => { status.textContent = ""; }, 2500);
  });
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
// The numbering pattern form (docs/specs/serials/frequencies-and-patterns.md, item 18): the
// buttons that add, move and remove parts, and every change to a field, ask the server
// for the form again in the background and swap in its parts and its sample, so the page
// keeps its place. Without this script the same buttons post the form and the page reloads.
(() => {
  "use strict";
  let pending = 0;
  const refresh = async (form, intent, focusAdded) => {
    const ticket = ++pending;
    const body = new URLSearchParams();
    for (const [name, value] of new FormData(form)) {
      if (name !== "intent" && typeof value === "string") body.append(name, value);
    }
    body.append("intent", intent);
    let page;
    try {
      const response = await fetch(form.action, { method: "POST", body, credentials: "same-origin" });
      if (!response.headers.get("content-type")?.startsWith("text/html")) return false;
      page = new DOMParser().parseFromString(await response.text(), "text/html");
    } catch {
      return false;
    }
    if (ticket !== pending) return true;
    for (const selector of intent === "preview" ? ["[data-serial-preview]"] : ["[data-serial-parts]", "[data-serial-preview]"]) {
      const fresh = page.querySelector(selector);
      const current = form.querySelector(selector);
      if (fresh && current) current.replaceWith(document.importNode(fresh, true));
    }
    if (focusAdded) {
      const added = form.querySelector("[data-fresh] input:not([type=hidden]), [data-fresh] select");
      if (added instanceof HTMLElement) added.focus();
    }
    return true;
  };
  document.addEventListener("click", async (event) => {
    const button = event.target instanceof Element ? event.target.closest("[data-part-action]") : null;
    const form = button?.closest("form");
    if (!(button instanceof HTMLButtonElement) || !(form instanceof HTMLFormElement)) return;
    event.preventDefault();
    const intent = button.value;
    if (!(await refresh(form, intent, intent.startsWith("add-")))) form.requestSubmit(button);
    else if (!intent.startsWith("add-")) {
      const again = form.querySelector(`[data-part-action][value="${intent}"]:not(:disabled)`);
      if (again instanceof HTMLElement) again.focus();
    }
  });
  let timer = 0;
  const changed = (event) => {
    const form = event.target instanceof Element ? event.target.closest("form") : null;
    if (!(form instanceof HTMLFormElement) || !form.querySelector("[data-serial-preview]")) return;
    window.clearTimeout(timer);
    timer = window.setTimeout(() => { refresh(form, "preview", false); }, 350);
  };
  document.addEventListener("input", changed);
  document.addEventListener("change", changed);
})();
// The subscription form's preview (docs/specs/serials/subscriptions.md, items 9 and 12):
// a change to a field that dates or numbers the issues asks the server for the form again
// in the background and swaps in the preview, and the counters too when the pattern
// changes, keeping the focus and the list's scroll. A weekday box ticks the issues on its
// day at once. Without this script the "Show the issues again" button posts the form.
(() => {
  "use strict";
  const PREVIEW = "[data-subscription-preview]";
  const UNRELATED = new Set(["call_number", "note", "staff_note", "branch", "sublocation", "collection", "adds_items", "grace_days", "skip_numbers", "expected_on"]);
  const hideButtons = (root) => {
    for (const button of root.querySelectorAll("[data-preview-refresh]")) button.hidden = true;
  };
  let pending = 0;
  let timer = 0;
  let countersToo = false;
  const refresh = async (form, counters) => {
    const ticket = pending;
    const body = new URLSearchParams();
    for (const [name, value] of new FormData(form)) {
      if (name !== "intent" && typeof value === "string") body.append(name, value);
    }
    body.append("intent", "preview");
    let page;
    try {
      const response = await fetch(form.action, { method: "POST", body, credentials: "same-origin" });
      if (!response.ok || !response.headers.get("content-type")?.startsWith("text/html")) return;
      page = new DOMParser().parseFromString(await response.text(), "text/html");
    } catch {
      // The preview stays as it was; the button and saving still work.
      return;
    }
    // A change made meanwhile asks again; this answer would undo it.
    if (ticket !== pending) return;
    const focused = document.activeElement instanceof HTMLElement && form.contains(document.activeElement) ? document.activeElement.id : "";
    const scroll = form.querySelector(".subscription-preview-scroll")?.scrollTop ?? 0;
    for (const selector of counters ? ["[data-subscription-counters]", PREVIEW] : [PREVIEW]) {
      const fresh = page.querySelector(selector);
      const current = form.querySelector(selector);
      if (fresh && current) current.replaceWith(document.importNode(fresh, true));
    }
    hideButtons(form);
    const list = form.querySelector(".subscription-preview-scroll");
    if (list) list.scrollTop = scroll;
    const again = focused ? document.getElementById(focused) : null;
    if (again instanceof HTMLElement && again !== document.activeElement) again.focus({ preventScroll: true });
  };
  const markRow = (box) => box.closest("tr")?.classList.toggle("subscription-skipped", box.checked);
  const changed = (event) => {
    const target = event.target;
    const form = target instanceof Element ? target.closest("form") : null;
    if (!(form instanceof HTMLFormElement) || !form.querySelector(PREVIEW)) return;
    if (!(target instanceof HTMLInputElement || target instanceof HTMLSelectElement) || UNRELATED.has(target.name)) return;
    if (target.type === "checkbox" && event.type === "input") return;
    if (target.name === "irregular") markRow(target);
    if (target.name === "weekday") {
      for (const box of form.querySelectorAll(`input[name=irregular][data-weekday="${target.value}"]`)) {
        box.checked = target.checked;
        markRow(box);
      }
    }
    pending += 1;
    countersToo ||= target.id === "sub-pattern";
    window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      const counters = countersToo;
      countersToo = false;
      refresh(form, counters);
    }, 350);
  };
  document.addEventListener("input", changed);
  document.addEventListener("change", changed);
  const start = () => hideButtons(document);
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();

// The receiving form (docs/specs/serials/receiving.md, items 22.1 and 29): as Koha's form
// does, choosing "arrived" or "claimed" puts today in the issue's planned date, and any
// other state puts back the date it had; the issue's Item block shows only while it is
// arrived, the only state that makes Items.
(() => {
  const RECEIPTS = new Set(["arrived", "claimed"]);
  document.addEventListener("change", (event) => {
    const select = event.target;
    if (!(select instanceof HTMLSelectElement) || !select.matches("[data-receive-state]")) return;
    const block = select.closest("[data-receive-block]");
    const items = block?.querySelector("[data-receive-items]");
    if (items instanceof HTMLElement) items.hidden = select.value !== "arrived";
    const form = select.closest("form[data-receive-today]");
    const planned = block?.querySelector("input[data-receive-planned]");
    if (!(form instanceof HTMLFormElement) || !(planned instanceof HTMLInputElement)) return;
    planned.value = RECEIPTS.has(select.value) ? form.dataset.receiveToday ?? "" : planned.dataset.receivePlanned ?? "";
  });
})();

// The vendor form (docs/specs/acquisitions/vendors.md, items 10 and 19): "Add contact" and
// "Add other name" copy the page's empty card or row with the next free number, "Remove"
// takes one away, and the legends count the cards again. Without scripts the buttons stay
// hidden and the form always ends with one empty card and one empty row, which the server
// drops when they are left empty.
(() => {
  const renumber = (list) => {
    list.querySelectorAll("[data-vendor-contact] [data-contact-number]").forEach((span, index) => {
      span.textContent = String(index + 1);
    });
  };
  const nextNumber = (list, prefix) => {
    let highest = 0;
    list.querySelectorAll(`input[name^='${prefix}-']`).forEach((input) => {
      const number = Number.parseInt(input.name.split("-")[1] ?? "", 10);
      if (number > highest) highest = number;
    });
    return highest + 1;
  };
  const addOtherName = (form) => {
    const list = form.querySelector("[data-other-names]");
    const template = form.querySelector("#vendor-other-name-template");
    if (!(list instanceof HTMLElement) || !(template instanceof HTMLTemplateElement)) return;
    const row = template.content.firstElementChild?.cloneNode(true);
    if (!(row instanceof HTMLElement)) return;
    const number = String(nextNumber(list, "other"));
    row.querySelectorAll("input").forEach((input) => {
      input.name = input.name.replace("__N__", number);
    });
    row.querySelectorAll("[data-action]").forEach((button) => {
      button.hidden = false;
    });
    list.append(row);
    row.querySelector("input")?.focus();
  };
  const removeOtherName = (form, button) => {
    const list = form.querySelector("[data-other-names]");
    button.closest("[data-other-name]")?.remove();
    if (list instanceof HTMLElement && !list.querySelector("[data-other-name]")) addOtherName(form);
    form.querySelector("[data-action='add-other-name']")?.focus();
  };
  const add = (form) => {
    const list = form.querySelector("[data-vendor-contacts]");
    const template = form.querySelector("#vendor-contact-template");
    if (!(list instanceof HTMLElement) || !(template instanceof HTMLTemplateElement)) return;
    const card = template.content.firstElementChild?.cloneNode(true);
    if (!(card instanceof HTMLElement)) return;
    const number = String(nextNumber(list, "contact"));
    card.querySelectorAll("input").forEach((input) => {
      input.name = input.name.replace("__N__", number);
    });
    card.querySelectorAll("[data-action]").forEach((button) => {
      button.hidden = false;
    });
    list.append(card);
    renumber(list);
    card.querySelector("input")?.focus();
  };
  const remove = (form, button) => {
    const list = form.querySelector("[data-vendor-contacts]");
    button.closest("[data-vendor-contact]")?.remove();
    if (!(list instanceof HTMLElement)) return;
    if (list.querySelector("[data-vendor-contact]")) renumber(list);
    else add(form);
    form.querySelector("[data-action='add-contact']")?.focus();
  };
  document.addEventListener("click", (event) => {
    const button = event.target instanceof Element ? event.target.closest("[data-action]") : null;
    const form = button?.closest("form.vendor-form");
    if (!(button instanceof HTMLButtonElement) || !(form instanceof HTMLFormElement)) return;
    if (button.dataset.action === "add-contact") add(form);
    else if (button.dataset.action === "remove-contact") remove(form, button);
    else if (button.dataset.action === "add-other-name") addOtherName(form);
    else if (button.dataset.action === "remove-other-name") removeOtherName(form, button);
  });
  const isEmpty = (card) =>
    [...card.querySelectorAll("input")].every((input) =>
      input.type === "checkbox" ? !input.checked : input.value.trim() === "",
    );
  // With the buttons at hand, the spare empty card the server adds is not needed, unless
  // it is the only one.
  const start = () => {
    document.querySelectorAll("form.vendor-form").forEach((form) => {
      form.querySelectorAll("[data-action]").forEach((button) => {
        button.hidden = false;
      });
      const cards = form.querySelectorAll("[data-vendor-contacts] > [data-vendor-contact]");
      const last = cards[cards.length - 1];
      if (cards.length > 1 && last instanceof HTMLElement && isEmpty(last)) last.remove();
      const rows = form.querySelectorAll("[data-other-names] > [data-other-name]");
      const lastRow = rows[rows.length - 1];
      if (rows.length > 1 && lastRow instanceof HTMLElement && isEmpty(lastRow)) lastRow.remove();
    });
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();

// The starting positions of a print form are laid out as the sheet's columns. The page's
// security policy refuses style attributes, so the server writes the count in
// data-columns and the script sets it; without script the grid fills the width.
(() => {
  const start = () => {
    document.querySelectorAll(".label-print-grid[data-columns]").forEach((grid) => {
      if (grid instanceof HTMLElement) grid.style.setProperty("--columns", grid.dataset.columns);
    });
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();

// Operating by code (docs/specs/catalog/barcode-scan.md, items 15, 17 and 18): the focus
// rests in the field that takes the next reading, and a reading that arrives before the
// answer to the previous one is held and sent when the answer shows.
(() => {
  const KEY = "elzevir-held-readings";
  // Held readings older than this belong to an answer that never came.
  const HOLD_MS = 30000;
  const RESULT = ".strip-line, .codes-alert[role]";
  const field = () => document.querySelector("input[data-scan]");
  const pathOf = (form) => new URL(form.action, location.href).pathname;
  // The button Enter presses: the first of the form itself, since the patron's record has
  // others before it, inside, that belong to other forms.
  const own = (form) => [...form.elements].find((each) => each.matches('button[type="submit"]'));
  // The form whose answer is on its way.
  let sent = null;
  // The form a submit was last asked of, until the browser builds what it sends.
  let leaving = null;

  const read = () => {
    try {
      const saved = JSON.parse(sessionStorage.getItem(KEY) ?? "null");
      if (saved && Array.isArray(saved.codes) && Date.now() - saved.at < HOLD_MS) return saved;
    } catch {
      // Storage refused or its text is not ours: nothing is held.
    }
    return null;
  };
  const write = (saved) => {
    try {
      if (saved) sessionStorage.setItem(KEY, JSON.stringify(saved));
      else sessionStorage.removeItem(KEY);
    } catch {
      // Without storage a reading made before the answer is typed again by the operator.
    }
  };
  const keep = (form, change) => {
    const saved = read() ?? { codes: [], partial: "", list: "" };
    change(saved);
    write({ ...saved, path: pathOf(form), at: Date.now() });
  };

  // A code already in the field (the desk opened from the header) keeps the caret after it.
  // The initial focus may come after this script runs, so the caret is placed both now
  // and when the focus arrives.
  const settle = () => {
    const input = field();
    if (!input?.value) return;
    const toEnd = () => input.setSelectionRange(input.value.length, input.value.length);
    toEnd();
    if (document.activeElement !== input) input.addEventListener("focus", toEnd, { once: true });
  };
  // A screen that looks one code up keeps it in the field, chosen whole, so that the next
  // reading takes its place.
  const chooseLooked = () => document.querySelector("main input[data-scan-look]:focus")?.select();
  document.addEventListener("focusin", chooseLooked);
  document.addEventListener("submit", chooseLooked);

  document.addEventListener("submit", (event) => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement)) return;
    const input = form.querySelector("input[data-scan]");
    if (!(input instanceof HTMLInputElement)) return;
    if (sent) {
      // Sending again would abandon the answer on its way: hold this reading instead.
      event.preventDefault();
      const code = `${read()?.partial ?? ""}${input.value}`.trim();
      input.value = "";
      if (event.submitter?.matches("[data-lend-list]")) {
        const list = form.querySelector("#code-list")?.value ?? "";
        keep(form, (saved) => {
          saved.list = list;
        });
      }
      if (code) {
        keep(form, (saved) => {
          saved.codes.push(code);
          saved.partial = "";
        });
      }
      return;
    }
    leaving = form;
    if (!event.defaultPrevented && form.dataset.earlierReadings && staysHere(form, event.submitter)) {
      event.preventDefault();
      void inPlace(form, event.submitter, input);
    }
  });
  // The browser builds what it sends only when no listener refused the submit, and tells
  // so here. From this point the field can be emptied for the next reading without
  // changing what is sent; waiting any longer could erase that reading's first characters.
  document.addEventListener("formdata", (event) => {
    if (event.target !== leaving) return;
    leaving = null;
    sent = event.target;
    const input = sent.querySelector("input[data-scan]");
    if (input instanceof HTMLInputElement) input.value = "";
  });
  // Half a reading typed when the answer replaces the page continues in the new field.
  const keepPartial = () => {
    const input = field();
    if (sent && input?.form === sent && input.value) {
      keep(sent, (saved) => {
        saved.partial = `${saved.partial ?? ""}${input.value}`;
      });
    }
  };
  window.addEventListener("pagehide", keepPartial);

  // At a desk whose form names its earlier readings (data-earlier-readings), the answer
  // takes the place of the page without loading it: between two pages the browser drops
  // what a reader types, and the line of the reading before would be gone with the page.
  // The other buttons of the form, and what is typed elsewhere and not saved, go by the
  // browser, which asks before losing it.
  const staysHere = (form, submitter) =>
    window.elzevirShow && !window.elzevirTyped?.(form) && !window.elzevirUnsaved?.() &&
    (!submitter || submitter === own(form));
  let left = false;
  window.addEventListener("beforeunload", () => {
    left = true;
  });
  const inPlace = async (form, submitter, input) => {
    const code = input.value.trim();
    const action = form.getAttribute("action");
    left = false;
    // Building what is sent empties the field, as the browser's own submit does.
    const body = new URLSearchParams(new FormData(form, submitter));
    let answer;
    let page;
    let html = "";
    try {
      answer = await fetch(action, { method: "POST", body, headers: { Accept: "text/html" } });
      html = await answer.text();
      page = new DOMParser().parseFromString(html, "text/html");
    } catch {
      if (left) return;
    }
    keepPartial();
    if (!page?.querySelector("input[data-scan]")) {
      // No answer, the session ended, or a refusal with a page of its own: the desk stays,
      // and says of this code that it was not read.
      unread(code, answer, page);
      resume();
      return;
    }
    const before = earlier();
    // What the form had was sent, and the page that comes brings it back.
    form.reset();
    try {
      window.elzevirShow(html, answer.url, false, true);
      // A page loaded again shows the desk, and repeats nothing.
      if (answer.redirected) history.replaceState(history.state, "", answer.url);
    } catch {
      // Something typed elsewhere meanwhile: the browser asks before losing it.
      location.assign(answer.redirected ? answer.url : action);
      return;
    }
    name(code);
    list(before);
    resume();
  };
  const answers = () => [...document.querySelectorAll(`main :is(${RESULT})`)].filter((line) => !line.closest(".earlier-readings"));
  // Among the lines of other readings, each says which code it answers.
  const name = (code) => {
    const lines = answers();
    if (!code || lines.length === 0 || lines.some((line) => line.textContent.includes(code))) return;
    const said = document.createElement("span");
    said.className = "strip-code";
    said.textContent = code;
    lines[0].prepend(said, " ");
  };
  const unread = (code, answer, page) => {
    const SIGN_IN = "/equipe/login";
    const { failed = "", ended = "", signIn = "" } = document.getElementById("bar-strip")?.dataset ?? {};
    const before = earlier();
    for (const old of [...answers(), ...document.querySelectorAll(".earlier-readings")]) old.remove();
    const line = document.createElement("p");
    line.className = "codes-alert codes-refused";
    line.setAttribute("role", "alert");
    const door = answer?.status === 401 || (answer?.redirected && new URL(answer.url).pathname === SIGN_IN);
    const said = page?.querySelector("main [role=alert]")?.textContent.trim();
    line.textContent = door ? ended.replace("{code}", code) : said ? `${code}: ${said}` : failed.replace("{code}", code);
    if (door) {
      const link = document.createElement("a");
      link.href = SIGN_IN;
      link.textContent = signIn;
      line.append(" ", link);
    }
    field().form.after(line);
    field().value = "";
    list(before);
  };
  // The readings of this page, the newest first, for the page that comes in its place.
  const earlier = () => {
    const before = [...document.querySelectorAll(".earlier-readings li")];
    const said = answers();
    if (said.length === 0) return before;
    const item = document.createElement("li");
    const refused = said.some((line) => line.matches(".strip-refused, .codes-refused"));
    item.className = `strip-line${refused ? " strip-refused" : ""}`;
    for (const line of said) item.append(...line.childNodes, " ");
    // The next reading dismissed what waited for a confirmation; a slip printed once.
    item.querySelectorAll('button[value^="confirm:"]').forEach((button) => button.remove());
    for (const slip of item.querySelectorAll("[data-print-slip]")) delete slip.dataset.printSlip;
    return [item, ...before];
  };
  const list = (items) => {
    const form = field()?.form;
    if (!form?.dataset.earlierReadings || items.length === 0) return;
    const section = document.createElement("section");
    section.className = "earlier-readings";
    const title = document.createElement("h2");
    title.textContent = `${form.dataset.earlierReadings}: ${items.length.toLocaleString(document.documentElement.lang)}`;
    const lines = document.createElement("ol");
    lines.className = "strip-lines";
    lines.append(...items);
    section.append(title, lines);
    (answers().at(-1) ?? form).after(section);
  };

  const resume = () => {
    sent = null;
    const input = field();
    const saved = read();
    const form = input?.form;
    if (!saved || !form || pathOf(form) !== saved.path) {
      write(null);
      return;
    }
    const code = saved.codes.shift();
    if (code === undefined) {
      write(null);
      const list = form.querySelector("#code-list");
      if (saved.list && list) {
        list.value = saved.list;
        form.requestSubmit(form.querySelector("[data-lend-list]"));
        return;
      }
      input.value = `${saved.partial ?? ""}${input.value}`;
      settle();
      return;
    }
    write({ ...saved, at: Date.now() });
    input.value = code;
    // The button Enter would press, so the form says which operation it is.
    form.requestSubmit(own(form));
  };

  // A list pasted into the record's field goes to the list, and waits there for its button
  // (barcode-scan.md, item 23).
  document.addEventListener("paste", (event) => {
    const input = event.target;
    if (!(input instanceof HTMLInputElement) || !input.matches("[data-scan]")) return;
    const list = input.form?.querySelector("#code-list");
    const codes = list && window.elzevirPastedList(event);
    if (!codes) return;
    event.preventDefault();
    list.value = [list.value.trim(), ...codes].filter(Boolean).join("\n");
    list.closest("details").open = true;
    input.form.querySelector("[data-lend-list]").focus();
  });

  window.addEventListener("pageshow", (event) => {
    if (event.persisted) sent = null;
  });
  // A page changed in place moves the focus as a full load does.
  document.addEventListener("elzevir:navigate", () => {
    const target = document.querySelector("main [autofocus]") ?? document.querySelector("#staff-bar [autofocus]");
    if (target instanceof HTMLElement) target.focus();
    printSlips(document);
    settle();
  });
  chooseLooked();
  settle();
  resume();
})();

// A sample layout uses the same formatter as the item grid. No catalog data is posted.
document.addEventListener("click", async (event) => {
  const button = event.target.closest?.(".call-example");
  if (!button) return;
  const form = button.form;
  const output = form.querySelector("output");
  const body = new URLSearchParams(new FormData(form));
  const snapshot = body.toString();
  body.set("action", "example");
  button.disabled = true;
  try {
    const response = await fetch(form.getAttribute("action"), { method: "POST", body });
    const text = response.redirected ? button.dataset.error : await response.text();
    if (new URLSearchParams(new FormData(form)).toString() === snapshot) {
      output.textContent = text;
    }
  } catch {
    output.textContent = button.dataset.error;
  } finally {
    button.disabled = false;
  }
});
document.addEventListener("input", (event) => {
  const form = event.target.closest?.(".call-profile");
  if (form && !event.target.closest(".call-trial")) form.querySelector("output").textContent = "";
});

// The library's label with a proposed number, drawn by the server: the trial of a profile
// and the item grid send it to their figure (call-number.md, sections 39 and 40).
document.addEventListener("elz:number-label", (event) => {
  const [figure, label] = [event.target, event.detail];
  figure.hidden = !label;
  figure.querySelector("figcaption").textContent = label?.title ?? "";
  const drawing = figure.querySelector("div");
  drawing.innerHTML = label?.svg ?? "";
  drawing.hidden = !label?.svg;
  drawing.setAttribute("aria-label", label?.alt ?? "");
  figure.querySelector("p").textContent = label?.note ?? "";
});

// The parts of a call number layout as rows (docs/specs/catalog/call-number.md, section 36).
// The written layout stays the only value sent: opening a profile never rewrites it, and a
// change in the rows writes it again.
(() => {
  /** The parts of a layout, or null when the server would not read it either. */
  function parts(layout) {
    const found = [];
    for (const piece of layout.split(";")) {
      const match = /^([^{}]*)\{(\w+)\}([^{}]*)$/.exec(piece.trim());
      if (!match || found.some((part) => part.key === match[2])) return null;
      found.push({ before: match[1], key: match[2], after: match[3] });
    }
    return found;
  }

  const rows = (builder) => [...builder.querySelectorAll("li")];
  const used = (row) => row.querySelector('input[type="checkbox"]');

  /** The parts in use stand first, and only they move or have text. */
  function settle(builder) {
    const all = rows(builder);
    const last = all.filter((row) => used(row).checked).length - 1;
    all.forEach((row, index) => {
      const on = used(row).checked;
      row.querySelector('[data-move="up"]').disabled = !on || index === 0;
      row.querySelector('[data-move="down"]').disabled = !on || index === last;
      for (const text of row.querySelectorAll('input:not([type="checkbox"])')) text.disabled = !on;
    });
  }

  /** Puts a part just marked where shelves usually have it, and one just left out last. */
  function place(builder, row) {
    const usual = [...document.getElementById("call-builder").content.querySelectorAll("li")].map((part) => part.dataset.part);
    const rank = usual.indexOf(row.dataset.part);
    const others = rows(builder).filter((other) => other !== row && used(other).checked);
    const before = used(row).checked ? others.findLast((other) => usual.indexOf(other.dataset.part) < rank) : others.at(-1);
    if (before) before.after(row);
    else builder.querySelector("ol").prepend(row);
    used(row).focus();
  }

  /** Shows the written layout in the rows: its parts in order, then the ones left out. */
  function read(builder, layout) {
    const found = parts(layout.value);
    const byKey = new Map(rows(builder).map((row) => [row.dataset.part, row]));
    const known = found?.every((part) => byKey.has(part.key)) ?? false;
    builder.querySelector('[role="alert"]').hidden = known || !layout.value.trim();
    if (!known) return;
    const list = builder.querySelector("ol");
    for (const row of byKey.values()) used(row).checked = false;
    for (const part of [...found].reverse()) {
      const row = byKey.get(part.key);
      used(row).checked = true;
      row.querySelector(".call-part-before").value = part.before;
      row.querySelector(".call-part-after").value = part.after;
      list.prepend(row);
    }
    settle(builder);
  }

  /** Writes the layout from the rows and asks for the examples again. */
  function write(builder, layout) {
    settle(builder);
    const texts = [...builder.querySelectorAll('input:not([type="checkbox"])')];
    for (const text of texts) text.setCustomValidity(!text.disabled && /[{};]/.test(text.value) ? builder.dataset.refused : "");
    const wrong = texts.find((text) => !text.validity.valid);
    if (wrong) {
      wrong.reportValidity();
      return;
    }
    layout.value = rows(builder)
      .filter((row) => used(row).checked)
      .map((row) => `${row.querySelector(".call-part-before").value}{${row.dataset.part}}${row.querySelector(".call-part-after").value}`)
      .join(";");
    builder.querySelector('[role="alert"]').hidden = true;
    layout.form.querySelector("output").textContent = "";
    clearTimeout(builder.examples);
    const example = layout.form.querySelector(".call-example");
    const show = () => {
      // The last request may still be on its way.
      if (example.disabled) builder.examples = setTimeout(show, 200);
      else if (layout.value) example.click();
    };
    builder.examples = setTimeout(show, 300);
  }

  function open() {
    const template = document.getElementById("call-builder");
    if (!template) return;
    for (const form of document.querySelectorAll(".call-profile")) {
      if (form.querySelector(".call-builder")) continue;
      form.querySelector(".call-layout").before(template.content.cloneNode(true));
      read(form.querySelector(".call-builder"), form.elements.layout);
    }
  }

  document.addEventListener("input", (event) => {
    const form = event.target.closest?.(".call-profile");
    const builder = form?.querySelector(".call-builder");
    if (!builder) return;
    if (event.target === form.elements.layout) read(builder, form.elements.layout);
    else if (builder.contains(event.target)) {
      if (event.target.type === "checkbox") place(builder, event.target.closest("li"));
      write(builder, form.elements.layout);
    }
  });

  document.addEventListener("click", (event) => {
    const button = event.target.closest?.(".call-builder [data-move]");
    if (!button) return;
    const row = button.closest("li");
    if (button.dataset.move === "up") row.previousElementSibling?.before(row);
    else row.nextElementSibling?.after(row);
    const builder = button.closest(".call-builder");
    write(builder, builder.closest("form").elements.layout);
    // At either end this button has nothing left to do.
    if (button.disabled) row.querySelector("[data-move]:not(:disabled)").focus();
    else button.focus();
  });

  document.addEventListener("elzevir:navigate", open);
  open();
})();

// The number a profile would give a book of the library, while the profile is edited
// (call-number.md, section 38). The last book read stays, so a change shows its new number.
(() => {
  async function tryBook(box) {
    const form = box.closest("form");
    const output = box.querySelector("output");
    const body = new URLSearchParams(new FormData(form));
    body.set("action", "trial");
    body.set("trial", box.dataset.book);
    // Only the answer to the last question is shown.
    const asked = (box.asked = (box.asked ?? 0) + 1);
    let answer = { said: box.dataset.error };
    try {
      const response = await fetch(form.getAttribute("action"), { method: "POST", body });
      if (response.ok && !response.redirected) answer = await response.json();
      else if (!response.redirected) answer.said = (await response.text()) || answer.said;
    } catch {
      // The message of a failed request is already in the answer.
    }
    if (asked !== box.asked) return;
    output.textContent = answer.said;
    const shown = new CustomEvent("elz:number-label", { bubbles: true, detail: answer.label });
    box.querySelector(".number-label").dispatchEvent(shown);
  }

  function scan(box) {
    const field = box.querySelector("input");
    box.dataset.book = field.value;
    field.value = "";
    field.focus();
    clearTimeout(box.again);
    tryBook(box);
  }

  /** The profile changed, so the number of the same book is read again. */
  function again(form) {
    const box = form?.querySelector(".call-trial");
    if (!box?.dataset.book) return;
    clearTimeout(box.again);
    box.again = setTimeout(() => tryBook(box), 400);
  }

  document.addEventListener("keydown", (event) => {
    const box = event.target.closest?.(".call-trial");
    // A reader ends each barcode with Enter, which would save the profile.
    if (!box || event.key !== "Enter" || event.target.tagName !== "INPUT") return;
    event.preventDefault();
    scan(box);
  });
  document.addEventListener("click", (event) => {
    const box = event.target.closest?.(".call-trial button")?.closest(".call-trial");
    if (box) scan(box);
    else if (event.target.closest?.("[data-move]")) again(event.target.closest(".call-profile"));
  });
  document.addEventListener("input", (event) => {
    if (!event.target.closest?.(".call-trial")) again(event.target.closest?.(".call-profile"));
  });

  const open = () => document.querySelectorAll(".call-trial").forEach((box) => { box.hidden = false; });
  document.addEventListener("elzevir:navigate", open);
  open();
})();

// Other settings on the page can have unsaved edits.
document.addEventListener("submit", async (event) => {
  const form = event.target;
  if (!(form instanceof HTMLFormElement)) return;
  const panel = form.closest("#author-table");
  if (!panel) return;
  event.preventDefault();
  if (panel.hasAttribute("aria-busy")) return;
  const query = new URLSearchParams(new FormData(form));
  if (event.submitter?.name) query.set(event.submitter.name, event.submitter.value);
  const url = new URL(form.action);
  url.search = query;
  panel.setAttribute("aria-busy", "true");
  try {
    const response = await fetch(url, { redirect: "error" });
    if (!response.ok) throw new Error();
    const page = new DOMParser().parseFromString(await response.text(), "text/html");
    const next = page.getElementById("author-table");
    if (!next) throw new Error();
    panel.replaceWith(next);
    next.querySelector(".inspection-results").focus();
  } catch {
    panel.querySelector('[role="alert"]').hidden = false;
  } finally {
    panel.removeAttribute("aria-busy");
  }
});

// A proposed author table stays separate from the installed snapshot and profile drafts.
// Publishing goes through a review the server keeps: the browser holds only its token
// and sends the same file again (docs/specs/catalog/call-number.md, sections 10 and 19).
(() => {
  const checks = new WeakMap();
  const PAGE = "/equipe/admin/catalogo";
  // The revision keeps the address new: the same address with a fragment would only
  // scroll, leaving the version list of before the change on the screen.
  function changed(section, revision) {
    location.assign(PAGE + "?feito=tabela&section=" + encodeURIComponent(section) +
      "&revision=" + revision + "#author-table");
  }
  // A number rule made for another system is said beside the question, never decided here.
  function advise(box, text) {
    const note = box.querySelector("[data-misfit-text]");
    note.textContent = text ?? "";
    note.hidden = !text;
  }
  function clear(panel) {
    checks.get(panel)?.abort();
    checks.delete(panel);
    panel.querySelector("[role=status]").textContent = "";
    const results = panel.querySelector(".inspection-results");
    results.hidden = true;
    results.querySelector("[data-export]").onclick = null;
    results.querySelector("tbody").replaceChildren();
    results.querySelector("ul").replaceChildren();
    const publish = results.querySelector("[data-publish]");
    publish.hidden = true;
    publish.querySelector("[data-publish-go]").onclick = null;
  }
  function setFormat(panel, format) {
    const fields = panel.querySelector("fieldset:not([data-publication])");
    fields.hidden = fields.disabled = !format;
    const sheet = panel.querySelector("[name=sheet]");
    sheet.closest("label").hidden = sheet.disabled = format !== "xlsx";
    panel.querySelector("[name=encoding]").closest("label").hidden = format === "xlsx";
    const section = panel.querySelector("select[name=section]").value;
    const named = panel.querySelector("[name=new_section]");
    named.closest("label").hidden = named.disabled = section !== "+";
    const publication = panel.querySelector("[data-publication]");
    publication.hidden = publication.disabled = section === "@";
  }
  document.addEventListener("input", event => {
    const panel = event.target.closest("#table-preview");
    if (!panel) return;
    clear(panel);
    const format = panel.querySelector("[name=delimiter]");
    if (event.target.type === "file") {
      const filename = event.target.files[0]?.name.toLowerCase() ?? "";
      if (filename.endsWith(".xlsx")) format.value = "xlsx";
      else if (format.value === "xlsx") {
        format.value = filename.endsWith(".txt") ? "" : filename.endsWith(".tsv") ? "tab" : "comma";
      }
    }
    setFormat(panel, format.value);
  });
  document.addEventListener("reset", event => {
    const panel = event.target.closest("#table-preview");
    if (!panel) return;
    clear(panel);
    // The form's own values reset after this event.
    setTimeout(() => setFormat(panel, "comma"));
  });
  function show(panel, query, data, msg) {
    const results = panel.querySelector(".inspection-results");
    const counts = ["accepted", "rejected", "repeated", "conflicts"];
    if (query.has("section")) counts.push("added", "changed", "removed");
    const summary = counts.map(key => msg(key) + " " + data[key]);
    if (data.sheet) summary.unshift(msg("sheet-name") + " " + query.get("sheet") + "/" + data.sheets + " — " + data.sheet);
    if (data.numeric) summary.push(msg("numeric") + " (" + data.numeric + ")");
    results.querySelector("[data-counts]").textContent = summary.join(" · ");
    const impact = results.querySelector("[data-impact]");
    impact.hidden = !data.impact;
    impact.textContent = "";
    if (data.impact) {
      const names = data.impact.names;
      impact.textContent = names.length ? msg("profiles") + " " + names.length + " — " + names.join(" · ") : msg("unused");
    }
    const body = results.querySelector("tbody");
    for (const entry of data.sample) {
      const row = body.insertRow();
      for (const cell of entry) row.insertCell().textContent = cell;
    }
    for (const [line, kind, first] of data.issues.slice(0, 20)) {
      const li = document.createElement("li");
      li.textContent = line + " — " + msg(kind) + (first ? " (" + msg("first") + " " + first + ")" : "");
      results.querySelector("ul").append(li);
    }
    results.querySelector("[data-export]").onclick = () => {
      const report = { mapping: Object.fromEntries(query), ...data };
      const link = document.createElement("a");
      link.href = URL.createObjectURL(new Blob([JSON.stringify(report, null, 2)], { type: "application/json" }));
      link.download = "author-table-preview.json";
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    };
    results.hidden = false;
  }
  document.addEventListener("submit", async event => {
    const form = event.target;
    const panel = form.closest("#table-preview");
    if (!panel) return;
    event.preventDefault();
    clear(panel);
    const reviewing = event.submitter?.hasAttribute("data-review") ?? false;
    const msg = code => panel.querySelector('[data-code="' + code + '"]').textContent;
    const status = panel.querySelector("[role=status]");
    const file = form.querySelector("[type=file]").files[0];
    if (!file || file.size > 8388608) {
      status.textContent = msg("limit");
      return;
    }
    const query = new URLSearchParams(new FormData(form));
    if (query.has("sheet")) {
      query.delete("delimiter");
      query.set("encoding", "utf8");
    }
    if (!query.get("delimiter")) query.delete("delimiter");
    if (!query.get("paired")) query.delete("paired");
    if (query.get("section") === "@") query.delete("section");
    if (query.get("section") === "+") query.set("section", query.get("new_section") ?? "");
    query.delete("new_section");
    if (!reviewing) {
      query.delete("source");
      query.delete("edition");
      query.delete("system");
    }
    const action = reviewing ? event.submitter.formAction : form.action;
    const controller = new AbortController();
    checks.set(panel, controller);
    status.textContent = msg("reading");
    try {
      const response = await fetch(action + "?" + query, {
        method: "POST", body: file, signal: controller.signal, redirect: "error",
        headers: { "X-CSRF-Token": form.dataset.token, "Content-Type": "application/octet-stream" }
      });
      const json = [200, 409, 422].includes(response.status) ? await response.json() : null;
      if (controller.signal.aborted) return;
      if (!response.ok) {
        if (json && json.message) {
          status.textContent = json.message;
        } else if (json && json.sample) {
          show(panel, query, json, msg);
          status.textContent = msg("empty");
        } else {
          const [code, row] = Array.isArray(json) ? json : [response.status === 429 ? "busy" : "error"];
          status.textContent = msg(code) + (row ? " " + row : "");
        }
        status.focus();
        return;
      }
      const data = reviewing ? json.report : json;
      show(panel, query, data, msg);
      if (!reviewing) {
        status.textContent = msg(data.accepted ? "ready" : "empty");
        status.focus();
        return;
      }
      const section = query.get("section");
      const publish = panel.querySelector("[data-publish]");
      publish.querySelector("[data-publish-text]").textContent =
        msg("publish-confirm") + " — " + (section === "" ? msg("default-section") : section);
      advise(publish, json.warning);
      publish.hidden = false;
      publish.querySelector("[data-publish-cancel]").onclick = () => clear(panel);
      publish.querySelector("[data-publish-go]").onclick = async () => {
        publish.hidden = true;
        status.textContent = msg("publishing");
        try {
          const sent = await fetch(form.querySelector("[data-review]").formAction.replace(/revisao$/, "publicar") +
            "?token=" + encodeURIComponent(json.token), {
            method: "POST", body: file, redirect: "error",
            headers: { "X-CSRF-Token": form.dataset.token, "Content-Type": "application/octet-stream" }
          });
          if (sent.ok) {
            changed(section, (await sent.json()).revision);
            return;
          }
          const answer = [409, 422].includes(sent.status) ? await sent.json() : null;
          status.textContent = answer?.message ?? msg("error");
        } catch {
          status.textContent = msg("error");
        }
        status.focus();
      };
      status.textContent = msg("reviewed");
      publish.querySelector("[data-publish-go]").focus();
    } catch {
      if (!controller.signal.aborted) status.textContent = msg("error");
    }
  });
  // Selecting an earlier version again asks once, then names what the page showed.
  document.addEventListener("click", async event => {
    const list = event.target.closest(".table-versions");
    if (!list || event.target.tagName !== "BUTTON") return;
    const confirm = list.querySelector("[data-confirm]");
    const status = list.querySelector("[role=status]");
    const msg = code => list.querySelector('[data-code="' + code + '"]').textContent;
    if (event.target.hasAttribute("data-rollback")) {
      confirm.dataset.version = event.target.dataset.rollback;
      const text = confirm.querySelector("[data-confirm-text]");
      text.dataset.base ??= text.textContent;
      text.textContent = list.querySelector("thead th").textContent + " " +
        event.target.dataset.rollback + ": " + text.dataset.base;
      advise(confirm, event.target.dataset.misfit);
      confirm.hidden = false;
      status.textContent = "";
      confirm.querySelector("[data-go]").focus();
      return;
    }
    if (event.target.hasAttribute("data-cancel")) {
      confirm.hidden = true;
      list.querySelector('[data-rollback="' + confirm.dataset.version + '"]')?.focus();
      return;
    }
    if (!event.target.hasAttribute("data-go")) return;
    confirm.hidden = true;
    status.textContent = msg("working");
    const query = new URLSearchParams({
      section: list.dataset.versions, expected: list.dataset.expected,
      version: confirm.dataset.version, impact: list.dataset.impact
    });
    try {
      const response = await fetch(PAGE + "/tabela/reverter?" + query, {
        method: "POST", redirect: "error", headers: { "X-CSRF-Token": list.dataset.token }
      });
      if (response.ok) {
        changed(list.dataset.versions, (await response.json()).revision);
        return;
      }
      const answer = [409, 422].includes(response.status) ? await response.json() : null;
      status.textContent = answer?.message ?? msg("error");
    } catch {
      status.textContent = msg("error");
    }
    status.focus();
  });
})();

// Leaving a page with a notice's text typed or previewed but not saved, with a patron message
// not kept, or with one's own navigation changed, asks first
// (docs/specs/circulation/notices.md, item 51; docs/specs/circulation/patron-messages.md,
// item 2; docs/specs/interface/personal-navigation.md). The form being sent keeps its text; the
// others would lose theirs.
(() => {
  const forms = () => [...document.querySelectorAll("form[data-unsaved]")];
  let sent = null;
  const touched = field => {
    if (!field.matches("select")) return field.matches("input, textarea") &&
      (field.value !== field.defaultValue || field.checked !== field.defaultChecked);
    // Without a marked option, the browser starts at the first.
    return field.selectedIndex !== Math.max(0, [...field.options].findIndex(option => option.defaultSelected));
  };
  const changed = form => form.dataset.unsaved === "true" || [...form.elements].some(touched);
  window.elzevirUnsaved = () => forms().some(changed);
  // On the window, after the page itself had its chance to keep the form from being sent.
  window.addEventListener("submit", event => {
    if (!event.defaultPrevented && forms().includes(event.target)) sent = event.target;
  });
  window.addEventListener("beforeunload", event => {
    const leaving = sent;
    sent = null;
    if (forms().some(form => form !== leaving && changed(form))) event.preventDefault();
  });
})();

// Enter in a field that belongs to a button other than the first of its form presses that
// button (docs/specs/catalog/copy-cataloging.md, item 5a).
document.addEventListener("keydown", event => {
  if (event.key !== "Enter" || event.isComposing || !event.target.matches?.("input[data-enter]")) return;
  event.preventDefault();
  document.getElementById(event.target.dataset.enter)?.click();
});

// The hold queue of a title (docs/specs/circulation/holds.md, item 60): Alt+Up and Alt+Down
// take the hold chosen one row up or down and fill in the new position. Nothing is saved
// until the reason is written and the form sent; choosing another hold puts the rows back.
(() => {
  "use strict";
  const form = document.querySelector("form[data-hold-queue]");
  const body = form?.querySelector("tbody");
  const field = form?.elements.namedItem("posicao");
  const said = form?.querySelector("[data-queue-said]");
  if (!body || !field || !said) return;
  const radioOf = row => row.querySelector("input[name=reserva]");
  const saved = [...body.rows];
  const positions = saved.map(row => radioOf(row).dataset.position);
  let preview = "";
  const number = () => [...body.rows].forEach((row, at) => { row.cells[1].textContent = positions[at]; });

  form.addEventListener("change", event => {
    if (event.target.name !== "reserva" || !preview) return;
    body.append(...saved);
    number();
    if (field.value === preview) field.value = "";
    preview = "";
    said.textContent = "";
    event.target.focus();
  });

  form.addEventListener("keydown", event => {
    if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    const radio = event.target;
    if (radio.name !== "reserva") return;
    event.preventDefault();
    radio.checked = true;
    const row = radio.closest("tr");
    const other = event.key === "ArrowUp" ? row.previousElementSibling : row.nextElementSibling;
    if (!other) return;
    if (event.key === "ArrowUp") other.before(row);
    else other.after(row);
    number();
    radio.focus();
    const to = positions[[...body.rows].indexOf(row)];
    preview = to === radio.dataset.position ? "" : to;
    field.value = preview;
    said.textContent = preview && said.dataset.text.replace("{position}", to);
  });
})();

// A field the browser refuses inside a folded part opens it, or the form would not send and
// nothing would say why (docs/specs/circulation/patron-form.md, item 13).
document.addEventListener("invalid", (event) => {
  const part = event.target.closest("details:not([open])");
  if (part) part.open = true;
}, true);

// A part of the page that the server did not finish (503): htmx would leave the screen as it
// was, and nobody would know (docs/specs/operations/system-health.md, item 16). The focus
// stays where it is, so that the next barcode is not lost; the alert is read aloud.
(() => {
  "use strict";
  const clear = () => document.querySelector("[data-server-busy]")?.remove();
  document.addEventListener("htmx:responseError", (event) => {
    const { status, responseText } = event.detail.xhr;
    if (status !== 503) return;
    const said = new DOMParser().parseFromString(responseText, "text/html").querySelector("[role=alert]");
    if (!said) return;
    clear();
    const notice = document.createElement("p");
    notice.className = said.className;
    notice.dataset.serverBusy = "";
    notice.setAttribute("role", "alert");
    notice.textContent = said.textContent;
    (document.querySelector("dialog[open]") ?? document.querySelector("main"))?.prepend(notice);
    notice.scrollIntoView({ block: "nearest" });
  });
  document.addEventListener("htmx:afterOnLoad", (event) => {
    if (event.detail.xhr.status < 400) clear();
  });
})();

// A list that is whole on its page says how many lines it has and is sorted by any heading
// (docs/specs/interface/interaction-patterns.md, 1.1). A list in pages, or one the server sorts,
// is left as it is. A table whose order means something (data-fixed-order) says that order in
// its place, and a table to fill in keeps the order of its fields. The order chosen stays in the
// address.
(() => {
  "use strict";
  const FEWEST = 10;
  const PARAM = "por";
  const plain = text => text.replace(/[\u2066-\u2069]/g, "").replace(/\s+/g, " ").trim();
  const language = document.documentElement.lang;
  const collator = new Intl.Collator(language, {numeric: true, sensitivity: "base"});
  const decimal = new Intl.NumberFormat(language).formatToParts(1.5).find(part => part.type === "decimal").value;
  const dayFirst = new Intl.DateTimeFormat(language).formatToParts(new Date(0))[0].type === "day";
  const dated = text => {
    const [, a, b, year, rest] = text.match(/^(\d{1,2})\/(\d{1,2})\/(\d{4})(.*)$/) ?? [];
    if (!year) return null;
    const [day, month] = dayFirst ? [a, b] : [b, a];
    return `${year}-${month.padStart(2, "0")}-${day.padStart(2, "0")}${rest}`;
  };
  const numbered = text => {
    const digits = text.match(/^(?:[A-Z$€£]{1,3}\s?)?(-?[\d.,\s]*\d)\s?%?$/)?.[1];
    if (!digits) return null;
    const value = Number([...digits].filter(mark => /[\d-]/.test(mark) || mark === decimal).join("").replace(decimal, "."));
    return Number.isNaN(value) ? null : value;
  };
  const textOf = (row, at) => {
    const cell = row.cells[at];
    if (!cell) return "";
    // A name to change in its own line is sorted by what is written, not by its button.
    const written = cell.querySelector("input[type=text]")?.value.trim();
    return written ?? cell.querySelector("time[datetime]")?.dateTime ?? plain(cell.textContent);
  };
  // The empty ones stay last both ways.
  const sort = (table, at, down) => {
    const body = table.tBodies[0];
    const texts = new Map([...body.rows].map(row => [row, textOf(row, at)]));
    const filled = [...texts].filter(([, text]) => text !== "");
    const read = [dated, numbered].find(kind => filled.every(([, text]) => kind(text) !== null)) ?? (text => text);
    const keys = new Map(filled.map(([row, text]) => [row, read(text)]));
    const compare = ([, a], [, b]) => (typeof a === "number" ? a - b : collator.compare(a, b)) * (down ? -1 : 1);
    const empty = [...texts].filter(([, text]) => text === "").map(([row]) => row);
    body.append(...[...keys].sort(compare).map(([row]) => row), ...empty);
    [...table.tHead.rows[0].cells].forEach((cell, index) => {
      if (index === at) cell.setAttribute("aria-sort", down ? "descending" : "ascending");
      else cell.removeAttribute("aria-sort");
    });
  };
  const whole = table => table.tHead?.rows.length === 1 && table.tBodies.length === 1 &&
    table.tBodies[0].rows.length >= FEWEST &&
    !table.matches("[role=grid]") && !table.closest("form[data-hold-queue], dialog, .report-table") &&
    !table.querySelector("[colspan], [rowspan], [aria-sort]");
  const FILLED = ["input[type=text]", "input[type=number]", "input[type=time]", "select"].map(field => `tbody ${field}`).join();
  const toFill = table => table.closest("form") !== null && table.querySelector(FILLED) !== null;
  const start = () => {
    const words = document.querySelector("body > header.staff-bar")?.dataset;
    const main = document.querySelector("main");
    if (!words?.listTotal || !main) return;
    const say = (list, count, order) => {
      const total = document.createElement("p");
      total.className = "muted list-total";
      total.textContent = `${words.listTotal}: ${count.toLocaleString(language)}`;
      if (order) {
        const said = document.createElement("span");
        said.dataset.order = "";
        said.textContent = order;
        total.append(" · ", said);
      }
      list.before(total);
    };
    // A register written as a list or as forms, whose last one may be there to add another.
    for (const list of main.querySelectorAll("[data-listed]")) {
      const lines = list.querySelectorAll(":scope > :not(.registry-new)").length;
      if (lines >= FEWEST && !list.dataset.sorts) {
        list.dataset.sorts = "true";
        say(list, lines, list.dataset.listed);
      }
    }
    if (main.querySelector("a[rel=next], a[rel=prev], [data-order]:not(.list-total *), [name=ordem]")) return;
    const address = new URL(location.href);
    const [wanted, column] = (address.searchParams.get(PARAM) ?? "").split(".").map(Number);
    [...main.querySelectorAll("table")].forEach((table, place) => {
      const fixed = table.dataset.fixedOrder;
      if (!whole(table) || table.dataset.sorts || (!fixed && toFill(table))) return;
      table.dataset.sorts = "true";
      if (!fixed) [...table.tHead.rows[0].cells].forEach((cell, at) => {
        if (plain(cell.textContent) === "" || cell.querySelector("a, button, input")) return;
        if ([...table.tBodies[0].rows].every(row => textOf(row, at) === "")) return;
        const button = document.createElement("button");
        button.type = "button";
        button.className = "sort-heading";
        button.title = words.listSort;
        button.append(...cell.childNodes);
        cell.append(button);
        button.addEventListener("click", () => {
          const down = cell.getAttribute("aria-sort") === "ascending";
          sort(table, at, down);
          address.searchParams.set(PARAM, `${place}.${down ? "-" : ""}${at + 1}`);
          history.replaceState(history.state, "", address);
        });
      });
      say(table, table.tBodies[0].rows.length, fixed);
      if (wanted === place && column && table.tHead.rows[0].cells[Math.abs(column) - 1]?.querySelector(".sort-heading")) {
        sort(table, Math.abs(column) - 1, column < 0);
      }
    });
  };
  document.addEventListener("elzevir:navigate", start);
  start();
})();

// The form of a new patron follows the category (docs/specs/circulation/patron-form.md, item
// 27). With the mouse it changes at once; with the keyboard, on leaving the field, because
// each arrow already chooses.
(() => {
  const select = document.querySelector("select[data-category-form]");
  if (!(select instanceof HTMLSelectElement)) return;
  const drawn = select.value;
  let typing = false;
  const redraw = () => {
    if (select.value === drawn) return;
    select.form.requestSubmit(select.form.querySelector('button[value="choose-category"]'));
  };
  select.addEventListener("keydown", () => { typing = true; });
  select.addEventListener("pointerdown", () => { typing = false; });
  select.addEventListener("change", () => { if (!typing) redraw(); });
  select.addEventListener("focusout", redraw);
})();

// A form with something typed and not saved asks before the page is left
// (docs/specs/catalog/authorities.md, item 110). One shown again with a refusal still holds
// what was typed.
(() => {
  const form = document.querySelector("form[data-leave-warning]");
  if (!(form instanceof HTMLFormElement)) return;
  let typed = form.dataset.leaveWarning === "typed";
  form.addEventListener("input", () => { typed = true; });
  form.addEventListener("submit", () => { typed = false; });
  window.addEventListener("beforeunload", (event) => {
    if (typed) event.preventDefault();
  });
  form.querySelector('[aria-invalid="true"]')?.focus();
})();
