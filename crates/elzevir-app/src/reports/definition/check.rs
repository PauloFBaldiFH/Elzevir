// SPDX-License-Identifier: GPL-3.0-or-later
//! What makes a written definition a report that can be compiled.

use super::{
    By, Chart, Column, Condition, Definition, Drawing, Filter, Keep, ListColumn, MAX_TEXT, Measure,
    Measured, Measurement, Operand, Order, Path, Question, Rank, Ranked, Reach, ReachMany, Read,
    Related, Rows, Series, Show, Shown, Summary, Test,
};
use crate::reports::model::{
    BRANCHES, BUDGETS, CodeList, DayPart, EntityId, Field, FixedList, Kind, Relation,
};
use crate::reports::search_text;

const MAX_COLUMNS: usize = 64;
/// Questions one report asks at most.
pub const MAX_QUESTIONS: usize = 16;
const MAX_ORDER: usize = 8;
/// Enough for the largest version 1 filter once converted: 16 tests of a list, denied, become
/// five parts each, and join in 15 groups.
const MAX_FILTER_PARTS: usize = 96;
const MAX_FILTER_DEPTH: usize = 12;
/// The longest way through the model is three; a relation can lead back to its own entity.
const MAX_STEPS: usize = 6;
/// Fields one column or test can fall back through, the first included.
const MAX_FIELDS: usize = 4;
/// How far from the run a relative day can be: 100 years.
const MAX_YEARS: u32 = 100;
const MAX_TITLE: usize = 100;
const MAX_QUESTION_NAME: usize = 40;

/// Why a text is not a report.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// Over [`MAX_TEXT`].
    #[error("a definition has at most {MAX_TEXT} characters")]
    TooLong,
    /// Not the format.
    #[error("not a definition of format version 2: {0}")]
    Unreadable(#[from] serde_json::Error),
    /// The format, with a mistake its author can mend.
    #[error(transparent)]
    Flawed(#[from] Flaw),
}

/// A mistake in a definition, with the place its author has to look at.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Flaw {
    /// Nothing to show.
    #[error("the report has no column or measure")]
    NothingShown,
    /// Over the limit of one part of the report.
    #[error("too many {part:?}: at most {limit}")]
    TooMany {
        /// The part over its limit.
        part: Part,
        /// The most it can have.
        limit: usize,
    },
    /// The report model has no field there.
    #[error("no field at {0}")]
    UnknownField(String),
    /// The report model has no link to many rows there.
    #[error("no list at {0}")]
    UnknownList(String),
    /// Two columns, two levels of sorting, or two equal measures on one field.
    #[error("{0} is repeated")]
    Repeated(String),
    /// A summary sorted by a group or a measure it does not show.
    #[error("the summary does not show {0}, so it cannot follow it")]
    NotShown(String),
    /// A heading or a question that is blank, too long, or has control characters.
    #[error("not a title: {0:?}")]
    BadTitle(String),
    /// A question name that is not a plain word.
    #[error("not a question name: {0:?}")]
    BadQuestionName(String),
    /// Two questions of one name.
    #[error("two questions named {0}")]
    RepeatedQuestion(String),
    /// Asked, and compared with nothing.
    #[error("no filter uses the question {0}")]
    UnusedQuestion(String),
    /// Used, and not asked.
    #[error("no question is named {0}")]
    UnknownQuestion(String),
    /// Compared with fields that take different answers.
    #[error("the question {0} would need two kinds of answer")]
    AmbiguousQuestion(String),
    /// A group of conditions, or a list of values, with nothing in it.
    #[error("an empty group or list in the filter")]
    EmptyGroup,
    /// A field compared with a value of another type.
    #[error("{field} is compared with {expected:?} only")]
    WrongValue {
        /// The field as written.
        field: String,
        /// What it can be compared with.
        expected: Answer,
    },
    /// "Starts with" or "contains" on a field that is not text.
    #[error("{0} is not a text to look into")]
    NotText(String),
    /// A text to look for that has no letter, digit, or sign.
    #[error("nothing to look for in {0}")]
    NothingToFind(String),
    /// A field to read instead of one of another type.
    #[error("{0} are not of the same type")]
    Unalike(String),
    /// A day more than 100 years from the run.
    #[error("a day too far from the run for {0}")]
    TooFar(String),
    /// "Missing" or "present", or a field to read instead, on a field that always has a value.
    #[error("{0} always has a value")]
    NeverMissing(String),
    /// A sum, a mean, or an extreme of what has none.
    #[error("{0} cannot be measured this way")]
    NotMeasured(String),
    /// A field whose values are written by the page, one by one, in a joined text.
    #[error("{0} cannot be joined in one text")]
    NotJoined(String),
    /// Sorting by the place of a column that is not over a list.
    #[error("no column over a list at {0}")]
    NoListAt(usize),
    /// A total of a column that is not there, is not an amount or a number, or has one.
    #[error("no total for the column {0}")]
    NoTotal(usize),
    /// A chart of a measure that is not there or has no size to draw, of the shares of one that
    /// is not a percentage, or of a summary with no group.
    #[error("no chart of the measure {0}")]
    NoChart(usize),
    /// Series of a second group in a summary with one, or of a field across in one with none.
    #[error("nothing gives the series of the chart")]
    NoSeries,
    /// "Yes" or "no" on a field that is neither.
    #[error("{0} is not a yes or no")]
    NotYesNo(String),
}

/// A part of a report that has a limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Columns, or the groups and measures of a summary.
    Columns,
    /// Questions.
    Questions,
    /// Levels of sorting.
    Order,
    /// Conditions and groups of the filter.
    Conditions,
    /// Groups inside groups.
    Depth,
    /// Fields read one instead of another.
    Fields,
}

/// What a field can be compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Text.
    Text,
    /// A whole number, which is also how coded values and yes (1) or no (0) are compared.
    Number,
    /// A calendar day.
    Day,
    /// An amount in cents.
    Amount,
}

impl Kind {
    /// What a field of this type can be compared with.
    #[must_use]
    pub const fn answer(self) -> Answer {
        match self {
            Self::Text | Self::CallNumber => Answer::Text,
            Self::Date | Self::Moment => Answer::Day,
            Self::Money | Self::Price => Answer::Amount,
            Self::Identifier | Self::Number | Self::YesNo | Self::Coded(_) | Self::Fixed(_) => {
                Answer::Number
            }
        }
    }
}

/// What a question takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// The type of each answer.
    pub answer: Answer,
    /// Whether it takes several.
    pub several: bool,
    /// The first field it is compared with, whose name it has when the author gives none.
    pub field: &'static Field,
    /// The relation that leads to it, which tells one branch of an Item from the other.
    pub through: Option<&'static Relation>,
    /// What is compared of a day, when not the day itself.
    pub part: Option<DayPart>,
    /// What is measured of the field, when lines of a summary are compared by a measure.
    pub measure: Option<Measurement<()>>,
    /// Where the answer is picked from. Absent when it is typed: the field has no list, or
    /// the question is compared with fields of different lists.
    pub choice: Option<Choice>,
}

/// What an answer is picked from. Each value is a number with a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// A list of the library.
    Named(CodeList),
    /// A list of the product.
    Fixed(FixedList),
    /// Yes (1) or no (0).
    YesNo,
}

impl Choice {
    /// What a value of a field is picked from: a field of this type, of this entity.
    #[must_use]
    pub fn of(entity: EntityId, kind: Kind) -> Option<Self> {
        match kind {
            Kind::Coded(list) => Some(Self::Named(list)),
            Kind::Fixed(list) => Some(Self::Fixed(list)),
            Kind::YesNo => Some(Self::YesNo),
            Kind::Identifier if entity == EntityId::Branch => Some(Self::Named(BRANCHES)),
            Kind::Identifier if entity == EntityId::Budget => Some(Self::Named(BUDGETS)),
            Kind::Identifier
            | Kind::Number
            | Kind::Text
            | Kind::CallNumber
            | Kind::Date
            | Kind::Moment
            | Kind::Money
            | Kind::Price => None,
        }
    }
}

impl Asked {
    fn of(entity: EntityId, reach: &Reach, several: bool) -> Self {
        let field = reach.field;
        let through = reach.steps.last().copied();
        let entity = reach.leads(entity);
        Self {
            answer: reach.kind().answer(),
            several,
            field,
            through,
            part: reach.part,
            measure: None,
            choice: Choice::of(entity, reach.kind()),
        }
    }
}

impl Measurement<Reach> {
    /// What a question compared with it takes.
    fn asked(&self) -> Asked {
        let reach = self.field();
        let answer = reach.kind().answer();
        let (measure, answer) = match self {
            Self::Count(_) => (Measurement::Count(()), Answer::Number),
            Self::Distinct(_) => (Measurement::Distinct(()), Answer::Number),
            Self::Sum(_) => (Measurement::Sum(()), answer),
            Self::Average(_) => (Measurement::Average(()), answer),
            Self::Least(_) => (Measurement::Least(()), answer),
            Self::Greatest(_) => (Measurement::Greatest(()), answer),
        };
        Asked {
            answer,
            several: false,
            field: reach.field,
            through: reach.steps.last().copied(),
            part: reach.part,
            measure: Some(measure),
            choice: None,
        }
    }
}

/// A definition whose every name is a declaration of the report model and whose every value
/// fits the field it is compared with. Only [`Definition::check`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    definition: Definition<Reach, ReachMany>,
    asked: Vec<Asked>,
}

impl Checked {
    /// The report, with its fields found.
    #[must_use]
    pub const fn definition(&self) -> &Definition<Reach, ReachMany> {
        &self.definition
    }

    /// Whether [`Checked::sorted`] gives the same lines in another order. A report that keeps
    /// its first lines would keep others, and a summary without groups has one line.
    #[must_use]
    pub const fn sorts(&self) -> bool {
        let several = match &self.definition.show {
            Show::Rows(_) => true,
            Show::Summary(summary) => !summary.groups.is_empty(),
        };
        several && self.definition.limit.is_none()
    }

    /// The same report sorted by one of its columns, from 0, and then as its author sorted
    /// it. The columns of a summary are its groups and then its measures, over the whole line.
    /// Nothing when it does not sort or has no such column.
    #[must_use]
    pub fn sorted(&self, column: usize, descending: bool) -> Option<Self> {
        if !self.sorts() {
            return None;
        }
        let mut report = self.clone();
        match &mut report.definition.show {
            Show::Rows(rows) => {
                let by = match rows.columns.get(column)? {
                    Shown::Field(shown) => By::Field(shown.field.clone()),
                    Shown::List(_) => By::Column { column: column + 1 },
                };
                rows.order.retain(|level| level.by != by);
                rows.order.insert(0, Order { by, descending });
            }
            Show::Summary(summary) => {
                let groups = summary.groups.iter();
                let by = groups
                    .map(|group| Ranked::Group(group.field.clone()))
                    .chain(
                        summary
                            .measures
                            .iter()
                            .map(|of| Ranked::Measure(of.of.clone())),
                    )
                    .nth(column)?;
                summary.order.retain(|level| level.by != by);
                summary.order.insert(0, Rank { by, descending });
            }
        }
        Some(report)
    }

    /// The same rows in the same order, each with only the number of its record, in the last
    /// column. The columns stay where the order counts on their places. Nothing for a summary.
    #[must_use]
    pub fn numbered(&self) -> Option<Self> {
        let mut report = self.clone();
        let Show::Rows(rows) = &mut report.definition.show else {
            return None;
        };
        if !(rows.order.iter()).any(|level| matches!(level.by, By::Column { .. })) {
            rows.columns.clear();
        }
        rows.totals.clear();
        rows.columns.push(Shown::Field(Column {
            field: reach(self.definition.entity, &Path("id".into())).ok()?,
            title: None,
        }));
        Some(report)
    }

    /// Each question with what it takes, in the order they are asked.
    pub fn questions(&self) -> impl Iterator<Item = (&Question, Asked)> {
        self.definition
            .questions
            .iter()
            .zip(self.asked.iter().copied())
    }
}

impl Definition {
    /// Reads and checks a definition from the library, a file, or a form.
    ///
    /// # Errors
    /// Returns why the text is not a report.
    pub fn read(text: &str) -> Result<Checked, ReadError> {
        // Counted as the library counts, before anything is built from it.
        if text.chars().nth(MAX_TEXT).is_some() {
            return Err(ReadError::TooLong);
        }
        Ok(serde_json::from_str::<Self>(text)?.check()?)
    }

    /// Finds every field in the model and checks every value against its field.
    ///
    /// # Errors
    /// Returns the first mistake, in the order questions, what is shown, and filter.
    pub fn check(self) -> Result<Checked, Flaw> {
        let Self {
            version,
            entity,
            questions,
            show,
            filter,
            limit,
        } = self;
        within(Part::Questions, questions.len(), MAX_QUESTIONS)?;
        let mut check = Check {
            questions: named(&questions)?,
            parts: 0,
        };
        let show = match show {
            Show::Rows(rows) => Show::Rows(check.rows(entity, rows)?),
            Show::Summary(summary) => Show::Summary(check.summary(entity, summary)?),
        };
        let filter = filter
            .map(|filter| check.filter(entity, filter, 1))
            .transpose()?;
        let asked = check
            .questions
            .into_iter()
            .map(|(name, asked)| asked.ok_or(Flaw::UnusedQuestion(name)))
            .collect::<Result<_, _>>()?;
        Ok(Checked {
            definition: Definition {
                version,
                entity,
                questions,
                show,
                filter,
                limit,
            },
            asked,
        })
    }
}

/// The levels of a summary, each of which must be one of its groups or measures.
fn order_of(
    entity: EntityId,
    order: Vec<Rank>,
    groups: &[Column],
    measures: &[Measure],
) -> Result<Vec<Rank<Reach>>, Flaw> {
    for (at, Rank { by, .. }) in order.iter().enumerate() {
        let (shown, path) = match by {
            Ranked::Group(path) => (groups.iter().any(|group| group.field == *path), path),
            Ranked::Measure(of) => (measures.iter().any(|one| one.of == *of), of.field()),
        };
        if !shown {
            return Err(Flaw::NotShown(path.0.clone()));
        }
        if order.iter().take(at).any(|earlier| earlier.by == *by) {
            return Err(Flaw::Repeated(path.0.clone()));
        }
    }
    order
        .into_iter()
        .map(|Rank { by, descending }| {
            let by = match by {
                Ranked::Group(path) => Ranked::Group(reach(entity, &path)?),
                Ranked::Measure(of) => Ranked::Measure(measurement(entity, of)?),
            };
            Ok(Rank { by, descending })
        })
        .collect()
}

fn columns_of(entity: EntityId, columns: Vec<Column>) -> Result<Vec<Column<Reach>>, Flaw> {
    distinct(columns.iter().map(|column| &column.field))?;
    columns
        .into_iter()
        .map(|column| column_of(entity, column))
        .collect()
}

fn column_of(entity: EntityId, Column { field, title }: Column) -> Result<Column<Reach>, Flaw> {
    titled(title.as_deref())?;
    let field = reach(entity, &field)?;
    Ok(Column { field, title })
}

impl<F> Measurement<F> {
    /// The field it reads.
    pub const fn field(&self) -> &F {
        match self {
            Self::Count(field)
            | Self::Distinct(field)
            | Self::Sum(field)
            | Self::Average(field)
            | Self::Least(field)
            | Self::Greatest(field) => field,
        }
    }
}

fn measurement(entity: EntityId, of: Measurement) -> Result<Measurement<Reach>, Flaw> {
    // An identifier or the number of a coded value has no sum, and no meaning in its size.
    let measured = |path: Path, days: bool| {
        let field = reach(entity, &path)?;
        match field.kind() {
            Kind::Number | Kind::Money | Kind::Price => Ok(field),
            Kind::Date | Kind::Moment if days => Ok(field),
            _ => Err(Flaw::NotMeasured(path.0)),
        }
    };
    Ok(match of {
        Measurement::Count(path) => Measurement::Count(reach(entity, &path)?),
        Measurement::Distinct(path) => Measurement::Distinct(reach(entity, &path)?),
        Measurement::Sum(path) => Measurement::Sum(measured(path, false)?),
        Measurement::Average(path) => Measurement::Average(measured(path, false)?),
        Measurement::Least(path) => Measurement::Least(measured(path, true)?),
        Measurement::Greatest(path) => Measurement::Greatest(measured(path, true)?),
    })
}

/// What sorts rows, each once, and a column over a list only where there is one.
fn levels_of(
    entity: EntityId,
    order: Vec<Order>,
    columns: &[Shown],
) -> Result<Vec<Order<Reach>>, Flaw> {
    within(Part::Order, order.len(), MAX_ORDER)?;
    distinct(order.iter().filter_map(|level| match &level.by {
        By::Field(path) => Some(path),
        By::Column { .. } => None,
    }))?;
    let mut places = Vec::new();
    order
        .into_iter()
        .map(|Order { by, descending }| {
            let by = match by {
                By::Field(path) => By::Field(reach(entity, &path)?),
                By::Column { column } => {
                    let shown = column.checked_sub(1).and_then(|at| columns.get(at));
                    if !matches!(shown, Some(Shown::List(_))) || places.contains(&column) {
                        return Err(Flaw::NoListAt(column));
                    }
                    places.push(column);
                    By::Column { column }
                }
            };
            Ok(Order { by, descending })
        })
        .collect()
}

/// Each total is of a column of numbers or amounts, or of how many a list has or their sum.
fn totalled(totals: &[usize], columns: &[Shown<Reach, ReachMany>]) -> Result<(), Flaw> {
    for (at, place) in totals.iter().enumerate() {
        let adds = match place.checked_sub(1).and_then(|at| columns.get(at)) {
            Some(Shown::Field(column)) => {
                matches!(
                    column.field.kind(),
                    Kind::Number | Kind::Money | Kind::Price
                )
            }
            Some(Shown::List(column)) => matches!(
                column.read,
                Read::Measure(Measurement::Count(_) | Measurement::Sum(_))
            ),
            None => false,
        };
        if !adds || totals.iter().take(at).any(|earlier| earlier == place) {
            return Err(Flaw::NoTotal(*place));
        }
    }
    Ok(())
}

/// A chart is of a number or an amount of each group, and its shares are of a percentage.
fn drawn(chart: Chart, groups: &[Column<Reach>], measures: &[Measure<Reach>]) -> Result<(), Flaw> {
    let Chart { draw, measure, .. } = chart;
    let draws = (measure.checked_sub(1))
        .and_then(|at| measures.get(at))
        .is_some_and(|Measure { of, share, .. }| match (draw, of) {
            (Drawing::Shares, _) => *share,
            (_, Measurement::Least(field) | Measurement::Greatest(field)) => {
                matches!(field.kind(), Kind::Number | Kind::Money | Kind::Price)
            }
            _ => true,
        });
    if draws && !groups.is_empty() {
        Ok(())
    } else {
        Err(Flaw::NoChart(measure))
    }
}

struct Check {
    /// Each question, with what the fields seen so far ask of it.
    questions: Vec<(String, Option<Asked>)>,
    parts: usize,
}

impl Check {
    /// `entity` is what the fields of this part are named from.
    fn filter(
        &mut self,
        entity: EntityId,
        filter: Filter,
        depth: usize,
    ) -> Result<Filter<Reach, ReachMany>, Flaw> {
        self.part(depth)?;
        Ok(match filter {
            Filter::All(parts) => Filter::All(self.group(entity, parts, depth)?),
            Filter::Any(parts) => Filter::Any(self.group(entity, parts, depth)?),
            Filter::Not(part) => Filter::Not(Box::new(self.filter(entity, *part, depth + 1)?)),
            Filter::Where(Condition { field: path, is }) => {
                let field = reach(entity, &path)?;
                let asked = Asked::of(entity, &field, false);
                self.test(path, asked, field.optional(), &is)?;
                Filter::Where(Condition { field, is })
            }
            Filter::Some(list) => Filter::Some(self.related(entity, list, depth)?),
            Filter::Measured(measured) => {
                let Measured { list, measure, is } = *measured;
                let list = self.related(entity, list, depth)?;
                let measure = self.measure_test(list.of.many.target, measure, &is)?;
                Filter::Measured(Box::new(Measured { list, measure, is }))
            }
        })
    }

    /// A test of what some rows of an entity come to.
    fn measure_test(
        &mut self,
        entity: EntityId,
        of: Measurement,
        is: &Test,
    ) -> Result<Measurement<Reach>, Flaw> {
        let path = of.field().clone();
        let measure = measurement(entity, of)?;
        // How many there are is always a number; the others can have nothing to measure.
        let counts = matches!(measure, Measurement::Count(_) | Measurement::Distinct(_));
        self.test(path, measure.asked(), !counts, is)?;
        Ok(measure)
    }

    fn related(
        &mut self,
        entity: EntityId,
        Related { of, filter }: Related,
        depth: usize,
    ) -> Result<Related<Reach, ReachMany>, Flaw> {
        let of = follow(entity, &of.0, |entity, name| entity.entity().many(name))
            .map(|(steps, many)| ReachMany { steps, many })
            .ok_or(Flaw::UnknownList(of.0))?;
        let filter = filter
            .map(|filter| self.filter(of.many.target, *filter, depth + 1))
            .transpose()?
            .map(Box::new);
        Ok(Related { of, filter })
    }

    fn rows(&mut self, entity: EntityId, rows: Rows) -> Result<Rows<Reach, ReachMany>, Flaw> {
        let Rows {
            columns,
            order,
            totals,
        } = rows;
        within(Part::Columns, columns.len(), MAX_COLUMNS)?;
        if columns.is_empty() {
            return Err(Flaw::NothingShown);
        }
        distinct(columns.iter().filter_map(|column| match column {
            Shown::Field(column) => Some(&column.field),
            Shown::List(_) => None,
        }))?;
        let order = levels_of(entity, order, &columns)?;
        let columns = columns
            .into_iter()
            .map(|column| {
                Ok(match column {
                    Shown::Field(column) => Shown::Field(column_of(entity, column)?),
                    Shown::List(column) => Shown::List(self.list_column(entity, column)?),
                })
            })
            .collect::<Result<Vec<_>, Flaw>>()?;
        totalled(&totals, &columns)?;
        Ok(Rows {
            columns,
            order,
            totals,
        })
    }

    fn summary(&mut self, entity: EntityId, summary: Summary) -> Result<Summary<Reach>, Flaw> {
        let Summary {
            groups,
            across,
            measures,
            order,
            keep,
            totals,
            chart,
        } = summary;
        within(Part::Columns, groups.len() + measures.len(), MAX_COLUMNS)?;
        within(Part::Order, order.len(), MAX_ORDER)?;
        if measures.is_empty() {
            return Err(Flaw::NothingShown);
        }
        let order = order_of(entity, order, &groups, &measures)?;
        let across = across
            .map(|path| {
                // Each line would have a value in one column only.
                if groups.iter().any(|group| group.field == path) {
                    return Err(Flaw::Repeated(path.0));
                }
                reach(entity, &path)
            })
            .transpose()?;
        let groups = columns_of(entity, groups)?;
        for (at, measure) in measures.iter().enumerate() {
            if (measures.iter().take(at))
                .any(|earlier| (&earlier.of, earlier.share) == (&measure.of, measure.share))
            {
                return Err(Flaw::Repeated(measure.of.field().0.clone()));
            }
        }
        let measures = measures
            .into_iter()
            .map(|Measure { of, share, title }| {
                titled(title.as_deref())?;
                // The parts of the others do not come to their whole.
                if share && !matches!(of, Measurement::Count(_) | Measurement::Sum(_)) {
                    return Err(Flaw::NotMeasured(of.field().0.clone()));
                }
                let of = measurement(entity, of)?;
                Ok(Measure { of, share, title })
            })
            .collect::<Result<Vec<_>, Flaw>>()?;
        if let Some(chart) = chart {
            drawn(chart, &groups, &measures)?;
            let given = match chart.series {
                None => true,
                Some(Series::Group) => groups.len() > 1,
                Some(Series::Across) => across.is_some(),
            };
            if !given {
                return Err(Flaw::NoSeries);
            }
        }
        let keep = keep.map(|keep| self.keep(entity, keep, 1)).transpose()?;
        Ok(Summary {
            groups,
            across,
            measures,
            order,
            keep,
            totals,
            chart,
        })
    }

    /// The filter of the lines of a summary. Its parts count with those of the other one.
    fn keep(&mut self, entity: EntityId, keep: Keep, depth: usize) -> Result<Keep<Reach>, Flaw> {
        self.part(depth)?;
        let group = |check: &mut Self, parts: Vec<Keep>| {
            if parts.is_empty() {
                return Err(Flaw::EmptyGroup);
            }
            (parts.into_iter())
                .map(|part| check.keep(entity, part, depth + 1))
                .collect()
        };
        Ok(match keep {
            Filter::All(parts) => Filter::All(group(self, parts)?),
            Filter::Any(parts) => Filter::Any(group(self, parts)?),
            Filter::Not(part) => Filter::Not(Box::new(self.keep(entity, *part, depth + 1)?)),
            Filter::Where(Condition { field: of, is }) => {
                let field = self.measure_test(entity, of, &is)?;
                Filter::Where(Condition { field, is })
            }
            Filter::Some(list) => match list.of {},
            Filter::Measured(measured) => match measured.list.of {},
        })
    }

    fn part(&mut self, depth: usize) -> Result<(), Flaw> {
        within(Part::Depth, depth, MAX_FILTER_DEPTH)?;
        self.parts += 1;
        within(Part::Conditions, self.parts, MAX_FILTER_PARTS)
    }

    fn list_column(
        &mut self,
        entity: EntityId,
        ListColumn { list, read, title }: ListColumn,
    ) -> Result<ListColumn<Reach, ReachMany>, Flaw> {
        titled(title.as_deref())?;
        let list = self.related(entity, list, 1)?;
        let of = list.of.many.target;
        let read = match read {
            Read::Measure(measure) => Read::Measure(measurement(of, measure)?),
            Read::Joined(path) => {
                let field = reach(of, &path)?;
                if !field.kind().joins() {
                    return Err(Flaw::NotJoined(path.0));
                }
                Read::Joined(field)
            }
        };
        Ok(ListColumn { list, read, title })
    }

    fn group(
        &mut self,
        entity: EntityId,
        parts: Vec<Filter>,
        depth: usize,
    ) -> Result<Vec<Filter<Reach, ReachMany>>, Flaw> {
        if parts.is_empty() {
            return Err(Flaw::EmptyGroup);
        }
        parts
            .into_iter()
            .map(|part| self.filter(entity, part, depth + 1))
            .collect()
    }

    /// `one` is what a question of one answer would take here, and `optional` whether there
    /// can be no value to test.
    fn test(&mut self, path: Path, one: Asked, optional: bool, test: &Test) -> Result<(), Flaw> {
        match test {
            Test::Equal(operand)
            | Test::NotEqual(operand)
            | Test::Less(operand)
            | Test::AtMost(operand)
            | Test::More(operand)
            | Test::AtLeast(operand) => self.operand(path, one, operand),
            Test::StartsWith(operand) | Test::Contains(operand) => match operand {
                _ if one.answer != Answer::Text => Err(Flaw::NotText(path.0)),
                Operand::Text(sought) if search_text(sought).is_empty() => {
                    Err(Flaw::NothingToFind(path.0))
                }
                _ => self.operand(path, one, operand),
            },
            Test::OneOf(operands) => {
                if operands.is_empty() {
                    return Err(Flaw::EmptyGroup);
                }
                operands
                    .iter()
                    .try_for_each(|operand| self.operand(path.clone(), one, operand))
            }
            Test::OneOfAnswers(name) => {
                let several = true;
                self.ask(name, Asked { several, ..one })
            }
            Test::Missing | Test::Present if optional => Ok(()),
            Test::Missing | Test::Present => Err(Flaw::NeverMissing(path.0)),
            Test::Yes | Test::No if one.choice == Some(Choice::YesNo) => Ok(()),
            Test::Yes | Test::No => Err(Flaw::NotYesNo(path.0)),
        }
    }

    /// `asked` is what a question would take here.
    fn operand(&mut self, path: Path, asked: Asked, operand: &Operand) -> Result<(), Flaw> {
        let expected = asked.answer;
        let day = |years| {
            if years > MAX_YEARS {
                return Err(Flaw::TooFar(path.0.clone()));
            }
            Ok(Answer::Day)
        };
        let given = match operand {
            Operand::Question(name) => return self.ask(name, asked),
            Operand::Text(_) => Answer::Text,
            Operand::Number(_) => Answer::Number,
            Operand::Day(_) => Answer::Day,
            Operand::Amount(_) => Answer::Amount,
            Operand::Today(away) => day(away.unsigned_abs() / 366)?,
            Operand::Month(away) => day(away.unsigned_abs() / 12)?,
            Operand::Year(away) => day(away.unsigned_abs())?,
        };
        if given == expected {
            Ok(())
        } else {
            Err(Flaw::WrongValue {
                field: path.0,
                expected,
            })
        }
    }

    fn ask(&mut self, name: &str, needed: Asked) -> Result<(), Flaw> {
        let (_, asked) = self
            .questions
            .iter_mut()
            .find(|(declared, _)| declared == name)
            .ok_or_else(|| Flaw::UnknownQuestion(name.to_owned()))?;
        let asked = asked.get_or_insert(needed);
        if (asked.answer, asked.several) != (needed.answer, needed.several) {
            return Err(Flaw::AmbiguousQuestion(name.to_owned()));
        }
        if asked.choice != needed.choice {
            asked.choice = None;
        }
        Ok(())
    }
}

type Found = (Vec<&'static Relation>, &'static Field);

/// A part of a day, which its field leads to as a relation does to a field.
fn part_of_day(entity: EntityId, path: &str) -> Option<(Found, Option<DayPart>)> {
    let (day, name) = path.rsplit_once('.')?;
    let part = DayPart::ALL.into_iter().find(|part| part.name() == name)?;
    follow(entity, day, |entity, name| entity.entity().field(name))
        .filter(|(_, field)| field.kind == Kind::Date)
        .map(|found| (found, Some(part)))
}

fn reach(entity: EntityId, path: &Path) -> Result<Reach, Flaw> {
    let mut fields = Vec::new();
    for name in path.0.split('|') {
        within(Part::Fields, fields.len() + 1, MAX_FIELDS)?;
        let field = follow(entity, name, |entity, name| entity.entity().field(name))
            .map(|found| (found, None))
            .or_else(|| part_of_day(entity, name))
            .map(|((steps, field), part)| Reach {
                steps,
                field,
                part,
                fallback: None,
            })
            .ok_or_else(|| Flaw::UnknownField(name.to_owned()))?;
        if fields.contains(&field) {
            return Err(Flaw::Repeated(name.to_owned()));
        }
        fields.push(field);
    }
    let alike = |one: &Reach, other: &Reach| {
        // The identifiers of two entities do not name the same thing.
        one.kind() == other.kind()
            && (one.kind() != Kind::Identifier || one.leads(entity) == other.leads(entity))
            // The first day of a month stands for the month, beside months only.
            && (one.kind() != Kind::Date || one.part == other.part)
    };
    let mut fields = fields.into_iter().rev();
    let last = fields
        .next()
        .ok_or_else(|| Flaw::UnknownField(path.0.clone()))?;
    fields.try_fold(last, |next, mut field| {
        if !alike(&field, &next) {
            return Err(Flaw::Unalike(path.0.clone()));
        }
        if !field.optional() {
            return Err(Flaw::NeverMissing(path.0.clone()));
        }
        field.fallback = Some(Box::new(next));
        Ok(field)
    })
}

impl Reach {
    /// The entity this field is of, in a report of `entity`.
    fn leads(&self, entity: EntityId) -> EntityId {
        self.steps.last().map_or(entity, |step| step.target)
    }
}

/// What a path leads to, following declared relations only: all its names but the last are
/// relations, and `last` finds the last one in the entity they lead to.
fn follow<T>(
    mut entity: EntityId,
    path: &str,
    last: impl FnOnce(EntityId, &str) -> Option<T>,
) -> Option<(Vec<&'static Relation>, T)> {
    let mut names = path.split('.');
    let end = names.next_back()?;
    let mut steps = Vec::new();
    for name in names {
        let relation = entity.entity().relation(name)?;
        if steps.len() == MAX_STEPS {
            return None;
        }
        steps.push(relation);
        entity = relation.target;
    }
    Some((steps, last(entity, end)?))
}

fn within(part: Part, count: usize, limit: usize) -> Result<(), Flaw> {
    if count > limit {
        return Err(Flaw::TooMany { part, limit });
    }
    Ok(())
}

fn distinct<'a>(paths: impl Iterator<Item = &'a Path>) -> Result<(), Flaw> {
    let mut seen = Vec::new();
    for path in paths {
        if seen.contains(&path) {
            return Err(Flaw::Repeated(path.0.clone()));
        }
        seen.push(path);
    }
    Ok(())
}

fn titled(title: Option<&str>) -> Result<(), Flaw> {
    match title {
        Some(title) if !is_title(title) => Err(Flaw::BadTitle(title.to_owned())),
        _ => Ok(()),
    }
}

/// Whether a heading or a question can have these words.
pub(in crate::reports) fn is_title(title: &str) -> bool {
    !title.trim().is_empty()
        && title.chars().count() <= MAX_TITLE
        && !title.chars().any(char::is_control)
}

/// Whether a question can have this name: lower-case letters, digits, and `_`.
pub(in crate::reports) fn is_question_name(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    !name.is_empty() && name.len() <= MAX_QUESTION_NAME && name.bytes().all(plain)
}

fn named(questions: &[Question]) -> Result<Vec<(String, Option<Asked>)>, Flaw> {
    let mut names: Vec<(String, Option<Asked>)> = Vec::new();
    for Question { name, title } in questions {
        if !is_question_name(name) {
            return Err(Flaw::BadQuestionName(name.clone()));
        }
        if names.iter().any(|(earlier, _)| earlier == name) {
            return Err(Flaw::RepeatedQuestion(name.clone()));
        }
        titled(title.as_deref())?;
        names.push((name.clone(), None));
    }
    Ok(names)
}
