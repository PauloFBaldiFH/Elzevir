// SPDX-License-Identifier: GPL-3.0-or-later
// Receiving serial issues by their covers (docs/specs/serials/receiving.md, items 38 and
// 41 to 44). Each reading leaves the field at once and is sent in the order read; its answer
// is one line, the newest on top. A choice left open is answered with the arrows and
// Enter, and the next reading dismisses it. Without this script the same form answers
// with a page per reading.
(() => {
  "use strict";
  const formOf = (target) =>
    target instanceof Element ? target.closest("form.cover-form") : null;
  const box = () => document.getElementById("cover-results");
  const choice = () => document.getElementById("cover-choice");
  const pending = [];
  let sending = false;
  // The line that waits for the choice shown.
  let asked = null;

  const count = () => {
    const results = box();
    const label = document.getElementById("cover-count");
    if (!results || !label) return;
    const of = (outcome) =>
      String(results.querySelectorAll(`.strip-lines > li[data-outcome="${outcome}"]`).length);
    label.textContent = (results.dataset.count ?? "")
      .replace("{done}", of("done"))
      .replace("{asking}", of("asking"))
      .replace("{refused}", of("refused"));
  };
  const show = (line) => {
    const results = box();
    if (!results) return;
    results.querySelector(".strip-lines")?.prepend(line);
    results.hidden = false;
    count();
  };
  const failed = (code) => {
    const line = document.createElement("li");
    line.className = "strip-line cover-line";
    line.dataset.outcome = "refused";
    line.textContent = `✕ ${(box()?.dataset.failed ?? "").replace("{code}", code)}`;
    return line;
  };
  const dismiss = () => {
    const open = choice();
    open?.remove();
    asked = null;
    return Boolean(open);
  };

  const send = async (form) => {
    if (sending) return;
    sending = true;
    while (pending.length > 0) {
      const { fields, code, answers } = pending.shift();
      let line = null;
      let open = null;
      try {
        const response = await fetch(form.action, {
          method: "POST",
          body: new URLSearchParams(fields),
          credentials: "same-origin",
          headers: { "HX-Request": "true" },
        });
        const holder = document.createElement("template");
        holder.innerHTML = await response.text();
        if (response.ok) {
          line = holder.content.querySelector("li.cover-line");
          open = holder.content.querySelector("fieldset.cover-choice");
        }
      } catch {
        // The line below says that the server did not answer.
      }
      // The answer to a choice takes the place of the line that asked for it.
      if (line) answers?.remove();
      dismiss();
      show(line ?? failed(code));
      // With another cover already read, the choice is left for later.
      if (open && pending.length === 0) {
        asked = line;
        form.append(open);
      }
    }
    sending = false;
  };

  document.addEventListener("submit", (event) => {
    const form = formOf(event.target);
    const input = form?.querySelector("#cover-code");
    if (!(input instanceof HTMLInputElement)) return;
    event.preventDefault();
    const supplement = form.querySelector("#cover-supplement");
    // A cover read while the supplement's number has the focus is a reading all the same.
    const code = input.value.trim() || (supplement?.value.match(/977\d{10}[\s\d]*$/)?.[0] ?? "").trim();
    const csrf = form.querySelector('input[name="csrf"]')?.value ?? "";
    input.value = "";
    input.focus();
    if (code) {
      dismiss();
      pending.push({ fields: { csrf, codigo: code }, code, answers: null });
    } else {
      const open = choice();
      const chosen = open?.querySelector('input[name="escolha"]:checked');
      // A choice is answered once, and only while it is the one shown.
      if (!chosen || sending) return;
      const named = "supplement" in chosen.dataset ? supplement.value.trim() : "";
      if ("supplement" in chosen.dataset && !named) {
        supplement.focus();
        return;
      }
      const cover = open.querySelector('input[name="capa"]')?.value ?? "";
      const answers = asked;
      dismiss();
      pending.push({
        fields: { csrf, codigo: "", capa: cover, escolha: chosen.value, suplemento: named },
        code: cover,
        answers,
      });
    }
    send(form);
  });

  /** Chooses the supplement, unless one of them is chosen already. */
  const chooseSupplement = (open) => {
    const options = [...open.querySelectorAll("input[data-supplement]")];
    if (options[0] && !options.some((option) => option.checked)) options[0].checked = true;
  };
  document.addEventListener("input", (event) => {
    const open = choice();
    if (open && event.target.id === "cover-supplement" && event.target.value) chooseSupplement(open);
  });

  document.addEventListener("keydown", (event) => {
    if (!formOf(event.target)) return;
    const open = choice();
    if (event.key === "F7") {
      event.preventDefault();
      if (!open) return;
      chooseSupplement(open);
      document.getElementById("cover-supplement")?.focus();
      return;
    }
    if (!open) return;
    if (event.key === "Escape") {
      event.preventDefault();
      dismiss();
      document.getElementById("cover-code")?.focus();
      return;
    }
    if (event.target.id !== "cover-code" && event.target.id !== "cover-supplement") return;
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const options = [...open.querySelectorAll('input[name="escolha"]')];
    const at = options.findIndex((option) => option.checked);
    const next = at < 0 && step < 0 ? options.length - 1 : at + step;
    const option = options[(next + options.length) % options.length];
    if (!option) return;
    option.checked = true;
    // A supplement is named next; any other answer is confirmed in the empty field.
    const field = "supplement" in option.dataset ? "cover-supplement" : "cover-code";
    document.getElementById(field)?.focus();
    // The focus is not on the option, so it is said here.
    const said = document.getElementById("cover-said");
    if (said) said.textContent = option.closest("label")?.innerText ?? "";
  });

  // A page that came with a line, answered before the script took over.
  document.addEventListener("DOMContentLoaded", () => {
    if (!box() || box().hidden) return;
    asked = choice() ? box().querySelector(".strip-lines > li") : null;
    count();
  });
})();
