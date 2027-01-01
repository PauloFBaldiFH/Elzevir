// SPDX-License-Identifier: GPL-3.0-or-later
(() => {
  const prefetchCache = new Map();
  const nativeFetch = window.fetch.bind(window);
  const mutates = method => /^(POST|PUT|PATCH|DELETE)$/i.test(method);
  let timer, hovered, pending, navigation, mutations = 0;
  function cancelHover() {
    clearTimeout(timer);
    pending?.controller.abort();
    pending = hovered = null;
  }
  function invalidate() {
    prefetchCache.clear();
    cancelHover();
    navigation?.abort();
  }
  window.fetch = async (input, init) => {
    if (!mutates(init?.method ?? input?.method)) return nativeFetch(input, init);
    mutations++;
    invalidate();
    try { return await nativeFetch(input, init); }
    finally { mutations--; invalidate(); }
  };
  document.addEventListener("submit", invalidate, true);
  document.addEventListener("htmx:beforeRequest", e => {
    if (mutates(e.detail.requestConfig.verb)) invalidate();
  });
  document.addEventListener("htmx:afterRequest", e => {
    if (mutates(e.detail.requestConfig.verb)) invalidate();
  });
  window.addEventListener("pagehide", invalidate);

  function eligible(link) {
    if (!(link instanceof HTMLAnchorElement) || !link.hasAttribute("href") ||
        link.closest("[data-no-prefetch], [hx-get], [hx-post], [hx-boost=true]") ||
        link.hasAttribute("download") || (link.target && link.target !== "_self") ||
        link.origin !== location.origin || !/^https?:$/.test(link.protocol) ||
        link.href.includes("#") ||
        // Opening a patron is recorded and makes them the one being served: a pointer that
        // only passes over the link must not do it.
        /^\/equipe\/(leitores\/\d+|atendimento)(\/|$)/.test(link.pathname) ||
        /\/(logout|sair)(\/|$)/i.test(link.pathname)) return false;
    return true;
  }
  function cached(url) {
    const entry = prefetchCache.get(url);
    prefetchCache.delete(url);
    if (entry && Date.now() < entry.expires) {
      prefetchCache.set(url, entry);
      return entry.html;
    }
  }
  async function load(url, controller) {
    const response = await nativeFetch(url, {signal: controller.signal, mode: "same-origin",
      redirect: "error", cache: "no-store", headers: {Accept: "text/html"}});
    if (!response.ok || !/^text\/html\b/i.test(response.headers.get("content-type")) ||
        /attachment/i.test(response.headers.get("content-disposition"))) throw Error("Expected HTML");
    const html = await response.text();
    if (!controller.signal.aborted && !mutations && !/no-store/i.test(response.headers.get("cache-control"))) {
      prefetchCache.set(url, {html, expires: Date.now() + 20000});
      if (prefetchCache.size > 40) prefetchCache.delete(prefetchCache.keys().next().value);
    }
    return html;
  }
  document.addEventListener("pointerenter", ({target}) => {
    if (!eligible(target) || navigator.connection?.saveData || mutations) return;
    cancelHover();
    hovered = target;
    const url = target.href;
    timer = setTimeout(() => {
      if (cached(url) !== undefined) return;
      const controller = new AbortController();
      const promise = load(url, controller);
      promise.catch(() => {}); // A speculative failure leaves native navigation available.
      pending = {url, controller, promise};
    }, 65);
  }, true);
  document.addEventListener("pointerleave", ({target}) => {
    if (target === hovered) cancelHover();
  }, true);

  // Pages with document-lifetime editors or embedded scripts need a fresh script context, and
  // a form that warns before losing what was typed needs a real navigation to be asked.
  const ownContext = '.wall, form[data-unsaved]';
  const fullPage = 'main script, form[data-warn-unsaved], script[src*="elzevir-catalog.js"], script[src*="elzevir-import.js"], script[src*="elzevir-reports.js"], script[src*="elzevir-pages.js"], script[src*="elzevir-markdown.js"], script[src*="elzevir-shelf.js"], script[src*="elzevir-items.js"]';
  const needsFullPage = () => document.querySelector(`${fullPage}, ${ownContext}`) || window.elzevirTyped?.();
  // Puts the page of `html` in the place of this one; throws when it needs to load whole. A
  // `desk` answers a reading with the same screen, whose script starts again by the event.
  function show(html, url, push, desk = false) {
    const page = new DOMParser().parseFromString(html, "text/html");
    const main = page.querySelector("main"), header = page.querySelector("body > header");
    const oldHeader = document.querySelector("body > header");
    if (!main || !header || !oldHeader || !page.title || page.querySelector(fullPage) ||
        (desk ? window.elzevirTyped?.() : needsFullPage() || page.querySelector(ownContext)) || page.documentElement.lang !== document.documentElement.lang ||
        header.matches(".staff-bar") !== oldHeader.matches(".staff-bar")) throw Error("Full page required");
    if (push) history.pushState({elzevir: true}, "", url);
    document.title = page.title;
    document.querySelector("main").replaceWith(main);
    oldHeader.replaceWith(header);
    window.htmx?.process(header);
    window.htmx?.process(main);
    window.scrollTo(0, 0);
    document.dispatchEvent(new CustomEvent("elzevir:navigate", {detail: {url}}));
  }
  // The desks show the answer to a reading the same way (elzevir-staff.js, operating by code).
  window.elzevirShow = show;
  async function navigate(url, push) {
    navigation?.abort();
    const reuse = pending?.url === url ? pending : null;
    if (reuse) pending = null;
    cancelHover();
    const controller = navigation = reuse?.controller ?? new AbortController();
    try {
      const html = cached(url) ?? await (reuse?.promise ?? load(url, controller));
      if (controller.signal.aborted) return;
      show(html, url, push);
    } catch {
      if (!controller.signal.aborted) window.location.href = url;
    }
  }
  document.addEventListener("click", e => {
    const link = e.target.closest?.("a[href]");
    if (e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey ||
        !eligible(link) || mutations || needsFullPage()) return;
    e.preventDefault();
    navigate(link.href, true);
  });
  history.replaceState({...history.state, elzevir: true}, "");
  window.addEventListener("popstate", e => {
    if (e.state?.elzevir && !location.hash) navigate(location.href, false);
    else navigation?.abort();
  });
})();

// Every staff page starts with the focus somewhere (interaction patterns, keyboard grammar,
// rule 5): what the page asks for; else the field or the message that says what was refused or
// done; else the part marked data-start; else, on an operation, its first field; else the heading,
// from which Tab enters the page and the letters of the screen still work.
(() => {
  "use strict";
  const inSight = element => element.checkVisibility({visibilityProperty: true});
  const first = selector => [...document.querySelectorAll(selector)].find(inSight);
  const typing = ["text", "search", "number", "email", "url", "tel", "date", "password"]
    .map(type => `main form input[type=${type}]:not([readonly], :disabled)`)
    .concat("main form input:not([type], [readonly], :disabled)", "main form textarea:not([readonly], :disabled)").join();
  const start = () => {
    const header = document.querySelector("body > header.staff-bar");
    if (!header || document.activeElement !== document.body) return;
    const said = [...document.querySelectorAll('main [role="alert"], main [role="status"].codes-alert')]
      .find(message => inSight(message) && message.textContent.trim() !== "");
    // An address with a fragment starts at that part; the catalog opens its families itself.
    const part = document.querySelector("main :target:not(#families, #families *)");
    if (location.hash && !part) return;
    const chosen = part ?? first("[autofocus]") ?? first('main [aria-invalid="true"]') ?? said ??
      first("main [data-start]") ?? (header.matches("[data-operation]") ? first(typing) : null) ?? first("main h1");
    if (!chosen) return;
    // Except from a refusal or where the person types, a script that is ready later and has a
    // better place may take the focus.
    if (!chosen.matches('[autofocus], [aria-invalid="true"], [role="alert"]')) {
      chosen.dataset.started = "";
      chosen.addEventListener("input", () => { delete chosen.dataset.started; }, {once: true});
    }
    if (chosen.tabIndex < 0) chosen.tabIndex = -1;
    chosen.focus({preventScroll: chosen === part || chosen.matches("h1")});
  };
  // After the scripts of the page, which may give the focus themselves.
  if (document.readyState === "complete") setTimeout(start);
  else window.addEventListener("load", () => setTimeout(start));
  document.addEventListener("elzevir:navigate", () => setTimeout(start));
})();

// A form of the staff interface already on its way is not sent again (interaction patterns, 1.10, item 6):
// a second click, or a second Enter, would write the same thing twice. Only the same content is
// refused: a form that says something else by then is another operation. It may be sent again when
// the page comes back, when Esc stops the browser, when what came was a file, and, were nothing to
// tell so, after half a minute. A desk that reads codes keeps each reading itself.
(() => {
  "use strict";
  const LONGEST_MS = 30000;
  const FILE_CAME = "elzevir_file_came=";
  let going = new WeakMap();
  const busy = new Set();
  const free = () => {
    going = new WeakMap();
    for (const button of busy) button.removeAttribute("aria-busy");
    busy.clear();
  };
  const fileCame = () => document.cookie.split("; ").some(cookie => cookie.startsWith(FILE_CAME));
  const forgetFile = () => { document.cookie = `${FILE_CAME}; Path=/equipe; Max-Age=0; SameSite=Strict`; };
  const said = (form, button, name) => button?.getAttribute(`form${name}`) ?? form.getAttribute(name);
  // Read from the fields: building a FormData would tell the page's scripts that the form leaves.
  const content = (form, button) => JSON.stringify([
    said(form, button, "action"), button?.name, button?.value,
    ...[...form.elements].filter(field => field.name && !field.disabled && !field.matches("button, fieldset, output")).map(field => [
      field.name,
      field.matches("select") ? [...field.selectedOptions].map(option => option.value)
        : field.type === "file" ? [...field.files].map(file => [file.name, file.size, file.lastModified])
          : field.matches("[type=checkbox], [type=radio]") ? field.checked && field.value : field.value,
    ]),
  ]);
  // On the window, after the page had its chance to keep the form from being sent.
  window.addEventListener("submit", event => {
    const form = event.target, button = event.submitter;
    if (event.defaultPrevented || !document.querySelector("body > header.staff-bar") ||
        said(form, button, "method")?.toLowerCase() !== "post" ||
        !["", "_self", undefined].includes(said(form, button, "target") ?? undefined) ||
        form.querySelector("input[data-scan]")) return;
    const what = content(form, button), before = going.get(form);
    if (before?.what === what && Date.now() - before.at < LONGEST_MS && !fileCame()) {
      event.preventDefault();
      event.stopImmediatePropagation();
      return;
    }
    forgetFile();
    going.set(form, {what, at: Date.now()});
    if (!button) return;
    button.setAttribute("aria-busy", "true");
    busy.add(button);
    setTimeout(() => { button.removeAttribute("aria-busy"); }, LONGEST_MS);
  });
  window.addEventListener("pageshow", free);
  window.addEventListener("keydown", event => { if (event.key === "Escape") free(); });
})();

// A form asks before the page is left with what was typed in it (interaction patterns, "form
// with unsaved changes"). Every form of the staff interface that writes and has more than one
// field does, from the first thing typed. A form marked data-warn-unsaved does so whatever its
// size, and the value "typed" says the server gave back a form it refused, whose fields hold
// what was typed already. A form marked data-unsaved asks by a script of its own, and one marked
// data-keeps-nothing has nothing worth asking for.
(() => {
  "use strict";
  let sending = null;
  const typed = new WeakSet();
  const changed = field => {
    if (field instanceof HTMLSelectElement) {
      return [...field.options].some(option => option.selected && !option.defaultSelected && option.index > 0);
    }
    if (field.type === "checkbox" || field.type === "radio") return field.checked !== field.defaultChecked;
    return field.type !== "hidden" && "defaultValue" in field && field.value !== field.defaultValue;
  };
  const written = field => !field.disabled && !field.readOnly && field.matches("input, select, textarea") &&
    !["hidden", "submit", "button", "reset", "image"].includes(field.type);
  const asks = form => form.getAttribute("method")?.toLowerCase() === "post" &&
    !form.matches("[data-unsaved], [data-warn-unsaved], [data-keeps-nothing], [hx-post]") &&
    // The record's own page saves block by block, by its script, which asks for itself.
    !document.querySelector('script[src*="elzevir-catalog.js"]') &&
    form.closest("main") !== null && document.querySelector("body > header.staff-bar") !== null &&
    [...form.elements].filter(written).length > 1;
  const lost = form => form !== sending && (form.dataset.warnUnsaved === "typed" ||
    ((form.hasAttribute("data-warn-unsaved") || (typed.has(form) && asks(form))) && [...form.elements].some(changed)));
  const anyLost = (but) => [...document.forms].some(form => form !== but && lost(form));
  // A link of this page then loads the next one whole, so that the browser asks.
  window.elzevirTyped = anyLost;
  for (const kind of ["input", "change"]) {
    document.addEventListener(kind, event => {
      if (!event.target.form) return;
      typed.add(event.target.form);
      // What the form sent was a file to keep: the page stayed, and is being typed in again.
      if (event.target.form === sending) sending = null;
    }, true);
  }
  // On the window, after the page had its chance to keep the form from being sent: a script that
  // does so takes what was typed, and sends it itself.
  window.addEventListener("submit", event => {
    if (event.defaultPrevented) typed.delete(event.target);
    else sending = event.target;
  });
  window.addEventListener("pageshow", () => { sending = null; });
  window.addEventListener("beforeunload", event => {
    if (!anyLost()) return;
    event.preventDefault();
    // Older browsers show the prompt only when a value is returned.
    event.returnValue = "";
  });
})();
