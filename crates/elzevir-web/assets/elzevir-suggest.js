// SPDX-License-Identifier: GPL-3.0-or-later
// Suggestions while someone types (docs/specs/interface/bar-suggestions.md), under any field
// that says where to ask for them in `data-suggest`: the top bar's, the OPAC's and the search of patrons.
// They never touch the text, the focus or what Enter does: only an arrow key marks a
// suggestion, and any other key of the text takes the mark away, so a barcode reader, which
// types and presses Enter, always sends its reading.
(() => {
  "use strict";
  const SHORTEST = 3;
  // A pause in the typing. A barcode reader ends its reading long before it.
  const PAUSE = 180;
  let timer = 0;
  let asking = null;
  let marked = -1;
  // The field of the list, one at a time: leaving it closes the list.
  let current = null;

  const suggests = (target) => target instanceof HTMLInputElement && target.dataset.suggest !== undefined;
  const field = () => current;
  const holderOf = (input) => input?.closest(".search-field, .suggest-box");
  const list = () => document.getElementById("bar-suggestions");
  const options = () => [...(list()?.querySelectorAll('[role="option"]') ?? [])];
  const scope = () => document.querySelector('.topbar input[name="escopo"]:checked')?.value ?? "";
  // The bar suggests in some scopes only; the server answers nothing for the others.
  const inScope = (input) => {
    const scopes = input.dataset.suggestScopes;
    return scopes === undefined || scopes.split(" ").includes(scope());
  };

  const announce = (text) => {
    let region = document.getElementById("bar-suggestions-said");
    if (!region) {
      region = document.createElement("p");
      region.id = "bar-suggestions-said";
      region.className = "visually-hidden";
      region.setAttribute("role", "status");
    }
    const holder = holderOf(field());
    if (holder && region.parentElement !== holder) holder.append(region);
    region.textContent = text;
  };
  const mark = (place) => {
    marked = place;
    options().forEach((option, index) => {
      option.setAttribute("aria-selected", String(index === place));
      if (index === place) option.scrollIntoView({ block: "nearest" });
    });
    const option = options()[place];
    if (option) field()?.setAttribute("aria-activedescendant", option.id);
    else field()?.removeAttribute("aria-activedescendant");
  };
  // Closes the list and forgets the question still on its way.
  const close = () => {
    clearTimeout(timer);
    asking?.abort();
    asking = null;
    marked = -1;
    list()?.remove();
    const input = field();
    input?.removeAttribute("aria-activedescendant");
    if (input?.hasAttribute("aria-expanded")) input.setAttribute("aria-expanded", "false");
    if (document.getElementById("bar-suggestions-said")?.textContent) announce("");
  };
  const show = (html) => {
    const input = field();
    const holder = document.createElement("template");
    holder.innerHTML = html.trim();
    const drawn = holder.content.firstElementChild;
    if (!input || !drawn) return;
    input.setAttribute("role", "combobox");
    input.setAttribute("aria-autocomplete", "list");
    input.setAttribute("aria-controls", "bar-suggestions");
    input.setAttribute("aria-expanded", "true");
    holderOf(input)?.append(drawn);
    announce(drawn.dataset.announced ?? "");
  };

  const ask = async (input, text) => {
    const request = new AbortController();
    asking = request;
    try {
      const asked = new URLSearchParams({ q: text });
      if (input.dataset.suggestScopes !== undefined) asked.set("escopo", scope());
      const response = await fetch(`${input.dataset.suggest}?${asked}`, {
        credentials: "same-origin",
        signal: request.signal,
      });
      const html = response.status === 200 ? await response.text() : "";
      // Only the answer to what is in the field now counts.
      if (asking !== request || document.activeElement !== input) return;
      close();
      if (html) show(html);
    } catch {
      // The search still works without its suggestions.
      if (asking === request) close();
    }
  };

  document.addEventListener("input", (event) => {
    const input = event.target;
    if (!suggests(input)) return;
    if (current !== input) {
      close();
      current = input;
    }
    clearTimeout(timer);
    asking?.abort();
    asking = null;
    // What was marked answered another text.
    if (marked >= 0) mark(-1);
    const text = input.value.trim();
    if (!inScope(input) || [...text].length < SHORTEST || !/\p{L}/u.test(text)) {
      close();
      return;
    }
    if (!event.isComposing) timer = setTimeout(() => ask(input, text), PAUSE);
  });
  // Before the other keys of the page: the list, when it is there, is what Esc closes first.
  window.addEventListener(
    "keydown",
    (event) => {
      if (!suggests(event.target) || event.target !== current) return;
      if (event.key === "Enter") {
        const chosen = options()[marked];
        close();
        if (!chosen || event.isComposing) return;
        event.preventDefault();
        window.location.assign(chosen.href);
        return;
      }
      const found = options();
      if (found.length === 0 || event.altKey || event.ctrlKey || event.metaKey) return;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        // The arrows also walk the list of patrons below, which waits while this one is open.
        event.preventDefault();
        event.stopImmediatePropagation();
        // The place after the last is the text itself, with nothing marked.
        const places = found.length + 1;
        const next = (marked + 1 + (event.key === "ArrowDown" ? 1 : places - 1)) % places;
        mark(next - 1);
      } else if (event.key === "Escape") {
        event.preventDefault();
        event.stopImmediatePropagation();
        close();
      } else if (event.key.length === 1 && marked >= 0) {
        mark(-1);
      }
    },
    true,
  );
  // A press on a suggestion keeps the focus in the field until the click follows it.
  document.addEventListener("mousedown", (event) => {
    if (event.target instanceof Element && event.target.closest("#bar-suggestions")) event.preventDefault();
  });
  document.addEventListener("focusout", (event) => {
    if (current && event.target === current) close();
  });
  document.addEventListener("submit", (event) => {
    if (event.target instanceof Element && event.target.contains(current)) close();
  });
  document.addEventListener("change", (event) => {
    if (event.target instanceof HTMLInputElement && event.target.name === "escopo") close();
  });
  // A page the browser kept comes back without the list of when it was left.
  window.addEventListener("pagehide", close);
})();
