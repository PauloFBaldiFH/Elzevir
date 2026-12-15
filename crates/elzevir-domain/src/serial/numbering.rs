// SPDX-License-Identifier: GPL-3.0-or-later
//! How a serial's issues are numbered (docs/specs/serials/frequencies-and-patterns.md,
//! items 6 to 12).

use jiff::civil::Date;

/// Most characters of a formula (Koha: `numberingmethod varchar(255)`).
pub const MAX_FORMULA_CHARS: usize = 255;

/// Greatest magnitude of a counter's numbers (item 10.6).
pub const NUMBER_LIMIT: i64 = 999_999;

/// One of the three counters.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Slot {
    /// `{X}`.
    X,
    /// `{Y}`.
    Y,
    /// `{Z}`.
    Z,
}

impl Slot {
    /// The three slots in order.
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    /// The slot's place, 0 to 2.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// A placeholder of the formula (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Placeholder {
    /// A counter's value.
    Counter(Slot),
    /// Day of the month of the issue's publication date, without padding.
    Day,
    /// Name of the weekday of the publication date.
    DayName,
    /// Month of the publication date, without padding.
    Month,
    /// Name of the month of the publication date.
    MonthName,
    /// Year of the publication date.
    Year,
}

impl Placeholder {
    /// Every placeholder, in the order the form offers them.
    pub const ALL: [Self; 8] = [
        Self::Counter(Slot::X),
        Self::Counter(Slot::Y),
        Self::Counter(Slot::Z),
        Self::Day,
        Self::DayName,
        Self::Month,
        Self::MonthName,
        Self::Year,
    ];

    /// The word between the braces.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Counter(Slot::X) => "X",
            Self::Counter(Slot::Y) => "Y",
            Self::Counter(Slot::Z) => "Z",
            Self::Day => "Day",
            Self::DayName => "DayName",
            Self::Month => "Month",
            Self::MonthName => "MonthName",
            Self::Year => "Year",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|placeholder| placeholder.word() == word)
    }
}

/// A piece of a parsed formula.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Piece {
    /// Text printed as written.
    Text(String),
    /// A placeholder.
    Placeholder(Placeholder),
}

/// How a counter's value is printed (item 8; Koha: `numbering1` to `numbering3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum CounterDisplay {
    /// The number.
    Number,
    /// A weekday's name; 0 is Sunday.
    DayName,
    /// A weekday's abbreviated name.
    DayAbbreviation,
    /// A month's name; 0 is January.
    MonthName,
    /// A month's abbreviated name.
    MonthAbbreviation,
    /// A season's name; 0 is spring.
    Season,
    /// A season's abbreviated name.
    SeasonAbbreviation,
}

impl CounterDisplay {
    /// Every display, in the order the form offers them.
    pub const ALL: [Self; 7] = [
        Self::Number,
        Self::DayName,
        Self::DayAbbreviation,
        Self::MonthName,
        Self::MonthAbbreviation,
        Self::Season,
        Self::SeasonAbbreviation,
    ];

    /// The display as stored, Koha's name (`""` for a number).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Number => "",
            Self::DayName => "dayname",
            Self::DayAbbreviation => "dayabrv",
            Self::MonthName => "monthname",
            Self::MonthAbbreviation => "monthabrv",
            Self::Season => "season",
            Self::SeasonAbbreviation => "seasonabrv",
        }
    }

    /// The display stored as `text`. Koha prints any other text as a number
    /// (`_numeration`), so an unknown name reads as [`Self::Number`].
    #[must_use]
    pub fn from_name(text: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|display| display.as_str() == text)
            .unwrap_or(Self::Number)
    }
}

/// A counter (item 8).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Counter {
    /// What the receiving form calls it, as Koha's `label1`.
    pub label: Option<String>,
    /// Added when the counter moves (`add1`).
    pub add: i64,
    /// Issues between two moves, 1 or more (`every1`).
    pub every: i64,
    /// Above this the counter goes back to `reset_to` (`whenmorethan1`).
    pub ceiling: i64,
    /// The value after the ceiling (`setto1`).
    pub reset_to: i64,
    /// How the value is printed (`numbering1`).
    pub display: CounterDisplay,
}

/// Why a numbering pattern was refused (item 10).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatternRefusal {
    /// The formula is empty or longer than [`MAX_FORMULA_CHARS`].
    #[error("a formula needs 1 to {MAX_FORMULA_CHARS} characters")]
    BadFormula,
    /// A word in braces is not a placeholder.
    #[error("{{{0}}} is not a placeholder")]
    UnknownPlaceholder(String),
    /// The formula names a counter that is not filled in.
    #[error("the formula names a counter that is not filled in")]
    MissingCounter(Slot),
    /// A counter's step is below 1.
    #[error("a counter's step must be 1 or more")]
    BadStep(Slot),
    /// A counter's number is outside ±[`NUMBER_LIMIT`].
    #[error("a counter's numbers must be within ±{NUMBER_LIMIT}")]
    OutOfRange(Slot),
}

impl PatternRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::BadFormula => "serial-pattern-bad-formula",
            Self::UnknownPlaceholder(_) => "serial-pattern-unknown-placeholder",
            Self::MissingCounter(_) => "serial-pattern-missing-counter",
            Self::BadStep(_) => "serial-pattern-bad-step",
            Self::OutOfRange(_) => "serial-pattern-out-of-range",
        }
    }
}

/// A repair the switch made to a Koha pattern that item 10 refuses (item 24).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PatternRepair {
    /// A word in braces that is not a placeholder is kept as text.
    KeptAsText(String),
    /// An empty or zero step became 1.
    StepSetToOne(Slot),
    /// A counter the formula names had no numbers; the missing ones read as 0, as Perl does.
    FilledWithZero(Slot),
    /// A number outside ±[`NUMBER_LIMIT`] was brought within it.
    Clamped(Slot),
}

/// A numbering pattern: a formula and up to three counters (items 6 to 11).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NumberingPattern {
    formula: String,
    pieces: Vec<Piece>,
    counters: [Option<Counter>; 3],
}

/// The names a pattern prints, in the subscription's language; the caller reads them from
/// Fluent, so the domain stays free of interface text (item 9).
pub trait CalendarNames {
    /// A weekday's name, 0 being Sunday, or its abbreviation.
    fn weekday(&self, index: u8, short: bool) -> String;
    /// A month's name, 0 being January, or its abbreviation.
    fn month(&self, index: u8, short: bool) -> String;
    /// A season's name, 0 being spring, or its abbreviation.
    fn season(&self, index: u8, short: bool) -> String;
}

impl NumberingPattern {
    /// The pattern, when item 10 accepts it.
    ///
    /// # Errors
    ///
    /// The first [`PatternRefusal`] of item 10, in its order.
    pub fn new(formula: &str, counters: [Option<Counter>; 3]) -> Result<Self, PatternRefusal> {
        let count = formula.chars().count();
        if formula.trim().is_empty() || count > MAX_FORMULA_CHARS {
            return Err(PatternRefusal::BadFormula);
        }
        let (pieces, unknown) = parse(formula);
        if let Some(word) = unknown.into_iter().next() {
            return Err(PatternRefusal::UnknownPlaceholder(word));
        }
        let pattern = Self {
            formula: formula.to_owned(),
            pieces,
            counters,
        };
        for slot in Slot::ALL {
            let counter = pattern.counter(slot);
            let refusal = match counter {
                None if pattern.names(slot) => Some(PatternRefusal::MissingCounter(slot)),
                Some(counter) if counter.every < 1 => Some(PatternRefusal::BadStep(slot)),
                Some(counter) if !within_limit(counter) => Some(PatternRefusal::OutOfRange(slot)),
                None | Some(_) => None,
            };
            if let Some(refusal) = refusal {
                return Err(refusal);
            }
        }
        Ok(pattern)
    }

    /// A pattern read from Koha's columns, repaired where item 10 would refuse it so that no
    /// subscription loses it (item 24). Each counter is Koha's `add`, `every`,
    /// `whenmorethan`, `setto` (any may be empty), label and display.
    #[must_use]
    pub fn from_koha(formula: &str, counters: [KohaCounter; 3]) -> (Self, Vec<PatternRepair>) {
        let truncated: String = formula.chars().take(MAX_FORMULA_CHARS).collect();
        let (pieces, unknown) = parse(&truncated);
        let mut repairs: Vec<PatternRepair> =
            unknown.into_iter().map(PatternRepair::KeptAsText).collect();
        let named: Vec<bool> = Slot::ALL
            .iter()
            .map(|slot| pieces.contains(&Piece::Placeholder(Placeholder::Counter(*slot))))
            .collect();
        let mut kept = [None, None, None];
        for (slot, koha) in Slot::ALL.into_iter().zip(counters) {
            let is_named = named.get(slot.index()).copied().unwrap_or(false);
            if let Some(slot_counter) = kept.get_mut(slot.index()) {
                *slot_counter = koha.repair(slot, is_named, &mut repairs);
            }
        }
        (
            Self {
                formula: truncated,
                pieces,
                counters: kept,
            },
            repairs,
        )
    }

    /// The formula as written.
    #[must_use]
    pub fn formula(&self) -> &str {
        &self.formula
    }

    /// The parsed formula.
    #[must_use]
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// The counter in `slot`, if filled in.
    #[must_use]
    pub fn counter(&self, slot: Slot) -> Option<&Counter> {
        self.counters.get(slot.index()).and_then(Option::as_ref)
    }

    /// The three counters.
    #[must_use]
    pub const fn counters(&self) -> &[Option<Counter>; 3] {
        &self.counters
    }

    /// Whether the formula names the counter in `slot`.
    #[must_use]
    pub fn names(&self, slot: Slot) -> bool {
        self.pieces
            .contains(&Piece::Placeholder(Placeholder::Counter(slot)))
    }

    /// The issue number for these counter values and publication date. A counter the
    /// formula does not name is ignored, and so is a value for an empty counter.
    ///
    /// Koha: `C4::Serials::GetNextSeq` (the substitutions after the counters move).
    #[must_use]
    pub fn render(&self, values: [i64; 3], published: Date, names: &dyn CalendarNames) -> String {
        let mut text = String::new();
        for piece in &self.pieces {
            match piece {
                Piece::Text(literal) => text.push_str(literal),
                Piece::Placeholder(Placeholder::Counter(slot)) => {
                    let display = self
                        .counter(*slot)
                        .map_or(CounterDisplay::Number, |c| c.display);
                    let value = values.get(slot.index()).copied().unwrap_or(0);
                    text.push_str(&counter_text(value, display, names));
                }
                Piece::Placeholder(Placeholder::Day) => text.push_str(&published.day().to_string()),
                Piece::Placeholder(Placeholder::Month) => {
                    text.push_str(&published.month().to_string());
                }
                Piece::Placeholder(Placeholder::Year) => {
                    text.push_str(&published.year().to_string());
                }
                Piece::Placeholder(Placeholder::DayName) => {
                    let sunday_first = published.weekday().to_sunday_zero_offset();
                    text.push_str(&names.weekday(sunday_first.unsigned_abs(), false));
                }
                Piece::Placeholder(Placeholder::MonthName) => {
                    let index = published.month().unsigned_abs().saturating_sub(1);
                    text.push_str(&names.month(index, false));
                }
            }
        }
        text
    }

    /// The counters one issue later. `values` are the counters' values and `inner` the
    /// issues counted since each last moved. A counter the formula names counts the
    /// issue, moves by its step once `every` issues are counted, and goes back to its
    /// reset value when it passes the ceiling; any other counter stays as it is.
    ///
    /// Koha: `C4::Serials::GetNextSeq` (the loop over X, Y and Z).
    #[must_use]
    pub fn next(&self, values: [i64; 3], inner: [i64; 3]) -> ([i64; 3], [i64; 3]) {
        let mut values = values;
        let mut inner = inner;
        for ((slot, value), counted) in Slot::ALL.into_iter().zip(&mut values).zip(&mut inner) {
            let Some(counter) = self.counter(slot).filter(|_| self.names(slot)) else {
                continue;
            };
            *counted = counted.saturating_add(1);
            if *counted >= counter.every {
                *counted = 0;
                *value = value.saturating_add(counter.add);
            }
            if *value > counter.ceiling {
                *value = counter.reset_to;
            }
        }
        (values, inner)
    }

    /// The first issues as item 18 previews them: the sample's values, then each next
    /// issue, published `published` and the dates after it, one per `published` step.
    #[must_use]
    pub fn first_issues(&self, published: &[Date], names: &dyn CalendarNames) -> Vec<String> {
        let mut values = Slot::ALL.map(|slot| self.counter(slot).map_or(0, |c| c.reset_to));
        let mut inner = [0; 3];
        let mut issues = Vec::with_capacity(published.len());
        for (index, date) in published.iter().enumerate() {
            if index > 0 {
                (values, inner) = self.next(values, inner);
            }
            issues.push(self.render(values, *date, names));
        }
        issues
    }

    /// The sample of item 18: each counter at its reset value, on `published`.
    #[must_use]
    pub fn sample(&self, published: Date, names: &dyn CalendarNames) -> String {
        let values = Slot::ALL.map(|slot| self.counter(slot).map_or(0, |c| c.reset_to));
        self.render(values, published, names)
    }
}

/// Koha's 4 factory patterns, in Koha's order (item 12,
/// `installer/data/mysql/en/mandatory/sample_numberpatterns.yml`). Their names, formulas
/// and counter labels come from Fluent; [`Self::formula`] is the English one, Koha's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FactoryPattern {
    /// Number: `No. {X}`.
    Number,
    /// Volume, number, issue: `Vol. {X}, Number {Y}, Issue {Z}`.
    VolumeNumberIssue,
    /// Volume, number: `Vol. {X}, No. {Y}`.
    VolumeNumber,
    /// Seasonal: `{X} {Y}`, X a season and Y the year.
    Seasonal,
}

impl FactoryPattern {
    /// Every factory pattern, in Koha's order.
    pub const ALL: [Self; 4] = [
        Self::Number,
        Self::VolumeNumberIssue,
        Self::VolumeNumber,
        Self::Seasonal,
    ];

    /// The key stored for the row and the end of its Fluent keys.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::VolumeNumberIssue => "volume-number-issue",
            Self::VolumeNumber => "volume-number",
            Self::Seasonal => "seasonal",
        }
    }

    /// The factory pattern stored as `key`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|factory| factory.key() == key)
    }

    /// Koha's English formula.
    #[must_use]
    pub const fn formula(self) -> &'static str {
        match self {
            Self::Number => "No. {X}",
            Self::VolumeNumberIssue => "Vol. {X}, Number {Y}, Issue {Z}",
            Self::VolumeNumber => "Vol. {X}, No. {Y}",
            Self::Seasonal => "{X} {Y}",
        }
    }

    /// Koha's counters: add, every, ceiling, reset value and display, without labels.
    #[must_use]
    pub fn counters(self) -> [Option<Counter>; 3] {
        let plain = |add, every, ceiling, reset_to| {
            Some(Counter {
                label: None,
                add,
                every,
                ceiling,
                reset_to,
                display: CounterDisplay::Number,
            })
        };
        match self {
            Self::Number => [plain(1, 1, 99_999, 1), None, None],
            Self::VolumeNumberIssue => [
                plain(1, 48, 99_999, 1),
                plain(1, 4, 12, 1),
                plain(1, 1, 4, 1),
            ],
            Self::VolumeNumber => [plain(1, 12, 99_999, 1), plain(1, 1, 12, 1), None],
            Self::Seasonal => [
                Some(Counter {
                    label: None,
                    add: 1,
                    every: 1,
                    ceiling: 3,
                    reset_to: 0,
                    display: CounterDisplay::Season,
                }),
                plain(1, 4, 99_999, 1),
                None,
            ],
        }
    }

    /// The factory pattern as a [`NumberingPattern`], with the English formula.
    #[must_use]
    pub fn pattern(self) -> NumberingPattern {
        let (pieces, _) = parse(self.formula());
        NumberingPattern {
            formula: self.formula().to_owned(),
            pieces,
            counters: self.counters(),
        }
    }

    /// Whether `pattern` has this factory pattern's counters and displays, labels aside
    /// (item 23).
    #[must_use]
    pub fn same_counters(self, pattern: &NumberingPattern) -> bool {
        let unlabelled = |counter: &Option<Counter>| {
            counter.as_ref().map(|counter| Counter {
                label: None,
                ..counter.clone()
            })
        };
        self.counters()
            .iter()
            .map(unlabelled)
            .eq(pattern.counters().iter().map(unlabelled))
    }
}

/// A counter as Koha stores it, every number optional.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaCounter {
    /// `label1`.
    pub label: Option<String>,
    /// `add1`.
    pub add: Option<i64>,
    /// `every1`.
    pub every: Option<i64>,
    /// `whenmorethan1`.
    pub ceiling: Option<i64>,
    /// `setto1`.
    pub reset_to: Option<i64>,
    /// `numbering1`.
    pub display: Option<String>,
}

impl KohaCounter {
    fn repair(self, slot: Slot, named: bool, repairs: &mut Vec<PatternRepair>) -> Option<Counter> {
        let numbers = [self.add, self.every, self.ceiling, self.reset_to];
        if numbers.iter().all(Option::is_none) && !named {
            return None;
        }
        if numbers.iter().any(Option::is_none) {
            repairs.push(PatternRepair::FilledWithZero(slot));
        }
        let mut clamp = |value: Option<i64>| {
            let value = value.unwrap_or(0);
            let clamped = value.clamp(-NUMBER_LIMIT, NUMBER_LIMIT);
            if clamped != value && !repairs.contains(&PatternRepair::Clamped(slot)) {
                repairs.push(PatternRepair::Clamped(slot));
            }
            clamped
        };
        let (add, every, ceiling, reset_to) = (
            clamp(self.add),
            clamp(self.every),
            clamp(self.ceiling),
            clamp(self.reset_to),
        );
        let every = if every < 1 {
            repairs.push(PatternRepair::StepSetToOne(slot));
            1
        } else {
            every
        };
        Some(Counter {
            label: self.label.filter(|label| !label.trim().is_empty()),
            add,
            every,
            ceiling,
            reset_to,
            display: CounterDisplay::from_name(self.display.as_deref().unwrap_or("")),
        })
    }
}

fn within_limit(counter: &Counter) -> bool {
    [
        counter.add,
        counter.every,
        counter.ceiling,
        counter.reset_to,
    ]
    .iter()
    .all(|value| value.abs() <= NUMBER_LIMIT)
}

/// The formula in pieces, and the words in braces that are not placeholders. A word in
/// braces is one or more ASCII letters; any other brace is text.
fn parse(formula: &str) -> (Vec<Piece>, Vec<String>) {
    let mut pieces = Vec::new();
    let mut unknown = Vec::new();
    let mut text = String::new();
    let mut rest = formula;
    while let Some(open) = rest.find('{') {
        let (before, from_brace) = rest.split_at(open);
        text.push_str(before);
        let after = from_brace.get(1..).unwrap_or("");
        let word_end = after
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(after.len());
        let (word, tail) = after.split_at(word_end);
        if !word.is_empty() && tail.starts_with('}') {
            if let Some(placeholder) = Placeholder::from_word(word) {
                if !text.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut text)));
                }
                pieces.push(Piece::Placeholder(placeholder));
            } else {
                unknown.push(word.to_owned());
                text.push('{');
                text.push_str(word);
                text.push('}');
            }
            rest = tail.get(1..).unwrap_or("");
        } else {
            text.push('{');
            rest = after;
        }
    }
    text.push_str(rest);
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    (pieces, unknown)
}

/// A counter's value as printed.
///
/// Koha: `C4::Serials::_numeration` (day names count from Sunday, month names from
/// January and seasons from spring, each modulo its cycle).
#[must_use]
pub fn counter_text(value: i64, display: CounterDisplay, names: &dyn CalendarNames) -> String {
    let index = |cycle: i64| u8::try_from(value.rem_euclid(cycle)).unwrap_or(0);
    match display {
        CounterDisplay::Number => value.to_string(),
        CounterDisplay::DayName => names.weekday(index(7), false),
        CounterDisplay::DayAbbreviation => names.weekday(index(7), true),
        CounterDisplay::MonthName => names.month(index(12), false),
        CounterDisplay::MonthAbbreviation => names.month(index(12), true),
        CounterDisplay::Season => names.season(index(4), false),
        CounterDisplay::SeasonAbbreviation => names.season(index(4), true),
    }
}

#[cfg(test)]
#[path = "numbering_tests.rs"]
pub(in crate::serial) mod tests;
