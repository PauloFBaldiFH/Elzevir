// SPDX-License-Identifier: GPL-3.0-or-later
// Whether a form loses what someone else saved (docs/specs/interface/screen-conformance.md,
// item 4e). Two people open it; the first changes one field and saves, the second changes
// another over the older page and saves. It is asked of what the server keeps, by what the
// page opened again shows, and not of how the form is written: a form with nothing that says
// what it had read is asked like the others. Used by `screen-conformance.mjs`.

/**
 * What ends the session, closes the library or takes its parts away, and what each person keeps
 * for themselves: no form for two.
 */
const LEFT_OUT = "sair|senha|modulos|/unidade$|admin/perfis/contas|restaurar|backup|/preferencias";

/**
 * Runs in a page of the staff: asks each form of `address` with two fields or more, or whose one
 * field is a text of many lines, which may hold a whole list, and gives
 * for each `{ form, said, first, second }`. `said` is "lost" when the first's change is gone,
 * "refused" when the second is told, "merged" when both stand, and "untold" when no change of
 * the first shows on the page opened again: the form makes something new or only acts, or the
 * walk does not know what to write.
 */
async function ask([address, filling, leftOut]) {
  const WRITTEN = ["text", "textarea", "number", "date", "email", "url", "tel", "select-one", "checkbox"];
  const { press, then, ...asked } = filling ?? {};
  const open = async () => {
    const page = new DOMParser().parseFromString(await (await fetch(address)).text(), "text/html");
    return [...page.querySelectorAll("main form")].filter((form) => form.getAttribute("method")?.toLowerCase() === "post");
  };
  const where = (form) => new URL(form.getAttribute("action") || address, location.origin);
  const names = (form) => new Set([...form.elements].filter((field) => field.type !== "submit").map((field) => field.name).filter((name) => name && !/^(csrf|send)$/.test(name)));
  /** What the form is about, where the page has one for each thing: `kind=HOLD`, `id=3`. */
  const about = (form) => new Set([...form.elements].filter((field) => field.type === "hidden" && !/^csrf$|send|vers|revision|^read$|^lido/.test(field.name)).map((field) => `${field.name}=${field.value}`));
  const fields = (form) => [...form.elements].filter((field) => field.name && WRITTEN.includes(field.type) && !field.disabled && !field.readOnly);
  const whole = (form) => fields(form).length === 1 && fields(form)[0].type === "textarea";
  const overlap = (one, other) => [...one].filter((name) => other.has(name)).length / Math.max(1, new Set([...one, ...other]).size);
  /** The same form in a page opened again: what it names may have moved, or be one field more. */
  const again = (forms, form) => {
    const found = forms.filter((other) => where(other).pathname === where(form).pathname).map((other) => [overlap(names(form), names(other)), overlap(about(form), about(other)), other]);
    const [alike, , best] = found.sort(([a, one], [b, two]) => b + two - a - one)[0] ?? [0];
    return alike >= 0.6 ? best : undefined;
  };
  // A name may come in several fields, as a list of boxes does: the place tells them apart.
  const place = (form, field) => [...form.elements].filter((other) => other.name === field.name).indexOf(field);
  const at = (form, { name, number }) => [...form.elements].filter((field) => field.name === name)[number];
  const value = (field) => (field === undefined ? undefined : field.type === "checkbox" ? field.checked : field.value);
  /** Writes something else in `field`; false when nothing else could stand there. */
  const write = (field, word) => {
    const old = field.value;
    if (field.type === "checkbox") field.checked = !field.checked;
    else if (field.type === "select-one") {
      const other = [...field.options].find((option) => option.value !== old && option.value !== "");
      if (!other) return false;
      field.value = other.value;
    } else if (/^\d+[.,]\d\d$/.test(old)) field.value = old.replace(/\d\d$/, old.endsWith("77") ? "78" : "77");
    else if (field.type === "number" || /^(decimal|numeric)$/.test(field.inputMode) || /^\d+$/.test(old)) field.value = String(Number(old || 1) + 1);
    else if (field.type === "date" || /^\d{4}-\d\d-\d\d$/.test(old)) field.value = old === "2027-03-11" ? "2027-03-12" : "2027-03-11";
    else if (field.type === "email") field.value = `${word.toLowerCase()}@example.org`;
    else if (field.type === "url") field.value = `https://example.org/${word.toLowerCase()}`;
    else field.value = `${old} ${word}`.trim();
    return value(field) !== undefined && (field.type === "checkbox" || field.value !== old);
  };
  const fill = (form) => {
    if (!Object.keys(asked).every((name) => form.elements[name.split("=")[0]])) return;
    for (const [name, given] of Object.entries(asked)) {
      const [key, option] = given === true ? name.split(/=(.*)/) : [name];
      const field = [...form.elements].find((one) => one.name === key && (option === undefined || one.value === option));
      if (!field) continue;
      if (given === true) field.checked = true;
      else if (!given.file) field.value = given;
    }
  };
  const send = async (form) => {
    const body = new URLSearchParams(new FormData(form));
    const buttons = [...form.elements].filter((field) => field.type === "submit" && !field.disabled && !field.hasAttribute("formaction"));
    const button = buttons.find((one) => `${one.name}=${one.value}` === press) ?? buttons.find((one) => /^(salvar|save|guardar|update)$/.test(one.value)) ?? buttons[0];
    if (button?.name) body.append(button.name, button.value);
    const answer = await fetch(where(form), { method: "POST", body });
    await answer.text();
    return answer.ok;
  };
  const ease = { text: 0, textarea: 0.5, number: 1, date: 2, email: 2, url: 2, tel: 2, "select-one": 3, checkbox: 4 };
  const order = (form) => fields(form).sort((a, b) => ease[a.type] + (a.value ? 0 : 0.3) - ease[b.type] - (b.value ? 0 : 0.3)).slice(0, 7).map((field) => ({ name: field.name, number: place(form, field) }));
  const found = [];
  const seen = new Set();
  for (const form of await open()) {
    const shape = `${where(form).pathname.replace(/\d+/g, "#")} ${[...names(form)].sort().join(" ")}`.replace(/\.\d+/g, ".#");
    if (seen.has(shape) || (fields(form).length < 2 && !whole(form)) || form.enctype === "multipart/form-data" || form.querySelector("[type=password]")) continue;
    if (new RegExp(leftOut).test(where(form).pathname)) continue;
    seen.add(shape);
    const result = { form: where(form).pathname, said: "untold" };
    found.push(result);
    // Both open the page before either saves; each try of the first starts from the page as it is.
    let second;
    for (const one of order(form)) {
      const opened = again(await open(), form);
      second = again(await open(), form);
      const field = opened && at(opened, one);
      if (!field || !second) break;
      const before = value(field);
      fill(opened);
      if (!write(field, "First")) continue;
      const wrote = value(field);
      if (wrote === before || !(await send(opened))) continue;
      const now = again(await open(), form);
      if (now && value(at(now, one)) === wrote) {
        Object.assign(result, { first: one.name, before, wrote, one });
        break;
      }
    }
    if (!result.one) continue;
    result.said = "unsaved";
    for (const other of order(second).filter(({ name, number }) => whole(form) || name !== result.one.name || number !== result.one.number)) {
      const older = second.cloneNode(true);
      for (const [index, field] of [...second.elements].entries()) {
        if (field.type === "checkbox" || field.type === "radio") older.elements[index].checked = field.checked;
        else if (field.type !== "fieldset") older.elements[index].value = field.value;
      }
      const field = at(older, other);
      fill(older);
      if (!field || !write(field, "Second")) continue;
      const wrote = value(field);
      if (!(await send(older))) {
        // For what someone else changed, or for what this field holds: another field tells.
        result.said = "refused";
        result.second = other.name;
        continue;
      }
      const now = again(await open(), form);
      if (!now || (!whole(form) && value(at(now, other)) !== wrote)) continue;
      result.second = other.name;
      const kept = whole(form) ? value(at(now, result.one)).includes(result.wrote) : value(at(now, result.one)) !== result.before;
      result.said = kept ? "merged" : "lost";
      break;
    }
    delete result.one;
  }
  return found;
}

/** What `ask` finds on each of `screens`, one after another, by route. */
export async function lostUpdates(context, base, screens, addressOf, fillings) {
  const page = await context.newPage();
  await page.goto(`${base}/equipe`);
  const answers = new Map();
  for (const screen of screens) answers.set(screen.route, await page.evaluate(ask, [addressOf(screen), fillings[screen.route], LEFT_OUT]));
  await page.close();
  return answers;
}
