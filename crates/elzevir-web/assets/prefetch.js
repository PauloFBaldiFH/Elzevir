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
  const fullPage = 'main script, .wall, form[data-unsaved], form[data-warn-unsaved], script[src*="elzevir-catalog.js"], script[src*="elzevir-import.js"], script[src*="elzevir-reports.js"], script[src*="elzevir-pages.js"], script[src*="elzevir-markdown.js"], script[src*="elzevir-shelf.js"], script[src*="elzevir-items.js"]';
  async function navigate(url, push) {
    navigation?.abort();
    const reuse = pending?.url === url ? pending : null;
    if (reuse) pending = null;
    cancelHover();
    const controller = navigation = reuse?.controller ?? new AbortController();
    try {
      const html = cached(url) ?? await (reuse?.promise ?? load(url, controller));
      if (controller.signal.aborted) return;
      const page = new DOMParser().parseFromString(html, "text/html");
      const main = page.querySelector("main"), header = page.querySelector("body > header");
      const oldHeader = document.querySelector("body > header");
      if (!main || !header || !oldHeader || !page.title || page.querySelector(fullPage) ||
          document.querySelector(fullPage) || page.documentElement.lang !== document.documentElement.lang ||
          header.matches(".staff-bar") !== oldHeader.matches(".staff-bar")) throw Error("Full page required");
      if (push) history.pushState({elzevir: true}, "", url);
      document.title = page.title;
      document.querySelector("main").replaceWith(main);
      oldHeader.replaceWith(header);
      window.htmx?.process(header);
      window.htmx?.process(main);
      window.scrollTo(0, 0);
      document.dispatchEvent(new CustomEvent("elzevir:navigate", {detail: {url}}));
    } catch {
      if (!controller.signal.aborted) window.location.href = url;
    }
  }
  document.addEventListener("click", e => {
    const link = e.target.closest?.("a[href]");
    if (e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey ||
        !eligible(link) || mutations || document.querySelector(fullPage)) return;
    e.preventDefault();
    navigate(link.href, true);
  });
  history.replaceState({...history.state, elzevir: true}, "");
  window.addEventListener("popstate", e => {
    if (e.state?.elzevir && !location.hash) navigate(location.href, false);
    else navigation?.abort();
  });
})();

// A form marked data-warn-unsaved asks before the page is left with what was typed in it
// (interaction patterns, "form with unsaved changes"). The value "typed" says the server gave
// back a form it refused, whose fields hold what was typed already.
(() => {
  "use strict";
  let sending = null;
  const changed = field => {
    if (field instanceof HTMLSelectElement) {
      return [...field.options].some(option => option.selected && !option.defaultSelected && option.index > 0);
    }
    if (field.type === "checkbox" || field.type === "radio") return field.checked !== field.defaultChecked;
    return field.type !== "hidden" && "defaultValue" in field && field.value !== field.defaultValue;
  };
  document.addEventListener("submit", (event) => { sending = event.target; });
  window.addEventListener("pageshow", () => { sending = null; });
  window.addEventListener("beforeunload", (event) => {
    const lost = [...document.querySelectorAll("form[data-warn-unsaved]")].some(form =>
      form !== sending && (form.dataset.warnUnsaved === "typed" || [...form.elements].some(changed)));
    if (!lost) return;
    event.preventDefault();
    // Older browsers show the prompt only when a value is returned.
    event.returnValue = "";
  });
})();
