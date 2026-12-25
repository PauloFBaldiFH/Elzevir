// SPDX-License-Identifier: GPL-3.0-or-later
// The blocks of a report, made from the report model the server gives, and the way between
// them and a report definition (docs/specs/operations/reports.md, "Blocks of a report").
// Nothing here names an entity, a field, or a list: they all come in the vocabulary, with
// every text. The set-up of the library is in elzevir-report-blocks.js.
(() => {
  "use strict";
  const { Blockly, ElzevirReportBlocks } = window;
  if (!Blockly || !ElzevirReportBlocks) return;

  /** What /equipe/relatorios/estudio/blocos gave. */
  let model;
  const word = (name) => model.words[name];

  // ---------------------------------------------------------------- The report model

  /** Up to this many choices open as a plain list, and more as one to type in. */
  const PLAIN = 8;
  /** Fields one block can name, each read when the one before has no value. */
  const MOST_FIELDS = 4;
  const RELATIVE = { today: "today", month: "month", year: "year" };
  const between = " · ";

  /** The entity these relations lead to from `entity`, and whether one can lead nowhere. */
  function follow(entity, steps) {
    let optional = false;
    const labels = [];
    for (const step of steps) {
      const relation = model.entities[entity]?.relations.find(({ name }) => name === step);
      if (!relation) return null;
      labels.push(relation.label);
      optional ||= relation.optional;
      entity = relation.target;
    }
    return { entity, optional, labels };
  }

  /** One field by its path. After a day can come what is read of it: "last_seen.month". */
  function fieldAt(entity, path) {
    const steps = path.split(".");
    const name = steps.pop();
    const part = steps.length > 0 && model.parts.find((part) => part.name === name);
    const day = part && fieldAt(entity, steps.join("."));
    if (day?.parts) return partOf(day, part);
    const end = follow(entity, steps);
    const field = end && model.entities[end.entity]?.fields.find((field) => field.name === name);
    if (!field) return null;
    return {
      ...field,
      entity: end.entity,
      optional: end.optional || field.optional,
      // As a column is headed: the last relation tells one branch of an Item from the other.
      label: [...end.labels.slice(-1), field.label].join(between),
    };
  }

  /** What is read of a day: its month, or its weekday. */
  const partOf = (day, { name, label, ...is }) => ({ ...day, ...is, parts: false, part: name, label: label.replace("%1", day.label) });

  /** Whether one field can be read in place of the other. The identifiers of two entities do
   * not name the same thing, and the first day of a month stands for it beside months only. */
  const alike = (one, other) =>
    one.kind === other.kind &&
    one.list === other.list &&
    (one.kind !== "named" || one.list !== null || one.entity === other.entity) &&
    (model.kinds[one.kind].answer !== "day" || one.part === other.part);

  /** What tests and values a field with these fallbacks takes: those of the first. */
  function reach(entity, path) {
    if (!entity || !path) return null;
    const fields = path.split("|").map((one) => fieldAt(entity, one));
    if (!fields[0]) return null;
    return { ...fields[0], optional: fields.every((field) => field?.optional) };
  }

  /** Every way from `entity` that goes through no entity twice. */
  function* ways(entity, steps = [], labels = [], seen = [entity]) {
    yield { entity, prefix: steps.map((step) => `${step}.`).join(""), labels };
    for (const { name, label, target } of model.entities[entity].relations) {
      if (!seen.includes(target)) yield* ways(target, [...steps, name], [...labels, label], [...seen, target]);
    }
  }

  function everyField(entity) {
    const found = [];
    for (const way of ways(entity)) {
      for (const field of model.entities[way.entity].fields) {
        const label = [...way.labels, field.label].join(between);
        found.push([label, way.prefix + field.name]);
        for (const part of field.parts ? model.parts : []) {
          found.push([part.label.replace("%1", label), `${way.prefix}${field.name}.${part.name}`]);
        }
      }
    }
    return found;
  }

  function everyList(entity) {
    const found = [];
    for (const way of ways(entity)) {
      for (const many of model.entities[way.entity].many) {
        found.push([[...way.labels, many.label].join(between), way.prefix + many.name]);
      }
    }
    return found;
  }

  function listAt(entity, path) {
    const steps = path.split(".");
    const name = steps.pop();
    const end = follow(entity, steps);
    const many = end && model.entities[end.entity]?.many.find((many) => many.name === name);
    return many && { target: many.target, label: [...end.labels.slice(-1), many.label].join(between) };
  }

  /** The type of block a value of this field is written in. */
  const literal = (field) => (field.list === null ? model.kinds[field.kind].answer : "choice");

  // ---------------------------------------------------------------- Where a block is

  const ROOTS = ["rows", "summary"];
  /** The blocks that name a list, and hold conditions of its rows. */
  const OVER_LISTS = ["some", "listed", "counted"];

  /** The workspace the blocks of a toolbox are for, or the block's own. */
  const board = (block) => block.workspace.targetWorkspace ?? block.workspace;
  const reports = (workspace) => workspace.getTopBlocks(true).filter(({ type }) => ROOTS.includes(type));

  /** The entity of a report, unless this account cannot read it. */
  const subject = (report) => {
    const entity = report?.getFieldValue("ENTITY");
    return entity && Object.hasOwn(model.entities, entity) ? entity : null;
  };

  /** What the place this block is in belongs to. A block on its own is read as if it were
   * in the report. */
  function entityOf(block) {
    if (ROOTS.includes(block.type)) return subject(block);
    for (let at = block.getSurroundParent(); at; at = at.getSurroundParent()) {
      if (ROOTS.includes(at.type)) return subject(at);
      if (OVER_LISTS.includes(at.type)) return listOf(at)?.target ?? null;
    }
    return subject(reports(board(block))[0]);
  }

  /** The list this block names. */
  function listOf(block) {
    const entity = entityOf(block);
    return entity && listAt(entity, block.getFieldValue("MANY"));
  }

  /** What the fields of this block are of: of the list, when it names one. */
  const ownerOf = (block) => (["listed", "counted"].includes(block.type) ? (listOf(block)?.target ?? null) : entityOf(block));

  /** The field a block names, with what is read instead. */
  function pathOf(block) {
    const paths = [];
    for (let at = 0; at < MOST_FIELDS; at += 1) {
      const path = block.getFieldValue(`FIELD${at}`);
      if (path !== null) paths.push(path);
    }
    return paths.join("|");
  }

  const reachOf = (block) => reach(ownerOf(block), pathOf(block));

  /** The blocks that compare: a field of a row, a measure of a line of a summary, and what a
   * list of a row comes to. */
  const TESTS = ["test", "kept", "counted"];

  /** What a measure of a field gives: how many there are is a number, and always there, and
   * another is of the type of the field, with none where there was nothing to measure. */
  const measured = (measure, field) =>
    ["count", "distinct"].includes(measure) ? { ...field, optional: false, kind: "number", list: null } : { ...field, optional: true };

  /** What a block compares. */
  function testedBy(block) {
    const field = reachOf(block);
    if (!field || block.type === "test") return field;
    const measure = block.getFieldValue("MEASURE");
    return { ...measured(measure, field), label: `${word(`measure-${measure}`)}: ${field.label}` };
  }

  /** What the value in this block is compared with. */
  function compared(block) {
    let at = block;
    while (at && !TESTS.includes(at.type)) at = at.getSurroundParent();
    return at && testedBy(at);
  }

  const questions = (block) => board(block).getBlocksByType("question");

  /** A question by its title, or by the field it is about. */
  function questionLabel(question) {
    const title = question.getFieldValue("TITLE").trim();
    if (title) return title;
    const uses = (block, name) => block.getFieldValue(name) === question.asked;
    const workspace = board(question);
    const test =
      TESTS.flatMap((type) => workspace.getBlocksByType(type)).find((block) => uses(block, "QUESTION")) ??
      workspace.getBlocksByType("answer").find((block) => uses(block, "QUESTION"));
    return (test && compared(test)?.label) || question.asked;
  }

  /** The report a block is in, or would be in. */
  function reportOf(block) {
    const root = block.getRootBlock();
    return ROOTS.includes(root.type) ? root : reports(board(block))[0];
  }

  const summaryOf = (block) => (reportOf(block)?.type === "summary" ? reportOf(block) : null);

  /** A column over a list has no name to sort by, so a level of sorting has its block. */
  const LISTED = "listed ";

  /** The columns of the rows of a report that are over a list, with the text of each. */
  function listedOf(report) {
    const label = (block) => {
      const title = block.getFieldValue("TITLE").trim();
      const read = block.getFieldValue("READ");
      const parts = [listOf(block)?.label, read !== "joined" && word(`measure-${read}`), reachOf(block)?.label];
      return title || parts.filter(Boolean).join(between);
    };
    const columns = report ? [...stacked(report, "COLUMNS")] : [];
    return new Map(columns.filter(({ type }) => type === "listed").map((block) => [LISTED + block.id, label(block)]));
  }

  /** A measure shown as a percentage is another choice: "count share". */
  const SHARE = " share";
  const measureOf = (block) => block.getFieldValue("MEASURE").replace(SHARE, "");

  /** What a level of sorting calls a column of a summary: "group publisher" or "count id". */
  const columnName = (block) => `${block.type === "measure" ? measureOf(block) : "group"} ${pathOf(block)}`;

  /** The text a column of a summary is known by. */
  function columnLabel(block) {
    const title = block.getFieldValue("TITLE").trim();
    const field = reachOf(block)?.label ?? pathOf(block);
    return title || (block.type === "measure" ? `${CHOICES.measures.label(block, block.getFieldValue("MEASURE"))}: ${field}` : field);
  }

  /** A column of rows that can be added up: of numbers or amounts, or of how many a list has or
   * the sum of it. */
  function adds(block) {
    if (block.type === "listed") return ["count", "sum"].includes(block.getFieldValue("READ"));
    const field = reachOf(block);
    return Boolean(field) && model.kinds[field.kind].measures.includes("sum");
  }

  /** The columns of the rows of a report, by the name a total has for each. */
  const COLUMN = "column ";
  const DRAWINGS = ["bars", "lines", "shares"];
  function addedOf(report) {
    const label = (block) => block.getFieldValue("TITLE").trim() || reachOf(block)?.label;
    const listed = listedOf(report);
    const columns = report?.type === "rows" ? [...stacked(report, "COLUMNS")].filter(adds) : [];
    return new Map(columns.map((block) => [COLUMN + block.id, listed.get(LISTED + block.id) ?? label(block)]));
  }

  /** Whether a chart can draw a measure: the earliest day has no size, and only a percentage is
   * a part of a whole. */
  function draws(measure, how) {
    const kind = measure.getFieldValue("MEASURE");
    if (how === "shares") return kind.endsWith(SHARE);
    return !["least", "greatest"].includes(kind) || ["number", "money", "price"].includes(reachOf(measure)?.kind);
  }

  /** What can tell the series of a chart apart: the last of several groups, and the field whose
   * values are columns. */
  function seriesOf(chart) {
    const summary = summaryOf(chart);
    const offers = new Map([["single", word("series-single")]]);
    if (!summary) return offers;
    const add = (name, block) => block && offers.set(name, word("series-of").replace("%1", block));
    const groups = [...stacked(summary, "GROUPS")];
    if (groups.length > 1) add("group", columnLabel(groups.at(-1)));
    const [across] = stacked(summary, "ACROSS");
    if (across) add("across", reachOf(across)?.label);
    return offers;
  }

  /** The measures of a summary that its chart can draw, by the name the chart has for each. */
  function drawnOf(chart) {
    const summary = summaryOf(chart);
    if (!summary) return new Map();
    const measures = [...stacked(summary, "MEASURES")].filter((block) => pathOf(block) && draws(block, chart.getFieldValue("DRAW")));
    return new Map(measures.map((block) => [COLUMN + block.id, columnLabel(block)]));
  }

  /** The columns of a summary, by name, each with the text it is known by. */
  function columnsOf(summary) {
    const groups = [...stacked(summary, "GROUPS")].filter(({ type }) => type === "column");
    const blocks = [...groups, ...stacked(summary, "MEASURES")].filter(pathOf);
    return new Map(blocks.reverse().map((block) => [columnName(block), columnLabel(block)]).reverse());
  }

  // ---------------------------------------------------------------- What each choice offers

  /** The text of a test, which depends on what is compared: a day is "before", not "less". */
  function testLabel(test, field) {
    const name = `test-${test.replaceAll("_", "-")}`;
    const answer = field && model.kinds[field.kind].answer;
    return word(`${name}-${answer}`) ?? word(name) ?? test;
  }

  /** For each kind of choice: what it offers in a block, and the text of one value. */
  const CHOICES = {
    entities: {
      offers: () => model.order.map((entity) => [model.entities[entity].label, entity]),
      label: (_, value) => model.entities[value]?.label,
    },
    fields: {
      offers(block) {
        const entity = ownerOf(block);
        return entity ? everyField(entity) : [];
      },
      label(block, value) {
        const entity = ownerOf(block);
        return entity && fieldAt(entity, value)?.label;
      },
    },
    /** Rows are sorted by any field or column over a list, and the lines of a summary by what
     * it shows. */
    sorts: {
      offers(block) {
        const summary = summaryOf(block);
        const shown = Array.from(summary ? columnsOf(summary) : listedOf(reportOf(block)), ([name, label]) => [label, name]);
        return summary ? shown : [...shown, ...CHOICES.fields.offers(block)];
      },
      label(block, value) {
        const summary = summaryOf(block);
        if (summary) return columnsOf(summary).get(value);
        return value.startsWith(LISTED) ? listedOf(reportOf(block)).get(value) : CHOICES.fields.label(block, value);
      },
    },
    instead: {
      offers(block) {
        const entity = ownerOf(block);
        const [first, ...others] = pathOf(block).split("|");
        const field = entity && fieldAt(entity, first);
        if (!field) return [];
        const used = [first, ...others];
        // A field already read says nothing more in another place of the same block.
        return everyField(entity).filter(([, path]) => !used.includes(path) && alike(fieldAt(entity, path), field));
      },
      label: (block, value) => CHOICES.fields.label(block, value),
    },
    lists: {
      offers(block) {
        const entity = entityOf(block);
        return entity ? everyList(entity) : [];
      },
      label: (block) => listOf(block)?.label,
    },
    tests: {
      offers(block) {
        const field = testedBy(block);
        if (!field) return [];
        const always = model.kinds[field.kind].tests;
        const tests = field.optional ? [...always, "missing", "present"] : always;
        return tests.map((test) => [testLabel(test, field), test]);
      },
      label: (block, value) => testLabel(value, testedBy(block)),
    },
    measures: {
      offers(block) {
        const field = reachOf(block);
        const measures = field ? model.kinds[field.kind].measures : ["count", "distinct"];
        // The parts of the others do not come to their whole.
        const shares = (measure) => block.type === "measure" && ["count", "sum"].includes(measure);
        const all = measures.flatMap((measure) => (shares(measure) ? [measure, measure + SHARE] : [measure]));
        return all.map((measure) => [CHOICES.measures.label(block, measure), measure]);
      },
      label: (_, value) => word(`measure-${value.replace(" ", "-")}`),
    },
    /** What the last line of a list of rows adds up. */
    added: {
      offers: (block) => Array.from(addedOf(reportOf(block)), ([name, label]) => [label, name]),
      label: (block, value) => addedOf(reportOf(block)).get(value),
    },
    /** What a column says of its list. */
    reads: {
      offers(block) {
        const joined = reachOf(block)?.joins === false ? [] : [[word("joined"), "joined"]];
        return [...joined, ...CHOICES.measures.offers(block)];
      },
      label: (block, value) => (value === "joined" ? word("joined") : CHOICES.measures.label(block, value)),
    },
    drawings: {
      offers: () => DRAWINGS.map((how) => [word(`chart-${how}`), how]),
      label: (_, value) => word(`chart-${value}`),
    },
    series: {
      offers: (block) => Array.from(seriesOf(block), ([name, label]) => [label, name]),
      label: (block, value) => seriesOf(block).get(value),
    },
    drawn: {
      offers: (block) => Array.from(drawnOf(block), ([name, label]) => [label, name]),
      label: (block, value) => drawnOf(block).get(value),
    },
    directions: {
      offers: () => ["ascending", "descending"].map((way) => [word(way), way]),
      label: (_, value) => word(value),
    },
    sides: {
      offers: () => ["earlier", "later"].map((side) => [word(side), side]),
      label: (_, value) => word(value),
    },
    questions: {
      offers: (block) => questions(block).map((question) => [questionLabel(question), question.asked]),
      label(block, value) {
        const question = questions(block).find(({ asked }) => asked === value);
        return question && questionLabel(question);
      },
    },
    values: {
      offers: (block) => named(block).map(([number, name]) => [name, String(number)]),
      label: (block, value) => named(block).find(([number]) => String(number) === value)?.[1],
    },
  };

  /** The list a value is picked from. */
  function named(block) {
    const list = compared(block)?.list ?? null;
    return list === null ? [] : model.lists[list];
  }

  // ---------------------------------------------------------------- Fields of the blocks

  /** Without accents or case, as a person types it in a hurry. */
  const folded = (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  let numbered = 0;

  /**
   * A choice whose offers depend on where the block is. It keeps a value it does not offer,
   * so that a report opens as it was saved. With many offers, it opens a box to type in.
   */
  class Choice extends Blockly.FieldDropdown {
    constructor(config) {
      super(Blockly.Field.SKIP_SETUP);
      this.choice = CHOICES[config.of];
      this.menuGenerator_ = () => this.offers();
      this.setValue(config.value ?? "");
    }

    static fromJson(config) {
      return new Choice(config);
    }

    /** The options, with the value it has first when it is none of them. */
    offers() {
      const block = this.getSourceBlock();
      const offers = block ? this.choice.offers(block) : [];
      const value = this.getValue() ?? "";
      return offers.some(([, offered]) => offered === value) ? offers : [this.option(value), ...offers];
    }

    option(value) {
      const block = this.getSourceBlock();
      const label = value === "" ? word("choose") : block && this.choice.label(block, value);
      return [label || value || word("choose"), value];
    }

    doClassValidation_(value) {
      return typeof value === "string" ? value : null;
    }

    doValueUpdate_(value) {
      // The library keeps the offers of the last time it was open; they may be others now.
      this.value_ = value;
      this.isDirty_ = true;
      this.selectedOption = this.option(value);
      if (this.isInitialized) this.recomputeAriaContext();
    }

    /** Writes the text again, when what it names has another name. */
    refresh() {
      const option = this.option(this.getValue());
      if (option[0] === this.selectedOption?.[0]) return;
      this.selectedOption = option;
      this.forceRerender();
      if (this.isInitialized) this.recomputeAriaContext();
    }

    getAriaValue() {
      return this.selectedOption[0];
    }

    showEditor_(event) {
      const offers = this.getOptions(false);
      if (offers.length <= PLAIN) super.showEditor_(event);
      else this.showSearch(offers);
    }

    showSearch(offers) {
      const { DropDownDiv } = Blockly;
      const owner = this.getFocusableElement();
      const id = `report-choice-${(numbered += 1)}`;
      const part = (tag, name, attributes = {}) => {
        const element = document.createElement(tag);
        element.className = name;
        for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
        return element;
      };
      const input = part("input", "report-choice-search", {
        type: "text",
        role: "combobox",
        autocomplete: "off",
        spellcheck: "false",
        placeholder: word("search"),
        "aria-label": word("search"),
        "aria-expanded": "true",
        "aria-autocomplete": "list",
        "aria-controls": id,
      });
      const count = part("p", "report-choice-count", { role: "status" });
      const list = part("ul", "report-choice-list", { id, role: "listbox", "aria-label": this.selectedOption[0] });
      let shown = [];
      let active = -1;

      const activate = (at) => {
        shown[active]?.element.classList.remove("active");
        active = at;
        const option = shown[active];
        if (!option) return input.removeAttribute("aria-activedescendant");
        option.element.classList.add("active");
        option.element.scrollIntoView({ block: "nearest" });
        return input.setAttribute("aria-activedescendant", option.element.id);
      };
      const all = offers
        .filter(([, value]) => value !== "")
        .map(([label, value], at) => {
          const chosen = value === this.getValue();
          const element = part("li", "report-choice", { id: `${id}-${at}`, role: "option", "aria-selected": chosen });
          element.textContent = label;
          return { element, value, chosen, text: folded(label) };
        });
      const filter = () => {
        const words = folded(input.value).split(/\s+/).filter(Boolean);
        const last = (text) => text.split(folded(between)).at(-1);
        shown = all.filter(({ text }) => words.every((typed) => text.includes(typed)));
        // What a field is called says more than the way to it, and all that was typed more than
        // its first word.
        const starts = [folded(input.value).trim(), words[0]];
        const rank = ({ text }) => (words.length > 0 ? starts.filter((typed) => !last(text).startsWith(typed)).length : 0);
        shown = shown.map((option) => [rank(option), option]).sort(([a], [b]) => a - b).map(([, option]) => option);
        list.replaceChildren(...shown.map(({ element }) => element));
        count.textContent = word("found").replace("%1", shown.length);
        activate(words.length > 0 ? Math.min(0, shown.length - 1) : shown.findIndex(({ chosen }) => chosen));
      };
      const take = (option) => {
        DropDownDiv.hideIfOwner(this, true);
        if (option) this.setValue(option.value);
      };
      input.addEventListener("input", filter);
      input.addEventListener("keydown", (event) => {
        const last = shown.length - 1;
        const moves = {
          ArrowDown: () => activate(active < last ? active + 1 : 0),
          ArrowUp: () => activate(active > 0 ? active - 1 : last),
          PageDown: () => activate(Math.min(active + 8, last)),
          PageUp: () => activate(Math.max(active - 8, 0)),
          Enter: () => shown[active] && take(shown[active]),
          Escape: () => take(null),
          Tab: () => take(null),
        };
        // Home and End move in the list until there is a text to move in.
        if (input.value === "") {
          moves.Home = () => activate(0);
          moves.End = () => activate(last);
        }
        event.stopPropagation();
        if (event.isComposing || !Object.hasOwn(moves, event.key)) return;
        event.preventDefault();
        moves[event.key]();
      });
      // The focus stays in the box while the pointer chooses.
      list.addEventListener("pointerdown", (event) => event.preventDefault());
      list.addEventListener("click", (event) => take(all.find(({ element }) => element === event.target)));

      DropDownDiv.clearContent();
      const box = part("div", "report-choice-box");
      box.append(input, count, list);
      DropDownDiv.getContentDiv().append(box);
      const block = this.getSourceBlock();
      DropDownDiv.setColour(block.getColour(), block.getColourTertiary());
      filter();
      DropDownDiv.showPositionedByField(this, () => owner.setAttribute("aria-expanded", "false"));
      owner.setAttribute("aria-expanded", "true");
      input.focus({ preventScroll: true });
      activate(active);
    }
  }

  /** A text box that takes only what `reads` accepts, or nothing. */
  class Typed extends Blockly.FieldTextInput {
    constructor(config = {}) {
      super(config.value ?? "");
    }

    doClassValidation_(value) {
      const text = String(value ?? "").trim();
      return text === "" ? "" : this.reads(text);
    }
  }

  const whole = (text) => (/^-?\d{1,16}$/.test(text) && Number.isSafeInteger(Number(text)) ? String(Number(text)) : null);

  class Whole extends Typed {
    static fromJson(config) {
      return new Whole(config);
    }

    reads(text) {
      return whole(text);
    }

    widgetCreate_() {
      const input = super.widgetCreate_();
      input.inputMode = "numeric";
      return input;
    }
  }

  /** A number of lines, or of days: never negative. */
  class Count extends Typed {
    static fromJson(config) {
      return new Count(config);
    }

    reads(text) {
      return /^\d{1,10}$/.test(text) ? String(Number(text)) : null;
    }
  }

  /** An amount: its value is in cents, and it is written with the decimal mark of the language. */
  class Amount extends Typed {
    static fromJson(config) {
      return new Amount(config);
    }

    reads(cents) {
      return whole(cents);
    }

    getEditorText_(cents) {
      if (!cents) return "";
      const digits = cents.replace("-", "").padStart(3, "0");
      return `${cents.startsWith("-") ? "-" : ""}${digits.slice(0, -2)}${model.decimal}${digits.slice(-2)}`;
    }

    getValueFromEditorText_(text) {
      if (text.trim() === "") return "";
      const [, sign, units, cents = ""] = text.trim().match(/^(-?)(\d+)(?:[.,](\d{1,2}))?$/) ?? [];
      return units === undefined ? text : `${sign}${units}${cents.padEnd(2, "0")}`;
    }

    getText_() {
      return super.getText_() ?? this.getEditorText_(this.getValue());
    }

    widgetCreate_() {
      const input = super.widgetCreate_();
      input.inputMode = "decimal";
      return input;
    }
  }

  /** A day of the calendar, with the box the browser has for one. */
  class Day extends Typed {
    static fromJson(config) {
      return new Day(config);
    }

    reads(text) {
      const day = new Date(`${text}T00:00:00Z`);
      return /^\d{4}-\d\d-\d\d$/.test(text) && !Number.isNaN(day.valueOf()) && day.toISOString().startsWith(text) ? text : null;
    }

    getText_() {
      const text = super.getText_();
      if (text !== null || !this.getValue()) return text;
      const [year, month, date] = this.getValue().split("-");
      // As the library writes a day (docs/specs/opac/written-forms.md, item 4).
      const chosen = {
        dmy: `${date}/${month}/${year}`, dmy_dots: `${date}.${month}.${year}`,
        mdy: `${month}/${date}/${year}`, ymd: this.getValue(),
      }[document.documentElement.dataset.dateForm];
      if (chosen) return chosen;
      const day = new Date(`${this.getValue()}T00:00:00Z`);
      return day.toLocaleDateString(model.language, { timeZone: "UTC", day: "2-digit", month: "2-digit", year: "numeric" });
    }

    widgetCreate_() {
      const input = super.widgetCreate_();
      const value = input.value;
      input.type = "date";
      input.value = value;
      input.classList.add("report-day");
      return input;
    }
  }

  const register = Object.entries({
    report_choice: Choice,
    report_whole: Whole,
    report_count: Count,
    report_amount: Amount,
    report_day: Day,
  });
  for (const [name, field] of register) Blockly.fieldRegistry.register(name, field);

  // ---------------------------------------------------------------- Blocks

  // White text on each has a contrast of at least 4.5 to 1.
  const COLOURS = { report: "#35597f", shown: "#2b6650", condition: "#8a4b20", value: "#69488c" };
  const choice = (name, of, value) => ({ type: "report_choice", name, of, value });
  const text = (name) => ({ type: "field_input", name, text: "" });
  const stack = (name, check) => ({ type: "input_statement", name, check });
  const slot = (name) => ({ type: "input_value", name, check: "value" });

  /** A stack under its own title: `where %1` with the title from the vocabulary. */
  const under = (title, name, check) => [`${word(title)} %1`, stack(name, check)];

  /** A condition that compares what its first places name. */
  const comparison = (first, ...named) => ({
    colour: COLOURS.condition,
    stacks: "condition",
    lines: [
      [
        `${first} ${[1, 2, 3, 4].map((at) => `%${named.length + at}`).join(" ")}`,
        ...named,
        choice("TEST", "tests"),
        choice("QUESTION", "questions"),
        { type: "input_dummy" },
        slot("VALUE"),
      ],
      // The library leaves room for a stack under a block that ends with one, hidden or not.
      ["%1 %2", stack("VALUES", "entry"), { type: "input_dummy", name: "END" }],
    ],
  });

  /** A comparison of what a list comes to, with the conditions of its rows under it. */
  const countedShape = () => {
    const named = [choice("MANY", "lists"), choice("MEASURE", "measures", "count"), choice("FIELD0", "fields")];
    const shape = comparison(word("counted"), ...named);
    return { ...shape, lines: [...shape.lines, under("where", "WHERE", "condition")] };
  };

  /** Each block: its colour, what it stacks or plugs into, and its lines, as Blockly has them. */
  const shapes = () => ({
    rows: {
      colour: COLOURS.report,
      lines: [
        [word("rows"), choice("ENTITY", "entities", model.order[0])],
        under("ask", "QUESTIONS", "question"),
        under("columns", "COLUMNS", "column"),
        under("where", "WHERE", "condition"),
        under("order", "ORDER", "order"),
        under("totals", "TOTALS", "total"),
        [word("limit"), { type: "report_count", name: "LIMIT" }],
      ],
    },
    summary: {
      colour: COLOURS.report,
      lines: [
        [word("summary"), choice("ENTITY", "entities", model.order[0])],
        under("ask", "QUESTIONS", "question"),
        under("groups", "GROUPS", "column"),
        under("across", "ACROSS", "across"),
        under("measures", "MEASURES", "measure"),
        under("where", "WHERE", "condition"),
        under("keep", "KEEP", "condition"),
        under("order", "ORDER", "order"),
        under("chart", "CHART", "chart"),
        [word("last-line"), { type: "field_checkbox", name: "TOTALS", checked: false }],
        [word("limit"), { type: "report_count", name: "LIMIT" }],
      ],
    },
    question: { colour: COLOURS.value, stacks: "question", lines: [[word("question"), text("TITLE")]] },
    column: {
      colour: COLOURS.shown,
      stacks: "column",
      lines: [[word("column"), choice("FIELD0", "fields"), text("TITLE")]],
    },
    listed: {
      colour: COLOURS.shown,
      stacks: "column",
      lines: [
        [word("listed"), choice("MANY", "lists"), choice("READ", "reads", "joined"), choice("FIELD0", "fields"), text("TITLE")],
        under("where", "WHERE", "condition"),
      ],
    },
    // One only, so nothing goes under it.
    across: { colour: COLOURS.shown, stacks: "across", last: true, lines: [[word("value"), choice("FIELD0", "fields")]] },
    chart: {
      colour: COLOURS.shown,
      stacks: "chart",
      last: true,
      lines: [[word("drawing"), choice("DRAW", "drawings", "bars"), choice("COLUMN", "drawn"), choice("SERIES", "series", "single")]],
    },
    order: {
      colour: COLOURS.shown,
      stacks: "order",
      lines: [[word("sort"), choice("FIELD0", "sorts"), choice("DIRECTION", "directions", "ascending")]],
    },
    total: { colour: COLOURS.shown, stacks: "total", lines: [[word("total"), choice("COLUMN", "added")]] },
    measure: {
      colour: COLOURS.shown,
      stacks: "measure",
      lines: [[word("measure"), choice("MEASURE", "measures", "count"), choice("FIELD0", "fields"), text("TITLE")]],
    },
    test: comparison("%1", choice("FIELD0", "fields")),
    kept: comparison(word("kept"), choice("MEASURE", "measures", "count"), choice("FIELD0", "fields")),
    counted: countedShape(),
    entry: { colour: COLOURS.condition, stacks: "entry", lines: [[word("entry"), slot("VALUE")]] },
    all: { colour: COLOURS.condition, stacks: "condition", lines: [under("all", "WHERE", "condition")] },
    any: { colour: COLOURS.condition, stacks: "condition", lines: [under("any", "WHERE", "condition")] },
    not: { colour: COLOURS.condition, stacks: "condition", lines: [under("not", "WHERE", "condition")] },
    some: {
      colour: COLOURS.condition,
      stacks: "condition",
      lines: [
        [word("some"), choice("MANY", "lists")],
        ["%1", stack("WHERE", "condition")],
      ],
    },
    text: { colour: COLOURS.value, lines: [["%1", text("VALUE")]] },
    number: { colour: COLOURS.value, lines: [["%1", { type: "report_whole", name: "VALUE" }]] },
    amount: { colour: COLOURS.value, lines: [["%1", { type: "report_amount", name: "VALUE" }]] },
    day: { colour: COLOURS.value, lines: [["%1", { type: "report_day", name: "VALUE" }]] },
    choice: { colour: COLOURS.value, lines: [["%1", choice("VALUE", "values")]] },
    answer: { colour: COLOURS.value, lines: [[word("answer"), choice("QUESTION", "questions")]] },
    ...Object.fromEntries(
      Object.keys(RELATIVE).map((day) => [
        day,
        {
          colour: COLOURS.value,
          lines: [[word(day), { type: "report_count", name: "COUNT", value: "0" }, choice("SIDE", "sides", "earlier")]],
        },
      ]),
    ),
  });

  /** The fields read when the first has no value: their number is the shape of the block. */
  const instead = {
    paths() {
      return [1, 2, 3].map((at) => this.getFieldValue(`FIELD${at}`)).filter((path) => path !== null);
    },
    saveExtraState() {
      const fields = this.paths();
      return fields.length > 0 ? { instead: fields } : null;
    },
    loadExtraState({ instead: fields = [] }) {
      const input = this.getField("FIELD0").getParentInput();
      for (let at = this.paths().length; at > fields.length; at -= 1) {
        // The focus would go out of the editor with the field it is on.
        const focus = Blockly.getFocusManager();
        if (focus.getFocusedNode() === this.getField(`FIELD${at}`)) focus.focusNode(this);
        input.removeField(`OR${at}`);
        input.removeField(`FIELD${at}`);
      }
      for (let at = this.paths().length + 1; at <= fields.length; at += 1) {
        const place = input.fieldRow.indexOf(this.getField(`FIELD${at - 1}`)) + 1;
        input.insertFieldAt(place, new Blockly.FieldLabel(word("or")), `OR${at}`);
        input.insertFieldAt(place + 1, new Choice({ of: "instead" }), `FIELD${at}`);
      }
      fields.forEach((path, at) => this.setFieldValue(path, `FIELD${at + 1}`));
    },
    /** Changes the shape as one step to undo. */
    reshape(fields) {
      const { BlockChange } = Blockly.Events;
      const before = BlockChange.getExtraBlockState_(this);
      Blockly.Events.disable();
      try {
        this.loadExtraState({ instead: fields });
      } finally {
        Blockly.Events.enable();
      }
      Blockly.Events.fire(new BlockChange(this, "mutation", null, before, BlockChange.getExtraBlockState_(this)));
    },
    customContextMenu(options) {
      const fields = this.paths();
      options.push({
        text: word("or-add"),
        enabled: fields.length + 1 < MOST_FIELDS && Boolean(reachOf(this)?.optional),
        callback: () => this.reshape([...fields, ""]),
      });
      if (fields.length > 0) {
        options.push({ text: word("or-remove"), enabled: true, callback: () => this.reshape(fields.slice(0, -1)) });
      }
    },
  };

  /** What the value of a test is written in, which decides the parts the block shows. */
  const holds = (test) => {
    if (["", "missing", "present", "yes", "no"].includes(test)) return null;
    return { one_of: "VALUES", one_of_answers: "QUESTION" }[test] ?? "VALUE";
  };

  const compares = {
    ...instead,
    /** Parts that do not apply are hidden with what they hold, and come back with it. */
    shape() {
      const part = holds(this.getFieldValue("TEST"));
      let changed = false;
      const parts = [
        [this.getField("QUESTION"), "QUESTION"],
        [this.getInput("VALUE"), "VALUE"],
        [this.getInput("VALUES"), "VALUES"],
        [this.getInput("END"), "VALUES"],
      ];
      for (const [place, needed] of parts) {
        if (place.isVisible() === (part === needed)) continue;
        place.setVisible(part === needed);
        changed = true;
      }
      if (changed && this.rendered) this.queueRender();
    },
  };

  const special = {
    column: instead,
    listed: instead,
    across: instead,
    order: instead,
    measure: instead,
    test: compares,
    kept: compares,
    counted: compares,
    question: {
      saveExtraState() {
        return { name: this.asked };
      },
      loadExtraState({ name }) {
        // A copy of a question is another question.
        const taken = questions(this).some((other) => other !== this && other.asked === name);
        if (!taken) this.asked = name;
      },
    },
  };

  function define() {
    for (const [type, { colour, stacks, last, lines }] of Object.entries(shapes())) {
      const json = { colour, inputsInline: true };
      if (stacks) Object.assign(json, { previousStatement: stacks, ...(!last && { nextStatement: stacks }) });
      else if (!ROOTS.includes(type)) json.output = "value";
      lines.forEach(([message, ...places], at) => {
        json[`message${at}`] = message;
        json[`args${at}`] = places;
      });
      Blockly.Blocks[type] = {
        ...special[type],
        init() {
          this.jsonInit(json);
          if (type === "question") {
            const taken = new Set(questions(this).map(({ asked }) => asked));
            let number = 1;
            while (taken.has(`question_${number}`)) number += 1;
            this.asked = `question_${number}`;
          }
          // A choice is made before it knows its block, and only then its text.
          for (const field of this.getFields()) if (field instanceof Choice) field.refresh();
          this.shape?.();
        },
      };
    }
  }

  const toolbox = () => {
    const part = (name, colour, types) => ({
      kind: "category",
      name: word(name),
      colour,
      contents: types.map((type) => ({ kind: "block", type })),
    });
    return {
      kind: "categoryToolbox",
      contents: [
        part("part-report", COLOURS.report, ROOTS),
        part("part-shown", COLOURS.shown, ["column", "listed", "across", "order", "total", "measure", "chart"]),
        part("part-conditions", COLOURS.condition, ["test", "some", "counted", "kept", "all", "any", "not", "entry"]),
        part("part-values", COLOURS.value, ["question", "answer", ...Object.keys(RELATIVE), "text", "number", "day", "amount"]),
      ],
    };
  };

  /** The answer each value gives. The answer to a question takes the type of its field. */
  const GIVES = { text: "text", number: "number", choice: "number", amount: "amount", day: "day", today: "day", month: "day", year: "day" };

  /** Whether the conditions in a block and what follows it are of the rows a report reads or of
   * the lines a summary keeps, or nothing when it has none. */
  function sortOf(block) {
    const types = block.getDescendants(false).map(({ type }) => type);
    if (types.includes("kept")) return "lines";
    return ["test", "some", "counted"].some((type) => types.includes(type)) ? "rows" : null;
  }

  /** The conditions that fit where a block would be put. */
  function sortAt(connection) {
    const owner = connection.getSourceBlock();
    const input = connection.getParentInput();
    if (input && [...ROOTS, ...OVER_LISTS].includes(owner.type)) return input.name === "KEEP" ? "lines" : "rows";
    const above = owner.getTopStackBlock().previousConnection?.targetConnection;
    return above ? sortAt(above) : sortOf(owner.getRootBlock());
  }

  /** A value goes only where one of its type is compared, and a condition only with those of
   * its sort. */
  class Checker extends Blockly.ConnectionChecker {
    doTypeChecks(one, other) {
      if (!super.doTypeChecks(one, other)) return false;
      // Undoing goes back to what already was.
      if (!Blockly.Events.getRecordUndo()) return true;
      if (one.type !== Blockly.ConnectionType.INPUT_VALUE && other.type !== Blockly.ConnectionType.INPUT_VALUE) {
        const [place, moved] = one.isSuperior() ? [one, other] : [other, one];
        const sorts = [sortAt(place), sortOf(moved.getSourceBlock())];
        return sorts.includes(null) || sorts[0] === sorts[1];
      }
      const [input, value] = one.type === Blockly.ConnectionType.INPUT_VALUE ? [one, other] : [other, one];
      const field = compared(input.getSourceBlock());
      const gives = GIVES[value.getSourceBlock().type];
      return !field || !gives || model.kinds[field.kind].answer === gives;
    }
  }

  // ---------------------------------------------------------------- Keeping blocks in step

  /**
   * Gives each place of a value the box of the type of its field. Boxes are not steps to undo:
   * the one taken away is kept with what was written in it, and comes back when the field it
   * was for does, by undoing or by hand.
   */
  function boxes() {
    /** What each box was made for, by the identifier of its block. A box under another value
     * has none yet, and goes by the block it is in. */
    const made = new Map();
    const kept = new Map();
    const fit = (block, field) => {
      const connection = block.getInput("VALUE").connection;
      const type = literal(field);
      // A number of one list names something else in another.
      const purpose = `${block.id} ${type} ${field.list}`;
      const box = () => {
        const state = connection.getShadowState(true);
        return { state, id: state?.id ?? `under ${block.id}` };
      };
      const { state, id } = box();
      if (state?.type === type && !made.has(id)) made.set(id, purpose);
      if (state && made.get(id) === purpose) return;
      if (state && made.has(id)) kept.set(made.get(id), state);
      connection.setShadowState(kept.get(purpose) ?? { type });
      made.set(box().id, purpose);
    };
    return (workspace) => {
      for (const test of TESTS.flatMap((type) => workspace.getBlocksByType(type))) {
        const field = testedBy(test);
        if (!field) continue;
        fit(test, field);
        for (let entry = test.getInputTargetBlock("VALUES"); entry; entry = entry.getNextBlock()) fit(entry, field);
      }
    };
  }

  function keepInStep(workspace) {
    let waiting = false;
    const fitBoxes = boxes();
    /** The names written on every block, which depend on the others. */
    const refresh = () => {
      waiting = false;
      for (const block of workspace.getAllBlocks(false)) {
        for (const field of block.getFields()) if (field instanceof Choice) field.refresh();
        block.shape?.();
      }
    };
    /** The first of the measures, of the ways to read a list, and of the tests that says
     * something of what was just chosen, when the one the block had does not. */
    const SUITS = {
      test: [["TEST", CHOICES.tests]],
      kept: [["MEASURE", CHOICES.measures], ["TEST", CHOICES.tests]],
      counted: [["MEASURE", CHOICES.measures], ["TEST", CHOICES.tests]],
      measure: [["MEASURE", CHOICES.measures]],
      listed: [["READ", CHOICES.reads]],
    };
    const suit = (event) => {
      const block = event.type === Blockly.Events.BLOCK_CHANGE && workspace.getBlockById(event.blockId);
      const suits = (block && SUITS[block.type]) ?? [];
      if (!["FIELD0", "MEASURE"].includes(event.name) || !reachOf(block)) return;
      const group = Blockly.Events.getGroup();
      Blockly.Events.setGroup(event.group);
      for (const [name, choices] of suits) {
        const offered = choices.offers(block).map(([, one]) => one);
        if (!offered.includes(block.getFieldValue(name))) block.setFieldValue(offered[0], name);
      }
      Blockly.Events.setGroup(group);
    };
    /** The name each column of a summary had last. */
    const names = new Map();
    /** The levels sorted by a column of a summary follow it when it becomes another. */
    const keepOrder = (event) => {
      const block = event.type === Blockly.Events.BLOCK_CHANGE && workspace.getBlockById(event.blockId);
      const summary = block && ["column", "measure"].includes(block.type) && summaryOf(block);
      if (!summary || columnsOf(summary).has(names.get(block.id))) return;
      const group = Blockly.Events.getGroup();
      Blockly.Events.setGroup(event.group);
      for (const level of stacked(summary, "ORDER")) {
        if (level.getFieldValue("FIELD0") === names.get(block.id)) level.setFieldValue(columnName(block), "FIELD0");
      }
      Blockly.Events.setGroup(group);
    };
    const remember = () => {
      names.clear();
      for (const type of ["column", "measure"]) {
        for (const block of workspace.getBlocksByType(type)) names.set(block.id, columnName(block));
      }
    };
    workspace.addChangeListener((event) => {
      if (event.isUiEvent) return;
      if (event.recordUndo) {
        suit(event);
        keepOrder(event);
      }
      remember();
      fitBoxes(workspace);
      if (!waiting) {
        waiting = true;
        queueMicrotask(refresh);
      }
    });
    return () => {
      fitBoxes(workspace);
      refresh();
    };
  }

  // ---------------------------------------------------------------- From a definition to blocks

  /** A chain of blocks, each stacked under the one before. */
  const chain = (blocks) => blocks.reduceRight((next, block) => ({ ...block, ...(next && { next: { block: next } }) }), null);
  const inputs = (stacks) =>
    Object.fromEntries(Object.entries(stacks).filter(([, block]) => block).map(([name, block]) => [name, { block }]));

  function namedField(path) {
    const [first, ...others] = path.split("|");
    return {
      fields: { FIELD0: first, ...Object.fromEntries(others.map((other, at) => [`FIELD${at + 1}`, other])) },
      ...(others.length > 0 && { extraState: { instead: others } }),
    };
  }

  const headed = (type, path, title = "", fields = {}) => {
    const block = namedField(path);
    return { type, ...block, fields: { ...fields, ...block.fields, TITLE: title } };
  };

  /** `part` of a definition, which holds nothing but `names`: a part with no block would be lost
   * the next time the report is saved. */
  function holding(part, ...names) {
    const other = Object.keys(part).find((name) => !names.includes(name));
    if (other) throw new Error(`no block for ${other}`);
    return part;
  }

  function exact(number) {
    if (!Number.isSafeInteger(number)) throw new RangeError("a number too large for a browser");
    return number;
  }

  /** A value in the place of a test of `field`: in the box of its type, or as a block over it.
   * With a field this account cannot see, the value itself says its type. */
  function valueState(operand, field) {
    const [[kind, value]] = Object.entries(operand);
    const type = field ? literal(field) : (GIVES[kind] ?? "text");
    if (kind === "question") return { shadow: { type }, block: { type: "answer", fields: { QUESTION: value } } };
    if (Object.hasOwn(RELATIVE, kind)) {
      const fields = { COUNT: String(Math.abs(exact(value))), SIDE: value > 0 ? "later" : "earlier" };
      return { shadow: { type }, block: { type: kind, fields } };
    }
    return { shadow: { type, fields: { VALUE: kind === "text" || kind === "day" ? value : String(exact(value)) } } };
  }

  /** A test of a field, or of a measure of one: `{"count": "id"}`. */
  function testState({ field: tested, is }, entity) {
    const [measure, path] = typeof tested === "string" ? [null, tested] : Object.entries(tested)[0];
    const block = { type: measure ? "kept" : "test", ...namedField(path) };
    if (measure) block.fields.MEASURE = measure;
    if (typeof is === "string") return { ...block, fields: { ...block.fields, TEST: is } };
    const [[test, value]] = Object.entries(is);
    block.fields.TEST = test;
    if (test === "one_of_answers") {
      block.fields.QUESTION = value;
      return block;
    }
    const read = reach(entity, path);
    const field = measure && read ? measured(measure, read) : read;
    if (test === "one_of") {
      const entries = value.map((operand) => ({ type: "entry", inputs: { VALUE: valueState(operand, field) } }));
      block.inputs = inputs({ VALUES: chain(entries) });
    } else {
      block.inputs = { VALUE: valueState(value, field) };
    }
    return block;
  }

  /** The stack for one place of the filter, where two or more mean "all". */
  function stackState(filter, entity) {
    if (!filter) return null;
    const parts = filter.all?.length > 1 ? filter.all : [filter];
    return chain(parts.map((part) => partState(part, entity)));
  }

  /** A list, and which of its rows count. */
  function listState({ of, where }, entity) {
    return { fields: { MANY: of }, inputs: inputs({ WHERE: stackState(where, entity && listAt(entity, of)?.target) }) };
  }

  function partState(filter, entity) {
    const [[kind, part]] = Object.entries(filter);
    switch (kind) {
      case "where":
        return testState(part, entity);
      case "not":
        return { type: "not", inputs: inputs({ WHERE: stackState(part, entity) }) };
      case "some":
        return { type: "some", ...listState(part, entity) };
      case "measured": {
        const { list, measure, is } = holding(part, "list", "measure", "is");
        const { fields, inputs: where } = listState(list, entity);
        const test = testState({ field: measure, is }, entity && listAt(entity, list.of)?.target);
        return { ...test, type: "counted", fields: { ...test.fields, ...fields }, inputs: { ...test.inputs, ...where } };
      }
      default:
        return { type: kind, inputs: inputs({ WHERE: chain(part.map((one) => partState(one, entity))) }) };
    }
  }

  function reportState(definition) {
    const { entity, questions: asked = [], show, filter, limit } = holding(definition, "version", "entity", "questions", "show", "filter", "limit");
    const fields = { ENTITY: entity, LIMIT: limit === undefined ? "" : String(limit) };
    const shared = {
      QUESTIONS: chain(asked.map(({ name, title = "" }) => ({ type: "question", extraState: { name }, fields: { TITLE: title } }))),
      WHERE: stackState(filter, entity),
    };
    const listed = ({ list, read, title }) => {
      const [[kind, path]] = Object.entries(read.measure ?? read);
      const { fields: of, inputs: where } = listState(list, entity);
      return { ...headed("listed", path, title, { ...of, READ: kind }), inputs: where };
    };
    const columns = (all = []) =>
      chain(
        all.map((one, at) => ({
          ...(one.list
            ? listed(holding(one, "list", "read", "title"))
            : headed("column", holding(one, "field", "title").field, one.title)),
          // What sorts by a column or adds it up names its block.
          id: `column-${at + 1}`,
        })),
      );
    const levels = (all = [], block) =>
      chain(
        all.map(({ by, descending }) => {
          const { fields, ...others } = block(by);
          return { type: "order", ...others, fields: { ...fields, DIRECTION: descending ? "descending" : "ascending" } };
        }),
      );
    if (show.rows) {
      const { columns: shown, order, totals = [] } = holding(show.rows, "columns", "order", "totals");
      const added = chain(totals.map((place) => ({ type: "total", fields: { COLUMN: `${COLUMN}column-${place}` } })));
      const field = (by) => (typeof by === "string" ? namedField(by) : { fields: { FIELD0: `${LISTED}column-${by.column}` } });
      return { type: "rows", fields, inputs: inputs({ ...shared, COLUMNS: columns(shown), ORDER: levels(order, field), TOTALS: added }) };
    }
    const column = ({ group, measure }) => {
      const [[kind, path]] = Object.entries(measure ?? { group });
      return { fields: { FIELD0: `${kind} ${path}` } };
    };
    const measures = holding(show.summary, "groups", "across", "measures", "order", "keep", "totals", "chart").measures.map((one, at) => {
      const { of, title, share } = holding(one, "of", "title", "share");
      const [[measure, path]] = Object.entries(of);
      // The chart names the block of its measure.
      return { ...headed("measure", path, title, { MEASURE: share ? measure + SHARE : measure }), id: `measure-${at + 1}` };
    });
    const stacks = { GROUPS: columns(show.summary.groups), MEASURES: chain(measures), ORDER: levels(show.summary.order, column), KEEP: stackState(show.summary.keep, entity) };
    if (show.summary.across) stacks.ACROSS = { type: "across", ...namedField(show.summary.across) };
    if (show.summary.chart) {
      const { draw, measure, series = "single" } = holding(show.summary.chart, "draw", "measure", "series");
      stacks.CHART = { type: "chart", fields: { DRAW: draw, COLUMN: `${COLUMN}measure-${measure}`, SERIES: series } };
    }
    fields.TOTALS = show.summary.totals ? "TRUE" : "FALSE";
    return { type: "summary", fields, inputs: inputs({ ...shared, ...stacks }) };
  }

  // ---------------------------------------------------------------- From blocks to a definition

  function* stacked(block, name) {
    for (let at = block.getInputTargetBlock(name); at; at = at.getNextBlock()) yield at;
  }

  /** Reads the blocks, noting in `gaps` each place where something is missing. */
  class Reading {
    gaps = [];
    /** The block of each question not compared with anything so far. */
    questions = new Map();

    gap(block, what) {
      this.gaps.push({ block: block?.id ?? null, what });
      return null;
    }

    all(block, name, read) {
      return Array.from(stacked(block, name), (one) => read.call(this, one));
    }

    path(block) {
      const path = pathOf(block);
      const entity = ownerOf(block);
      const [first, ...others] = path.split("|").map((one) => entity && fieldAt(entity, one));
      if (!first) return this.gap(block, "field");
      // Each is of the type of the first and can be missing, but for the last.
      const fits = others.every((other, at) => other && alike(first, other) && [first, ...others][at].optional);
      return fits && new Set(path.split("|")).size === others.length + 1 ? path : this.gap(block, "instead");
    }

    titled(block, part) {
      const title = block.getFieldValue("TITLE");
      return title.trim() === "" ? part : { ...part, title };
    }

    column(block) {
      return block.type === "listed" ? this.listed(block) : this.titled(block, { field: this.path(block) });
    }

    /** What a list comes to in one column. A line of a summary has no list of its own. */
    listed(block) {
      if (summaryOf(block)) return this.gap(block, "listed");
      const list = this.list(block);
      const read = block.getFieldValue("READ");
      const path = this.path(block);
      if (read === "joined" && path && !reachOf(block).joins) this.gap(block, "joined");
      return this.titled(block, { list, read: read === "joined" ? { joined: path } : { measure: { [read]: path } } });
    }

    list(block) {
      const of = listOf(block) ? block.getFieldValue("MANY") : this.gap(block, "list");
      const where = this.stack(block);
      return where ? { of, where } : { of };
    }

    measure(block) {
      const measure = { of: { [measureOf(block)]: this.path(block) } };
      return this.titled(block, block.getFieldValue("MEASURE").endsWith(SHARE) ? { ...measure, share: true } : measure);
    }

    /** The group or the measure a summary is sorted by. */
    shown(block, summary) {
      const name = pathOf(block);
      if (!columnsOf(summary).has(name)) return this.gap(block, "shown");
      const [kind, path] = name.split(" ");
      return kind === "group" ? { group: path } : { measure: { [kind]: path } };
    }

    level(block) {
      const summary = summaryOf(block);
      if (summary) return this.shown(block, summary);
      const name = pathOf(block);
      if (!name.startsWith(LISTED)) return this.path(block);
      const column = [...stacked(reportOf(block), "COLUMNS")].findIndex(({ id }) => LISTED + id === name) + 1;
      return column > 0 ? { column } : this.gap(block, "field");
    }

    order(block) {
      const by = this.level(block);
      return block.getFieldValue("DIRECTION") === "descending" ? { by, descending: true } : { by };
    }

    /** The place of a column that is added up. */
    total(block) {
      const report = reportOf(block);
      const name = block.getFieldValue("COLUMN");
      if (!addedOf(report).has(name)) return this.gap(block, "total");
      return [...stacked(report, "COLUMNS")].findIndex(({ id }) => COLUMN + id === name) + 1;
    }

    /** A chart is of a measure of the summary, for each of its groups. */
    chart(block) {
      const summary = summaryOf(block);
      const name = block.getFieldValue("COLUMN");
      if (!summary.getInputTargetBlock("GROUPS")) return this.gap(block, "chart-group");
      if (!drawnOf(block).has(name)) {
        const shares = block.getFieldValue("DRAW") === "shares" && drawnOf(block).size === 0;
        return shares ? this.gap(block, "chart-share") : this.gap(block, "chart");
      }
      const measure = [...stacked(summary, "MEASURES")].findIndex(({ id }) => COLUMN + id === name) + 1;
      const chart = { draw: block.getFieldValue("DRAW"), measure };
      const series = block.getFieldValue("SERIES");
      if (series === "single") return chart;
      return seriesOf(block).has(series) ? { ...chart, series } : this.gap(block, "chart-series");
    }

    /** Says which blocks of a stack are the same as one before. */
    once(block, name, same) {
      const seen = new Set();
      for (const one of stacked(block, name)) {
        const is = same(one);
        if (is && seen.has(is)) this.gap(one, "again");
        seen.add(is);
      }
    }

    question(block) {
      this.questions.set(block.asked, block);
      return this.titled(block, { name: block.asked });
    }

    asked(block) {
      const name = block.getFieldValue("QUESTION");
      if (!this.questions.has(name)) return this.gap(block, "question");
      this.questions.set(name, null);
      return name;
    }

    operand(holder) {
      const block = holder.getInputTargetBlock("VALUE");
      if (!block) return this.gap(holder, "value");
      if (block.type === "answer") return { question: this.asked(block) };
      if (Object.hasOwn(RELATIVE, block.type)) {
        const count = block.getFieldValue("COUNT");
        if (count === "") return this.gap(block, "value");
        // No minus on a zero, which JSON would keep.
        return { [block.type]: block.getFieldValue("SIDE") === "later" ? Number(count) : 0 - Number(count) };
      }
      const value = block.getFieldValue("VALUE");
      if (value === "" && block.type !== "text") return this.gap(block, "value");
      if (block.type === "text" || block.type === "day") return { [block.type]: value };
      return { [block.type === "choice" ? "number" : block.type]: Number(value) };
    }

    test(block) {
      const test = block.getFieldValue("TEST");
      const path = this.path(block);
      const field = block.type !== "test" ? { [block.getFieldValue("MEASURE")]: path } : path;
      if (test === "") {
        if (path !== null) this.gap(block, "test");
        return null;
      }
      const is = {
        null: () => test,
        QUESTION: () => ({ [test]: this.asked(block) }),
        VALUE: () => ({ [test]: this.operand(block) }),
        VALUES: () => {
          const values = this.all(block, "VALUES", this.operand);
          return values.length > 0 ? { [test]: values } : this.gap(block, "value");
        },
      }[holds(test)]();
      return { where: { field, is } };
    }

    part(block) {
      switch (block.type) {
        case "test":
        case "kept":
          return this.test(block);
        case "some":
          return { some: this.list(block) };
        case "counted": {
          const list = this.list(block);
          const test = this.test(block)?.where;
          return test && { measured: { list, measure: test.field, is: test.is } };
        }
        case "not":
          return { not: this.stack(block) ?? this.gap(block, "condition") };
        default: {
          const parts = this.all(block, "WHERE", this.part);
          return { [block.type]: parts.length > 0 ? parts : this.gap(block, "condition") };
        }
      }
    }

    /** The conditions of one place: all of them, when there is more than one. */
    stack(block, name = "WHERE") {
      const parts = this.all(block, name, this.part);
      return parts.length > 1 ? { all: parts } : parts[0];
    }

    report(block) {
      const report = { version: 2, entity: subject(block) ?? this.gap(block, "entity") };
      const asked = this.all(block, "QUESTIONS", this.question);
      if (asked.length > 0) report.questions = asked;
      if (block.type === "rows") {
        const columns = this.all(block, "COLUMNS", this.column);
        if (columns.length === 0) this.gap(block, "column");
        this.once(block, "COLUMNS", (one) => one.type === "column" && pathOf(one));
        report.show = { rows: { columns } };
      } else {
        const measures = this.all(block, "MEASURES", this.measure);
        if (measures.length === 0) this.gap(block, "measure");
        const groups = this.all(block, "GROUPS", this.column);
        report.show = { summary: groups.length > 0 ? { groups, measures } : { measures } };
        this.once(block, "GROUPS", pathOf);
        this.once(block, "MEASURES", (one) => pathOf(one) && `${one.getFieldValue("MEASURE")} ${pathOf(one)}`);
        const [across] = this.all(block, "ACROSS", this.path);
        if (across) report.show.summary.across = across;
        // Each line would have a value in one column only.
        const beside = block.getInputTargetBlock("ACROSS");
        if (groups.some(({ field }) => field && field === across)) this.gap(beside, "again");
        if (block.getFieldValue("TOTALS") === "TRUE") report.show.summary.totals = true;
        const keep = this.stack(block, "KEEP");
        if (keep) report.show.summary.keep = keep;
        const [chart] = this.all(block, "CHART", this.chart);
        if (chart) report.show.summary.chart = chart;
      }
      const order = this.all(block, "ORDER", this.order);
      if (order.length > 0) Object.values(report.show)[0].order = order;
      this.once(block, "ORDER", pathOf);
      const totals = block.type === "rows" ? this.all(block, "TOTALS", this.total) : [];
      if (totals.length > 0) report.show.rows.totals = totals;
      this.once(block, "TOTALS", (one) => one.getFieldValue("COLUMN"));
      const filter = this.stack(block);
      if (filter) report.filter = filter;
      for (const question of this.questions.values()) if (question) this.gap(question, "unused");
      const limit = block.getFieldValue("LIMIT");
      if (limit === "0" || Number(limit) >= 2 ** 32) this.gap(block, "limit");
      else if (limit !== "") report.limit = Number(limit);
      return report;
    }
  }

  // ---------------------------------------------------------------- The editor

  window.ElzevirReportEditor = {
    /** Starts the editor in `container` with the vocabulary the server gave. */
    start(container, vocabulary) {
      model = vocabulary;
      Object.assign(Blockly.Msg, model.library);
      define();
      const workspace = ElzevirReportBlocks.inject(container, toolbox(), {
        maxInstances: Object.fromEntries(ROOTS.map((root) => [root, 1])),
        plugins: { connectionChecker: Checker },
      });
      const settle = keepInStep(workspace);
      return {
        workspace,

        /** Shows a definition in place of what is there. It throws, and leaves what is there,
         * when the definition does not fit in blocks. */
        show(definition) {
          const state = { blocks: { languageVersion: 0, blocks: [{ x: 24, y: 24, ...reportState(definition) }] } };
          Blockly.serialization.workspaces.load(state, workspace);
          settle();
        },

        /** The definition the blocks make, or each place where something is missing. */
        read() {
          const reading = new Reading();
          const [first, ...others] = reports(workspace);
          const report = first ? reading.report(first) : reading.gap(null, "report");
          for (const block of workspace.getTopBlocks(true)) if (block !== first) reading.gap(block, others.includes(block) ? "second" : "loose");
          return reading.gaps.length > 0 ? { gaps: reading.gaps } : { definition: report, gaps: [] };
        },
      };
    },
  };
})();
