// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbering pattern form's fields: the issue's number as a list of parts (texts,
//! numbers that move and parts of the publication date), and the buttons that add,
//! move and remove them (docs/specs/serials/frequencies-and-patterns.md, item 18).

use elzevir_app::serials::Pattern;
use elzevir_domain::serial::numbering::{
    Counter, CounterDisplay, FactoryPattern, NumberingPattern, PatternRefusal, Placeholder, Slot,
};

/// The ceiling a number gets when "starts again after" is left empty: Koha's factory
/// patterns use it for counters that never start again.
pub(super) const NEVER: i64 = 99_999;

/// The most parts a pattern has: more cannot fit the 255 characters of a formula in a
/// useful way, and the limit keeps a posted form small.
pub(super) const MAX_PARTS: usize = 20;

/// One number as the form posts it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TypedCounter {
    pub(super) label: String,
    pub(super) add: String,
    pub(super) every: String,
    pub(super) ceiling: String,
    pub(super) reset_to: String,
    pub(super) display: String,
}

impl TypedCounter {
    /// The fields of a stored counter; the "never" ceiling shows empty.
    pub(super) fn of(counter: Option<&Counter>) -> Self {
        counter.map_or_else(Self::default, |counter| Self {
            label: counter.label.clone().unwrap_or_default(),
            add: counter.add.to_string(),
            every: counter.every.to_string(),
            ceiling: if counter.ceiling == NEVER {
                String::new()
            } else {
                counter.ceiling.to_string()
            },
            reset_to: counter.reset_to.to_string(),
            display: counter.display.as_str().to_owned(),
        })
    }

    /// A number just added: it starts at 1 and moves by 1 at every issue.
    fn fresh() -> Self {
        Self {
            add: "1".to_owned(),
            every: "1".to_owned(),
            reset_to: "1".to_owned(),
            ..Self::default()
        }
    }

    /// Whether every field of the number is empty, so its slot is free.
    pub(super) fn is_empty(&self) -> bool {
        [&self.add, &self.every, &self.ceiling, &self.reset_to]
            .iter()
            .all(|typed| typed.trim().is_empty())
    }

    /// The counter: none when its numbers are empty (item 11), refused when only some
    /// are filled or one is not a whole number. An empty ceiling means "never".
    pub(super) fn counter(&self, slot: Slot) -> Result<Option<Counter>, PatternRefusal> {
        if self.is_empty() {
            return Ok(None);
        }
        let ceiling = if self.ceiling.trim().is_empty() {
            NEVER.to_string()
        } else {
            self.ceiling.trim().to_owned()
        };
        let numbers = [
            self.add.trim(),
            self.every.trim(),
            ceiling.as_str(),
            self.reset_to.trim(),
        ];
        let parsed: Vec<Option<i64>> = numbers.iter().map(|typed| typed.parse().ok()).collect();
        let [Some(add), Some(every), Some(ceiling), Some(reset_to)] = parsed.as_slice() else {
            return Err(if numbers.iter().any(|typed| typed.is_empty()) {
                PatternRefusal::MissingCounter(slot)
            } else {
                PatternRefusal::OutOfRange(slot)
            });
        };
        let label = self.label.trim();
        Ok(Some(Counter {
            label: (!label.is_empty()).then(|| label.to_owned()),
            add: *add,
            every: *every,
            ceiling: *ceiling,
            reset_to: *reset_to,
            display: CounterDisplay::from_name(&self.display),
        }))
    }

    /// Sets the field `name` (`label`, `add`, `every`, `ceiling`, `reset` or `display`).
    fn set(&mut self, name: &str, value: String) {
        let field = match name {
            "label" => &mut self.label,
            "add" => &mut self.add,
            "every" => &mut self.every,
            "ceiling" => &mut self.ceiling,
            "reset" => &mut self.reset_to,
            "display" => &mut self.display,
            // Any other field is not the form's: it is dropped, as serde drops unknown keys.
            _ => return,
        };
        *field = value;
    }
}

/// One part of the issue's number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TypedPart {
    /// A text printed as typed.
    Text(String),
    /// The number in a slot; a slot named twice prints the same number twice.
    Counter(Slot),
    /// A part of the publication date.
    Date(Placeholder),
}

/// The date parts the form offers, in its order.
pub(super) const DATE_PARTS: [Placeholder; 5] = [
    Placeholder::Day,
    Placeholder::DayName,
    Placeholder::Month,
    Placeholder::MonthName,
    Placeholder::Year,
];

/// `x`, `y` or `z`, as the fields' names write a slot.
pub(super) const fn slot_field(slot: Slot) -> &'static str {
    match slot {
        Slot::X => "x",
        Slot::Y => "y",
        Slot::Z => "z",
    }
}

fn slot_of(field: &str) -> Option<Slot> {
    Slot::ALL
        .into_iter()
        .find(|slot| slot_field(*slot) == field)
}

/// The formula the parts make: each text as typed, each number and date part as its
/// placeholder.
pub(super) fn compose(parts: &[TypedPart]) -> String {
    let mut formula = String::new();
    for part in parts {
        let placeholder = match part {
            TypedPart::Text(text) => {
                formula.push_str(text);
                continue;
            }
            TypedPart::Counter(slot) => Placeholder::Counter(*slot),
            TypedPart::Date(placeholder) => *placeholder,
        };
        formula.push('{');
        formula.push_str(placeholder.word());
        formula.push('}');
    }
    formula
}

/// The parts of `formula`. Braces that are no placeholder stay in the text, so
/// composing the parts gives `formula` back.
pub(super) fn decompose(formula: &str) -> Vec<TypedPart> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut rest = formula;
    'scan: while let Some(open) = rest.find('{') {
        let (before, from_brace) = rest.split_at(open);
        text.push_str(before);
        for placeholder in Placeholder::ALL {
            let mark = format!("{{{}}}", placeholder.word());
            if let Some(after) = from_brace.strip_prefix(mark.as_str()) {
                if !text.is_empty() {
                    parts.push(TypedPart::Text(std::mem::take(&mut text)));
                }
                parts.push(match placeholder {
                    Placeholder::Counter(slot) => TypedPart::Counter(slot),
                    date => TypedPart::Date(date),
                });
                rest = after;
                continue 'scan;
            }
        }
        text.push('{');
        rest = from_brace.get(1..).unwrap_or("");
    }
    text.push_str(rest);
    if !text.is_empty() {
        parts.push(TypedPart::Text(text));
    }
    parts
}

/// What a button of the form asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Intent {
    /// Save the pattern.
    Save,
    /// Show the first issues without saving.
    Preview,
    /// Add a text at the end.
    AddText,
    /// Add a number at the end, in a free slot.
    AddCounter,
    /// Add a date part at the end.
    AddDate,
    /// Move the part up one place.
    Up(usize),
    /// Move the part down one place.
    Down(usize),
    /// Remove the part.
    Remove(usize),
}

impl Intent {
    fn of(posted: &str) -> Self {
        let place = |prefix: &str| posted.strip_prefix(prefix)?.parse::<usize>().ok();
        match posted {
            "" | "save" => Self::Save,
            "add-text" => Self::AddText,
            "add-counter" => Self::AddCounter,
            "add-date" => Self::AddDate,
            _ => place("up-")
                .map(Self::Up)
                .or_else(|| place("down-").map(Self::Down))
                .or_else(|| place("remove-").map(Self::Remove))
                // Any other value only shows the form again.
                .unwrap_or(Self::Preview),
        }
    }

    /// Whether the intent changes the parts rather than saving or previewing them.
    pub(super) const fn edits_parts(self) -> bool {
        !matches!(self, Self::Save | Self::Preview)
    }
}

/// Why a part could not be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PartRefusal {
    /// The pattern already has three numbers, Koha's X, Y and Z.
    CountersFull,
    /// The pattern already has [`MAX_PARTS`] parts.
    PartsFull,
}

impl PartRefusal {
    /// The Fluent key of the message.
    pub(super) const fn message_key(self) -> &'static str {
        match self {
            Self::CountersFull => "serial-parts-counters-full",
            Self::PartsFull => "serial-parts-full",
        }
    }
}

/// The fields the pattern form posts, as typed.
#[derive(Debug, Clone, Default)]
pub(crate) struct PatternFields {
    pub(super) csrf: String,
    pub(super) row_version: i64,
    pub(super) intent: Option<Intent>,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) parts: Vec<TypedPart>,
    counters: [TypedCounter; 3],
    /// The part just added, to take the focus.
    pub(super) fresh: Option<usize>,
}

impl PatternFields {
    /// The fields of a posted form. Each part posts `part_kind`, `part_slot`,
    /// `part_text` and `part_date`, in order; without parts, a posted `formula` is read.
    pub(super) fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        let mut fields = Self::default();
        let (mut kinds, mut slots, mut texts, mut dates) = (vec![], vec![], vec![], vec![]);
        let mut formula = None;
        for (key, value) in pairs {
            match key.as_str() {
                "csrf" => fields.csrf = value,
                // An unreadable version cannot be the stored one: the store refuses it as
                // stale.
                "row_version" => fields.row_version = value.trim().parse().unwrap_or(-1),
                "intent" => fields.intent = Some(Intent::of(&value)),
                "name" => fields.name = value,
                "description" => fields.description = value,
                "formula" => formula = Some(value),
                "part_kind" => kinds.push(value),
                "part_slot" => slots.push(value),
                "part_text" => texts.push(value),
                "part_date" => dates.push(value),
                other => {
                    let Some((slot, name)) = other
                        .split_once('_')
                        .and_then(|(slot, name)| Some((slot_of(slot)?, name)))
                    else {
                        // Not a field of the form: dropped.
                        continue;
                    };
                    fields.typed_mut(slot).set(name, value);
                }
            }
        }
        fields.parts = kinds
            .iter()
            .enumerate()
            .take(MAX_PARTS)
            .filter_map(|(index, kind)| {
                let posted = |list: &[String]| list.get(index).cloned().unwrap_or_default();
                match kind.as_str() {
                    "text" => Some(TypedPart::Text(posted(&texts))),
                    "counter" => slot_of(&posted(&slots)).map(TypedPart::Counter),
                    "date" => DATE_PARTS
                        .into_iter()
                        .find(|date| date.word() == posted(&dates))
                        .map(TypedPart::Date),
                    // A part of another kind is not the form's: dropped.
                    _ => None,
                }
            })
            .collect();
        if kinds.is_empty()
            && let Some(formula) = formula
        {
            fields.parts = decompose(&formula);
        }
        fields
    }

    /// The fields of a stored pattern. A factory row without a formula of the library's
    /// shows the factory one in the reader's language, `shown_factory` (item 12).
    pub(super) fn of(pattern: &Pattern, shown_factory: Option<String>) -> Self {
        let formula = shown_factory.unwrap_or_else(|| pattern.pattern.formula().to_owned());
        let mut fields = Self {
            row_version: pattern.row_version,
            name: pattern.name.clone().unwrap_or_default(),
            description: pattern.description.clone().unwrap_or_default(),
            parts: decompose(&formula),
            ..Self::default()
        };
        for slot in Slot::ALL {
            *fields.typed_mut(slot) = TypedCounter::of(pattern.pattern.counter(slot));
        }
        fields
    }

    /// A new pattern: "No. " and one number counting up from 1, as Koha's "Number".
    pub(super) fn blank(number_text: String) -> Self {
        let mut fields = Self {
            parts: vec![TypedPart::Text(number_text), TypedPart::Counter(Slot::X)],
            ..Self::default()
        };
        *fields.typed_mut(Slot::X) = TypedCounter::fresh();
        fields
    }

    pub(super) const fn typed(&self, slot: Slot) -> &TypedCounter {
        let [x, y, z] = &self.counters;
        match slot {
            Slot::X => x,
            Slot::Y => y,
            Slot::Z => z,
        }
    }

    fn typed_mut(&mut self, slot: Slot) -> &mut TypedCounter {
        let [x, y, z] = &mut self.counters;
        match slot {
            Slot::X => x,
            Slot::Y => y,
            Slot::Z => z,
        }
    }

    /// Whether a part prints the number in `slot`.
    pub(super) fn prints(&self, slot: Slot) -> bool {
        self.parts.contains(&TypedPart::Counter(slot))
    }

    /// Adds, moves or removes a part as the button asked. A number no part prints any
    /// more is emptied, so the slot is free again.
    pub(super) fn apply(&mut self, intent: Intent) -> Result<(), PartRefusal> {
        let added = match intent {
            Intent::Save | Intent::Preview => return Ok(()),
            Intent::AddText => TypedPart::Text(String::new()),
            Intent::AddDate => TypedPart::Date(Placeholder::Year),
            Intent::AddCounter => {
                let free = Slot::ALL
                    .into_iter()
                    .find(|slot| !self.prints(*slot) && self.typed(*slot).is_empty())
                    .ok_or(PartRefusal::CountersFull)?;
                *self.typed_mut(free) = TypedCounter::fresh();
                TypedPart::Counter(free)
            }
            Intent::Up(index) => {
                if index > 0 && index < self.parts.len() {
                    self.parts.swap(index - 1, index);
                }
                return Ok(());
            }
            Intent::Down(index) => {
                if index + 1 < self.parts.len() {
                    self.parts.swap(index, index + 1);
                }
                return Ok(());
            }
            Intent::Remove(index) => {
                if index < self.parts.len()
                    && let TypedPart::Counter(slot) = self.parts.remove(index)
                    && !self.prints(slot)
                {
                    *self.typed_mut(slot) = TypedCounter::default();
                }
                return Ok(());
            }
        };
        if self.parts.len() >= MAX_PARTS {
            return Err(PartRefusal::PartsFull);
        }
        self.parts.push(added);
        self.fresh = Some(self.parts.len() - 1);
        Ok(())
    }

    /// The pattern the fields describe, and whether its formula is the library's. On a
    /// factory row, no parts or the factory formula, in Koha's words or in the reader's
    /// language (`shown_factory`), keep the factory formula (item 12).
    pub(super) fn pattern(
        &self,
        factory: Option<FactoryPattern>,
        shown_factory: Option<&str>,
    ) -> Result<(NumberingPattern, bool), PatternRefusal> {
        let mut counters = [None, None, None];
        for (slot, counter) in Slot::ALL.into_iter().zip(counters.iter_mut()) {
            *counter = self.typed(slot).counter(slot)?;
        }
        let formula = compose(&self.parts);
        let typed = formula.trim();
        match factory {
            Some(factory)
                if typed.is_empty()
                    || typed == factory.formula()
                    || shown_factory.is_some_and(|shown| shown.trim() == typed) =>
            {
                NumberingPattern::new(factory.formula(), counters).map(|pattern| (pattern, false))
            }
            // The texts keep their spaces, even at the ends: they are printed as typed.
            _ => NumberingPattern::new(&formula, counters).map(|pattern| (pattern, true)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter(add: &str, every: &str, ceiling: &str, reset_to: &str) -> TypedCounter {
        TypedCounter {
            add: add.to_owned(),
            every: every.to_owned(),
            ceiling: ceiling.to_owned(),
            reset_to: reset_to.to_owned(),
            display: "season".to_owned(),
            label: " Estação ".to_owned(),
        }
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn an_empty_number_is_none_and_an_empty_ceiling_is_never() {
        assert_eq!(counter("", " ", "", "").counter(Slot::Y), Ok(None));
        let read = counter("1", "1", "3", "0")
            .counter(Slot::X)
            .unwrap()
            .unwrap();
        assert_eq!(read.display, CounterDisplay::Season);
        assert_eq!(read.label.as_deref(), Some("Estação"));
        assert_eq!(
            (read.add, read.every, read.ceiling, read.reset_to),
            (1, 1, 3, 0)
        );
        let never = counter("1", "1", "", "1")
            .counter(Slot::X)
            .unwrap()
            .unwrap();
        assert_eq!(never.ceiling, NEVER);
        assert_eq!(TypedCounter::of(Some(&never)).ceiling, "");
    }

    #[test]
    fn a_half_filled_or_unreadable_number_is_refused_on_its_slot() {
        assert_eq!(
            counter("1", "", "3", "0").counter(Slot::Z),
            Err(PatternRefusal::MissingCounter(Slot::Z))
        );
        assert_eq!(
            counter("1", "x", "3", "0").counter(Slot::Y),
            Err(PatternRefusal::OutOfRange(Slot::Y))
        );
    }

    #[test]
    fn the_factory_formula_in_either_language_keeps_the_factory_row() {
        let mut fields = PatternFields::blank("No. ".to_owned());
        let factory = Some(FactoryPattern::Number);
        for (formula, own) in [
            ("", false),
            ("Nº {X}", false),
            ("No. {X}", false),
            ("n. {X}", true),
        ] {
            fields.parts = decompose(formula);
            let (pattern, read_own) = fields.pattern(factory, Some("Nº {X}")).unwrap();
            assert_eq!(read_own, own, "{formula}");
            if !own {
                assert_eq!(pattern.formula(), "No. {X}");
            }
        }
        fields.parts.clear();
        assert_eq!(fields.pattern(None, None), Err(PatternRefusal::BadFormula));
    }

    #[test]
    fn the_posted_parts_make_the_formula() {
        let fields = PatternFields::from_pairs(pairs(&[
            ("part_kind", "text"),
            ("part_slot", ""),
            ("part_text", "v. "),
            ("part_date", ""),
            ("part_kind", "counter"),
            ("part_slot", "x"),
            ("part_text", ""),
            ("part_date", ""),
            ("part_kind", "date"),
            ("part_slot", ""),
            ("part_text", ""),
            ("part_date", "MonthName"),
            ("part_kind", "counter"),
            ("part_slot", "w"),
            ("part_text", ""),
            ("part_date", ""),
            ("part_kind", "date"),
            ("part_slot", ""),
            ("part_text", ""),
            ("part_date", "Nonsense"),
            ("x_add", "1"),
            ("x_reset", "1"),
            ("y_nonsense", "1"),
            ("intent", "remove-2"),
        ]));
        assert_eq!(compose(&fields.parts), "v. {X}{MonthName}");
        assert_eq!(fields.typed(Slot::X).add, "1");
        assert_eq!(fields.intent, Some(Intent::Remove(2)));
        let posted =
            PatternFields::from_pairs(pairs(&[("formula", "{X} {Y}"), ("row_version", "x")]));
        assert_eq!(compose(&posted.parts), "{X} {Y}");
        assert_eq!(posted.row_version, -1);
    }

    #[test]
    fn numbers_take_free_slots_and_free_them_when_removed() {
        let mut fields = PatternFields::blank("n. ".to_owned());
        fields.apply(Intent::AddText).unwrap();
        fields.apply(Intent::AddCounter).unwrap();
        fields.apply(Intent::AddCounter).unwrap();
        assert_eq!(fields.fresh, Some(4));
        assert_eq!(compose(&fields.parts), "n. {X}{Y}{Z}");
        assert_eq!(
            fields.apply(Intent::AddCounter),
            Err(PartRefusal::CountersFull)
        );
        fields.apply(Intent::Remove(3)).unwrap();
        assert!(fields.typed(Slot::Y).is_empty());
        fields.apply(Intent::Up(3)).unwrap();
        fields.apply(Intent::Down(0)).unwrap();
        assert_eq!(compose(&fields.parts), "{X}n. {Z}");
        fields.apply(Intent::Up(0)).unwrap();
        fields.apply(Intent::Down(9)).unwrap();
        fields.apply(Intent::Remove(9)).unwrap();
        assert_eq!(compose(&fields.parts), "{X}n. {Z}");
        fields.apply(Intent::AddCounter).unwrap();
        assert_eq!(compose(&fields.parts), "{X}n. {Z}{Y}");
        while fields.parts.len() < MAX_PARTS {
            fields.apply(Intent::AddDate).unwrap();
        }
        assert_eq!(fields.apply(Intent::AddText), Err(PartRefusal::PartsFull));
    }

    #[test]
    fn decomposing_and_composing_give_the_formula_back() {
        for formula in [
            "Vol. {X}, No. {Y}, Issue {Z}",
            "{X} {Y} {X}",
            "{Day} de {MonthName} de {Year}",
            "no placeholder",
            "{Foo} {X",
            "{DayName}{Day}{",
            "",
        ] {
            assert_eq!(compose(&decompose(formula)), formula);
        }
        assert_eq!(
            decompose("Vol. {X}{Year}"),
            [
                TypedPart::Text("Vol. ".to_owned()),
                TypedPart::Counter(Slot::X),
                TypedPart::Date(Placeholder::Year),
            ]
        );
    }
}
